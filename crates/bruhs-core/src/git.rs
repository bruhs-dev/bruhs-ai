//! Git working-tree queries shared by bruhs-server (HTTP routes) and
//! bruhs-desktop (direct calls): status, unified diff, branch list, checkout,
//! adding a worktree, and checkpointing that worktree for Rewind and edit.
//! New worktrees reuse the checkout's build folders through copy-on-write
//! clones where the filesystem allows (`docs/workbench.md`).
//!
//! Callers resolve and confine the repository path themselves; every
//! function here trusts `dir`. Every `git` child is killed when its future is
//! dropped and has a deadline ([`GIT_TIMEOUT`]). Read-only commands run with
//! `GIT_OPTIONAL_LOCKS=0` so polling never contends for the user's index lock.

pub(crate) mod retention;

use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use bruhs_models::logic::git::{parse_porcelain, BranchName, BranchNameError, GitStatus};
use bruhs_models::logic::text::truncate_utf8;

mod background;
#[cfg(target_os = "macos")]
pub mod checkout_cache;
mod clone_fs;
mod project_clone;
mod project_identity;
pub use project_identity::{project_identity, ProjectIdentity};
mod project_setup;
mod thread_worktree;
pub use background::{fast_forward_clean_default, fetch_project_remote};
pub use project_clone::{clone_project, clone_prompt_repository};
pub use project_setup::{
    load_project_setup, run_project_setup, ProjectAction, ProjectActionLifecycle, SetupAction,
};
pub use thread_worktree::{prepare_thread_worktree, ThreadCheckout};

pub(crate) async fn thread_owns_branch(
    repo: &Path,
    branch: &str,
    owner: &str,
) -> Result<bool, String> {
    let key = format!("branch.{branch}.bruhs-thread");
    let out = git(repo, &["config", "--local", "--get-all", &key])
        .await
        .map_err(|e| e.to_string())?;
    Ok(out.success() && out.stdout_lossy().trim_end() == owner)
}
mod cow;

/// Working-tree diffs beyond this size are cut so UIs stay responsive.
pub const DIFF_LIMIT_BYTES: usize = 2 * 1024 * 1024;
/// At most this many untracked files are rendered as additions.
pub const UNTRACKED_LIMIT: usize = 50;
/// Deadline for one `git` invocation.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(30);
/// Bytes of stderr kept for error messages.
const STDERR_LIMIT: usize = 16 * 1024;
/// Maximum bytes read from `git config --local --null --list` when neutralizing
/// repository-local executable config entries.
const LOCAL_CONFIG_SCAN_LIMIT: usize = 256 * 1024;
/// Empty hooks path used to disable repository Git hooks.
pub(crate) const EMPTY_HOOKS_PATH: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Baseline Git config overrides that prevent repository-controlled code
/// execution on passive/read-only commands and in `gh`/`glab` subprocesses.
pub(crate) const SAFE_GIT_CONFIG_PAIRS: [(&str, &str); 5] = [
    ("core.fsmonitor", "false"),
    ("core.hooksPath", EMPTY_HOOKS_PATH),
    ("core.pager", "cat"),
    ("diff.external", ""),
    ("protocol.ext.allow", "never"),
];

/// Strip all inherited `GIT_*` environment variables so nothing from the
/// parent environment can redirect the repository, index, SSH command, or
/// config parameters.
pub(crate) fn strip_git_env(command: &mut Command) {
    for (key, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
}

/// Apply safe `GIT_CONFIG_COUNT` overrides to subprocesses (`gh`, `glab`) that
/// spawn `git` internally inside a project directory.
pub(crate) fn apply_safe_git_subprocess_env(command: &mut Command) {
    strip_git_env(command);
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_CONFIG_COUNT", SAFE_GIT_CONFIG_PAIRS.len().to_string());
    for (index, (key, value)) in SAFE_GIT_CONFIG_PAIRS.iter().enumerate() {
        command.env(format!("GIT_CONFIG_KEY_{index}"), key);
        command.env(format!("GIT_CONFIG_VALUE_{index}"), value);
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum GitError {
    #[error("Project setup failed: {0}")]
    ProjectSetup(String),
    /// `git` could not be started (not installed, bad cwd) or its pipes
    /// failed.
    #[error("git could not run: {0}")]
    Spawn(#[from] std::io::Error),
    /// `git` ran and exited non-zero; carries trimmed stderr.
    #[error("git failed: {0}")]
    Failed(String),
    /// `git` did not finish within [`GIT_TIMEOUT`]; it was killed.
    #[error("git timed out after {}s", GIT_TIMEOUT.as_secs())]
    TimedOut,
    /// The name is not a branch name git accepts.
    #[error("invalid branch name: {0}")]
    InvalidBranch(#[from] BranchNameError),
    /// The name is valid but no such local branch exists.
    #[error("no local branch named {0:?}")]
    UnknownBranch(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct GitDiff {
    pub diff: String,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Branches {
    pub current: Option<String>,
    #[serde(default)]
    pub branches: Vec<String>,
}

/// Branch list from `git branch --format=%(refname:short)` output, trimmed
/// and with the current branch moved to the front when present.
pub fn parse_branch_list(stdout: &str, current: Option<&str>) -> Vec<String> {
    let mut branches: Vec<String> = stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(cur) = current {
        if let Some(pos) = branches.iter().position(|b| b == cur) {
            let b = branches.remove(pos);
            branches.insert(0, b);
        }
    }
    branches
}

/// Output of one `git` run.
struct GitOutput {
    stdout: Vec<u8>,
    /// `None` when the child was killed because stdout hit the cap.
    status: Option<ExitStatus>,
    stderr: String,
}

impl GitOutput {
    fn success(&self) -> bool {
        self.status.is_some_and(|s| s.success())
    }

    /// Stdout hit the cap and the child was stopped.
    fn capped(&self) -> bool {
        self.status.is_none()
    }

    fn stdout_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    fn failure(self) -> GitError {
        GitError::Failed(self.stderr.trim().to_string())
    }
}

/// One `git` invocation: `args` in `dir`, with extra environment.
struct GitCommand<'a> {
    dir: &'a Path,
    args: &'a [&'a str],
    env: Vec<(&'static str, std::ffi::OsString)>,
    /// Stop reading (and kill git) after this many stdout bytes.
    stdout_cap: Option<usize>,
    /// Bytes fed to git's stdin (otherwise stdin is null).
    stdin: Option<Vec<u8>>,
    /// Allow network fetches/transports (omits `GIT_NO_LAZY_FETCH=1`).
    allow_network: bool,
    /// Allow repository hooks/filters when the workspace is explicitly trusted.
    respect_trusted_hooks: bool,
}

impl<'a> GitCommand<'a> {
    fn new(dir: &'a Path, args: &'a [&'a str]) -> Self {
        Self {
            dir,
            args,
            env: vec![
                ("GIT_OPTIONAL_LOCKS", "0".into()),
                ("GIT_TERMINAL_PROMPT", "0".into()),
            ],
            stdout_cap: None,
            stdin: None,
            allow_network: false,
            respect_trusted_hooks: false,
        }
    }

    fn allow_network(mut self) -> Self {
        self.allow_network = true;
        self
    }

    fn respect_trusted_hooks(mut self) -> Self {
        self.respect_trusted_hooks = true;
        self
    }

    fn stdin(mut self, bytes: Vec<u8>) -> Self {
        self.stdin = Some(bytes);
        self
    }

    fn env(mut self, key: &'static str, value: impl Into<std::ffi::OsString>) -> Self {
        self.env.push((key, value.into()));
        self
    }

    fn cap_stdout(mut self, limit: usize) -> Self {
        self.stdout_cap = Some(limit);
        self
    }

    async fn run(self) -> Result<GitOutput, GitError> {
        self.run_with_timeout(GIT_TIMEOUT).await
    }

    async fn run_with_timeout(self, deadline: Duration) -> Result<GitOutput, GitError> {
        let trusted = self.respect_trusted_hooks && crate::workspace_trust::is_trusted(self.dir);
        let neutralize_hooks = !trusted;
        let subcommand = git_subcommand(self.args);
        let needs_local_neutralizers = subcommand_can_exec_local_config(subcommand)
            && (!trusted || !self.respect_trusted_hooks);
        let local_overrides = if needs_local_neutralizers {
            repo_local_neutralizers(self.dir, !self.allow_network || !trusted).await
        } else {
            Vec::new()
        };

        let mut command = crate::process::background_tokio_command("git");
        command
            .arg("--no-pager")
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "core.pager=cat"])
            .args(["-c", "diff.external="])
            .args(["-c", "protocol.ext.allow=never"]);
        if neutralize_hooks {
            command.args(["-c", &format!("core.hooksPath={EMPTY_HOOKS_PATH}")]);
        }
        for kv in &local_overrides {
            command.arg("-c").arg(kv);
        }
        command
            .args(self.args)
            .current_dir(self.dir)
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // `dir` alone names the repository. Strip all inherited `GIT_*` vars
        // so parent hooks/shells cannot redirect Git's directory, index, SSH,
        // or config parameters.
        strip_git_env(&mut command);
        if !self.allow_network {
            command.env("GIT_NO_LAZY_FETCH", "1");
        }
        for (key, value) in &self.env {
            command.env(key, value);
        }
        let mut child = command.spawn()?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stdin = child.stdin.take().zip(self.stdin);
        let cap = self.stdout_cap;
        let work = async move {
            // Stdin is fed on its own task so git can never block on a full
            // stdout pipe while we are still writing its input.
            let stdin_task = stdin.map(|(mut pipe, bytes)| {
                tokio::spawn(async move {
                    use tokio::io::AsyncWriteExt;
                    pipe.write_all(&bytes).await?;
                    pipe.shutdown().await
                })
            });
            // Stderr drains on its own task so a chatty git can never block
            // on a full stderr pipe while we read stdout (or vice versa).
            let stderr_task = tokio::spawn(read_bounded(stderr, STDERR_LIMIT));
            let (stdout, hit_cap) = match cap {
                Some(limit) => {
                    let mut buf = Vec::new();
                    if let Some(out) = stdout {
                        // One byte past the limit tells "exactly at the limit"
                        // apart from "more to come".
                        out.take(limit as u64 + 1).read_to_end(&mut buf).await?;
                    }
                    let hit = buf.len() > limit;
                    (buf, hit)
                }
                None => (read_bounded(stdout, usize::MAX).await?, false),
            };
            let status = if hit_cap {
                // Enough output: stop git instead of buffering the rest. If
                // the kill fails git has already exited, and its stdout pipe
                // is closed anyway, so waiting still returns.
                if let Err(e) = child.start_kill() {
                    tracing::debug!("git already exited before kill: {e}");
                }
                child.wait().await?;
                None
            } else {
                Some(child.wait().await?)
            };
            if let Some(task) = stdin_task {
                match task.await {
                    Ok(Ok(())) => {}
                    // git stopped reading early (it exited or was killed
                    // at the cap); its exit status says what happened.
                    Ok(Err(e)) => tracing::debug!("git stdin closed early: {e}"),
                    Err(join) => return Err(GitError::Spawn(std::io::Error::other(join))),
                }
            }
            let stderr = match stderr_task.await {
                Ok(Ok(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
                Ok(Err(e)) => return Err(GitError::Spawn(e)),
                Err(join) => return Err(GitError::Spawn(std::io::Error::other(join))),
            };
            Ok(GitOutput {
                stdout,
                status,
                stderr,
            })
        };
        // On timeout the future (and with it the child) is dropped, and
        // `kill_on_drop` kills git.
        tokio::time::timeout(deadline, work).await.map_err(|_| {
            if deadline == GIT_TIMEOUT {
                GitError::TimedOut
            } else {
                GitError::Failed(format!(
                    "Git timed out after {} seconds.",
                    deadline.as_secs()
                ))
            }
        })?
    }
}

/// Read `reader` to the end, keeping at most `keep` bytes (the rest is
/// drained so the writer never blocks).
async fn read_bounded<R: AsyncRead + Unpin>(
    reader: Option<R>,
    keep: usize,
) -> std::io::Result<Vec<u8>> {
    let Some(mut reader) = reader else {
        return Ok(Vec::new());
    };
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            return Ok(kept);
        }
        let room = keep.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
    }
}

/// First Git subcommand name in `args`, skipping leading global options like
/// `-c key=val` or `--literal-pathspecs`.
fn git_subcommand<'a>(args: &'a [&'a str]) -> Option<&'a str> {
    let mut index = 0;
    while let Some(&arg) = args.get(index) {
        if arg == "-c" || arg == "-C" || arg == "--git-dir" || arg == "--work-tree" {
            index += 2;
            continue;
        }
        if arg.starts_with('-') {
            index += 1;
            continue;
        }
        return Some(arg);
    }
    None
}

/// Whether `subcommand` can invoke repo-local filters, diff drivers, hooks, or
/// transport helpers configured in `.git/config`.
fn subcommand_can_exec_local_config(subcommand: Option<&str>) -> bool {
    matches!(
        subcommand,
        Some(
            "status"
                | "diff"
                | "add"
                | "switch"
                | "checkout"
                | "worktree"
                | "fetch"
                | "merge"
                | "ls-remote"
                | "submodule"
                | "checkout-index"
                | "read-tree"
                | "clean"
        )
    )
}

/// Read `.git/config` passively via `git config --local --null --list` (which
/// never executes hooks, filters, or helpers) and build `-c key=value`
/// overrides that neutralize repo-local executable directives.
pub(crate) async fn repo_local_neutralizers(dir: &Path, include_transport: bool) -> Vec<String> {
    // Fast passive check: avoid spawning an extra `git config` process when
    // `.git/config` has no filters, diff drivers, includes, or transport helpers.
    if !crate::workspace_trust::repo_config_may_need_neutralizers(dir, include_transport) {
        return Vec::new();
    }
    let mut command = crate::process::background_tokio_command("git");
    strip_git_env(&mut command);
    command
        .current_dir(dir)
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            &format!("core.hooksPath={EMPTY_HOOKS_PATH}"),
            "-c",
            "core.pager=cat",
            "-c",
            "protocol.ext.allow=never",
            "config",
            "--local",
            "--null",
            "--list",
        ])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", EMPTY_HOOKS_PATH)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let Ok(mut child) = command.spawn() else {
        return Vec::new();
    };
    let stdout = child.stdout.take();
    let work = async move {
        let bytes = read_bounded(stdout, LOCAL_CONFIG_SCAN_LIMIT).await?;
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((bytes, status))
    };
    let Ok(Ok((bytes, status))) = tokio::time::timeout(Duration::from_secs(5), work).await else {
        return Vec::new();
    };
    if !status.success() {
        return Vec::new();
    }
    neutralizers_from_null_config(&bytes, include_transport)
}

/// Parse `git config --local --null --list` bytes into `-c` override strings
/// neutralizing repo-local filters, textconv/diff commands, and transport
/// helpers.
fn neutralizers_from_null_config(bytes: &[u8], include_transport: bool) -> Vec<String> {
    use std::collections::BTreeSet;
    let mut filter_drivers: BTreeSet<String> = BTreeSet::new();
    let mut overrides: BTreeSet<String> = BTreeSet::new();
    for entry in bytes.split(|&b| b == 0).filter(|entry| !entry.is_empty()) {
        let key_bytes = entry.split(|&b| b == b'\n').next().unwrap_or(entry);
        let Ok(key) = std::str::from_utf8(key_bytes) else {
            continue;
        };
        if let Some(rest) = key.strip_prefix("filter.") {
            if let Some((driver, attr)) = rest.rsplit_once('.') {
                if !driver.is_empty() && matches!(attr, "clean" | "smudge" | "process" | "required")
                {
                    filter_drivers.insert(driver.to_owned());
                }
            }
        } else if let Some(rest) = key.strip_prefix("diff.") {
            if let Some((_, attr)) = rest.rsplit_once('.') {
                if matches!(attr, "textconv" | "command") {
                    overrides.insert(format!("{key}="));
                }
            }
        } else if include_transport {
            match key {
                "core.sshcommand" | "core.gitproxy" | "core.askpass" | "credential.helper" => {
                    overrides.insert(format!("{key}="));
                }
                _ if key.starts_with("credential.") && key.ends_with(".helper") => {
                    overrides.insert(format!("{key}="));
                }
                _ if key.starts_with("remote.")
                    && (key.ends_with(".uploadpack") || key.ends_with(".receivepack")) =>
                {
                    overrides.insert(format!("{key}="));
                }
                _ => {}
            }
        }
    }
    for driver in filter_drivers {
        overrides.insert(format!("filter.{driver}.clean="));
        overrides.insert(format!("filter.{driver}.smudge="));
        overrides.insert(format!("filter.{driver}.process="));
        overrides.insert(format!("filter.{driver}.required=false"));
    }
    overrides.into_iter().collect()
}

async fn git(dir: &Path, args: &[&str]) -> Result<GitOutput, GitError> {
    GitCommand::new(dir, args).run().await
}

/// Every tracked file of the repository at `dir`, relative to `dir`
/// (`git ls-files -z`, so unusual names arrive unquoted).
pub async fn tracked_files(dir: &Path) -> Result<Vec<String>, GitError> {
    let out = git(dir, &["ls-files", "-z"]).await?;
    if !out.success() {
        return Err(out.failure());
    }
    Ok(nul_paths(&out.stdout))
}

fn nul_paths(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect()
}

/// Files under `dir` changed by the last `commits` commits, newest first,
/// one entry per change. Use the same unquoted, relative paths as
/// [`tracked_files`] even when the project is a subdirectory.
pub async fn recently_changed_files(dir: &Path, commits: u32) -> Result<Vec<String>, GitError> {
    let count = commits.to_string();
    let out = git(
        dir,
        &[
            "log",
            "--relative",
            "--name-only",
            "-z",
            "--pretty=format:",
            "-n",
            &count,
        ],
    )
    .await?;
    if !out.success() {
        if out.stderr.contains("does not have any commits") {
            return Ok(Vec::new());
        }
        return Err(out.failure());
    }
    Ok(nul_paths(&out.stdout))
}

pub(crate) async fn current_branch_matches(dir: &Path, branch: &str) -> Result<bool, GitError> {
    let out = git(dir, &["symbolic-ref", "--quiet", "HEAD"]).await?;
    Ok(out.success() && out.stdout_lossy().trim_end() == format!("refs/heads/{branch}"))
}

/// Check tracked edits separately from other files so even tracked paths in
/// node_modules are protected. Any output is enough, including non-UTF-8 names.
pub(crate) async fn has_protected_worktree_files(
    dir: &Path,
    keep: bruhs_models::coordination::worktree::KeepWhen,
) -> Result<bool, GitError> {
    use bruhs_models::coordination::worktree::KeepWhen;
    let tracked = [
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=no",
        "--ignore-submodules=none",
    ];
    let others: &[&str] = match keep {
        KeepWhen::TrackedChanges => &[],
        KeepWhen::UncommittedChanges => &[
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--directory",
            "--no-empty-directory",
        ],
        KeepWhen::AnyLocalFiles => &[
            "ls-files",
            "-z",
            "--others",
            "--directory",
            "--no-empty-directory",
            "--",
            ".",
            ":(exclude,glob)**/node_modules/**",
        ],
    };
    for args in [tracked.as_slice(), others]
        .into_iter()
        .filter(|args| !args.is_empty())
    {
        let out = GitCommand::new(dir, args).cap_stdout(1).run().await?;
        if out.capped() {
            return Ok(true);
        }
        if !out.success() {
            return Err(out.failure());
        }
        if !out.stderr.trim().is_empty() {
            return Err(GitError::Failed(out.stderr));
        }
        if !out.stdout.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Bind a read-only review to HEAD, index entries and pending file contents.
/// Porcelain paths are repository-relative even for a nested project. Never
/// stage untracked files or write their contents into the Git object store.
pub(crate) async fn review_fingerprint(dir: &Path) -> Result<String, GitError> {
    let prefix = git(dir, &["rev-parse", "--show-prefix"]).await?;
    if !prefix.success() {
        return Err(prefix.failure());
    }
    let invalid = || GitError::Failed("Cannot identify the reviewed workspace files.".into());
    let prefix = std::str::from_utf8(&prefix.stdout)
        .map_err(|_| invalid())?
        .strip_suffix('\n')
        .ok_or_else(invalid)?;
    let out = git(
        dir,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--no-ahead-behind",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=none",
            "--",
            ".",
        ],
    )
    .await?;
    if !out.success() {
        return Err(out.failure());
    }
    let status = String::from_utf8(out.stdout).map_err(|_| invalid())?;
    let (identity, files) = review_inputs(prefix, &status)?;
    crate::delivery::DeliveryService::fingerprint_files(dir, &files, identity)
        .await
        .map_err(|error| GitError::Failed(error.to_string()))
}

/// Porcelain v2 with -z uses repository-relative paths, even from a subdirectory.
fn review_inputs(prefix: &str, status: &str) -> Result<(String, Vec<String>), GitError> {
    let invalid = || GitError::Failed("Cannot identify the reviewed workspace files.".into());
    let mut identity = String::from("review-v1\0");
    let mut files = Vec::new();
    let mut head = false;
    for record in status.split_terminator('\0') {
        if let Some(oid) = record.strip_prefix("# branch.oid ") {
            if head || oid.is_empty() {
                return Err(invalid());
            }
            head = true;
        } else if record.starts_with("# ") {
            continue;
        } else {
            let name = if let Some(name) = record.strip_prefix("? ") {
                name
            } else if record.starts_with("1 ") {
                record.splitn(9, ' ').nth(8).ok_or_else(invalid)?
            } else {
                // Unmerged entries and unknown record kinds cannot prove freshness.
                return Err(invalid());
            };
            let relative = name.strip_prefix(prefix).ok_or_else(invalid)?;
            if relative.is_empty()
                || Path::new(relative)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                return Err(invalid());
            }
            files.push(relative.to_owned());
        }
        identity.push_str(record);
        identity.push('\0');
    }
    if !head || !status.ends_with('\0') {
        return Err(invalid());
    }
    Ok((identity, files))
}

/// Branch / ahead-behind / dirty files for the working tree at `dir`.
pub async fn status(dir: &Path) -> Result<GitStatus, GitError> {
    let out = git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-b",
            "-z",
            "--untracked-files=normal",
        ],
    )
    .await?;
    if !out.success() {
        return Err(out.failure());
    }
    Ok(parse_porcelain(&out.stdout_lossy()))
}

const DIFF_ARGS: &[&str] = &["--no-color", "--no-ext-diff", "--no-textconv"];

/// `git diff HEAD` plus untracked files rendered as additions, as one
/// unified diff of at most [`DIFF_LIMIT_BYTES`]. Falls back to the index
/// diff on an unborn HEAD.
pub async fn diff(dir: &Path) -> Result<GitDiff, GitError> {
    diff_with_whitespace(dir, false).await
}

/// Read the working tree using Git’s whitespace comparison when requested.
pub async fn diff_with_whitespace(
    dir: &Path,
    ignore_whitespace: bool,
) -> Result<GitDiff, GitError> {
    diff_paths(dir, ignore_whitespace, &[]).await
}

pub(crate) async fn diff_paths(
    dir: &Path,
    ignore_whitespace: bool,
    files: &[String],
) -> Result<GitDiff, GitError> {
    let mut paths = vec!["--"];
    paths.extend(files.iter().map(String::as_str));
    let extra: &[&str] = if ignore_whitespace {
        &["--ignore-all-space"]
    } else {
        &[]
    };
    let head_args = [
        &["--literal-pathspecs", "diff", "HEAD"][..],
        DIFF_ARGS,
        extra,
        &paths,
    ]
    .concat();
    let mut out = GitCommand::new(dir, &head_args)
        .cap_stdout(DIFF_LIMIT_BYTES)
        .run()
        .await?;
    if !out.capped() && !out.success() {
        let index_args = [
            &["--literal-pathspecs", "diff"][..],
            DIFF_ARGS,
            extra,
            &paths,
        ]
        .concat();
        out = GitCommand::new(dir, &index_args)
            .cap_stdout(DIFF_LIMIT_BYTES)
            .run()
            .await?;
        if !out.capped() && !out.success() {
            return Err(out.failure());
        }
    }
    let mut bytes = out.stdout;
    if bytes.len() > DIFF_LIMIT_BYTES {
        return Ok(finish(bytes, true));
    }

    let (files, mut truncated) = untracked_files(dir, &paths).await?;
    if !files.is_empty() {
        let budget = DIFF_LIMIT_BYTES - bytes.len();
        let (mut more, complete) = untracked_diff(dir, &files, budget, &[]).await?;
        truncated |= !complete || more.len() > budget;
        bytes.append(&mut more);
    }
    Ok(finish(bytes, truncated))
}

/// Bounded merge-base diff for a pull request draft, including large changes.
pub(crate) async fn committed_diff(
    dir: &Path,
    base: &str,
    head: &str,
) -> Result<GitDiff, GitError> {
    let range = format!("{base}...{head}");
    let output = GitCommand::new(
        dir,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            &range,
            "--",
        ],
    )
    .cap_stdout(DIFF_LIMIT_BYTES)
    .run()
    .await?;
    if !output.capped() && !output.success() {
        return Err(output.failure());
    }
    let truncated = output.capped();
    Ok(finish(output.stdout, truncated))
}

/// Lossy-decode `bytes`, cut to [`DIFF_LIMIT_BYTES`] on a char boundary.
fn finish(bytes: Vec<u8>, truncated: bool) -> GitDiff {
    let mut diff = String::from_utf8_lossy(&bytes).into_owned();
    let cut = diff.len() > DIFF_LIMIT_BYTES;
    truncate_utf8(&mut diff, DIFF_LIMIT_BYTES);
    GitDiff {
        diff,
        truncated: truncated || cut,
    }
}

/// Up to [`UNTRACKED_LIMIT`] untracked, non-ignored paths, and whether
/// there were more.
/// Paths are the raw bytes git printed (not decoded), so names that are not
/// UTF-8 reach `git add` unchanged.
async fn untracked_files(dir: &Path, paths: &[&str]) -> Result<(Vec<Vec<u8>>, bool), GitError> {
    let args = [
        &[
            "--literal-pathspecs",
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
        ][..],
        paths,
    ]
    .concat();
    let out = git(dir, &args).await?;
    if !out.success() {
        return Err(out.failure());
    }
    let mut files: Vec<Vec<u8>> = out
        .stdout
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(<[u8]>::to_vec)
        .collect();
    let more = files.len() > UNTRACKED_LIMIT;
    files.truncate(UNTRACKED_LIMIT);
    Ok((files, more))
}

/// `dir/<raw>` as a filesystem path.
fn repo_path(dir: &Path, raw: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        dir.join(std::ffi::OsStr::from_bytes(raw))
    }
    #[cfg(not(unix))]
    {
        dir.join(String::from_utf8_lossy(raw).as_ref())
    }
}

/// NUL-terminated pathspec list for `--pathspec-from-file=- --pathspec-file-nul`.
fn nul_list(files: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(files.iter().map(|f| f.len() + 1).sum());
    for file in files {
        out.extend_from_slice(file);
        out.push(0);
    }
    out
}

/// Add `files` intent-to-add to the scratch `index`.
async fn add_intent_to_add(
    dir: &Path,
    index: &ScratchIndex,
    files: &[Vec<u8>],
) -> Result<GitOutput, GitError> {
    GitCommand::new(
        dir,
        &[
            "--literal-pathspecs",
            "add",
            "--intent-to-add",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ],
    )
    .env("GIT_INDEX_FILE", index.0.as_os_str())
    .stdin(nul_list(files))
    .run()
    .await
}

/// Temp index file, removed (with any lock file) on drop.
struct ScratchIndex(PathBuf);

impl ScratchIndex {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("bruhs-git-index-{}", bruhs_models::Uuid::new_v4())))
    }
}

impl Drop for ScratchIndex {
    fn drop(&mut self) {
        // Best effort: git may not have created either file.
        let _ = std::fs::remove_file(&self.0);
        let mut lock = self.0.clone().into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
    }
}

/// `files` rendered by git itself as new-file diffs, in two processes no
/// matter how many files: they are added intent-to-add to a scratch index
/// (the real index is never touched) and that index is diffed against the
/// work tree. Output is capped at `budget + 1` bytes.
///
/// Untracked files come and go while this runs. If the add fails (a listed
/// file vanished, so its pathspec matches nothing) it is retried once with
/// the files that still exist; if git still refuses, or the diff itself
/// fails, the untracked part is left out. The `bool` is `false` whenever
/// something was left out, so the caller can mark the diff truncated.
async fn untracked_diff(
    dir: &Path,
    files: &[Vec<u8>],
    budget: usize,
    conversion: &[&str],
) -> Result<(Vec<u8>, bool), GitError> {
    let index = ScratchIndex::new();
    let mut complete = true;
    let mut added = add_intent_to_add(dir, &index, files).await?;
    if !added.success() {
        let mut present = Vec::with_capacity(files.len());
        for file in files {
            if tokio::fs::symlink_metadata(repo_path(dir, file))
                .await
                .is_ok()
            {
                present.push(file.clone());
            }
        }
        tracing::debug!(
            "git add -N failed ({}); retrying with {} of {} untracked files",
            added.stderr.trim(),
            present.len(),
            files.len()
        );
        complete = false;
        if present.is_empty() {
            return Ok((Vec::new(), complete));
        }
        added = add_intent_to_add(dir, &index, &present).await?;
        if !added.success() {
            tracing::warn!(
                "leaving untracked files out of the diff: git add -N failed: {}",
                added.stderr.trim()
            );
            return Ok((Vec::new(), complete));
        }
    }
    let diff_args = [&["diff"][..], DIFF_ARGS, conversion].concat();
    let out = GitCommand::new(dir, &diff_args)
        .env("GIT_INDEX_FILE", index.0.as_os_str())
        .cap_stdout(budget)
        .run()
        .await?;
    if !out.capped() && !out.success() {
        tracing::warn!(
            "leaving untracked files out of the diff: git diff failed: {}",
            out.stderr.trim()
        );
        return Ok((Vec::new(), false));
    }
    Ok((out.stdout, complete))
}

/// Local branches (most recent commit first, current first) and the
/// current branch name (`None` when detached or not a repo).
pub async fn branches(dir: &Path) -> Result<Branches, GitError> {
    let list = git(
        dir,
        &[
            "branch",
            "--format=%(refname:short)",
            "--sort=-committerdate",
        ],
    )
    .await?;
    if !list.success() {
        return Err(list.failure());
    }
    let head = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let current = if head.success() {
        let name = head.stdout_lossy().trim().to_string();
        (!name.is_empty() && name != "HEAD").then_some(name)
    } else {
        None
    };
    let branches = parse_branch_list(&list.stdout_lossy(), current.as_deref());
    Ok(Branches { current, branches })
}

/// Switch the work tree at `dir` to the existing local branch `branch`.
///
/// The name must pass git's ref rules and name an existing
/// `refs/heads/<branch>`; it is then passed after `--` to `git switch`, so
/// it can never be read as a pathspec (`git checkout .` discards every
/// unstaged change) or an option. `git switch` refuses to overwrite local
/// changes.
pub async fn checkout(dir: &Path, branch: &str) -> Result<(), GitError> {
    let branch = BranchName::try_from(branch)?;
    let refname = format!("refs/heads/{branch}");
    let verify = GitCommand::new(dir, &["rev-parse", "--verify", "--quiet", &refname])
        .run()
        .await?;
    if !verify.success() {
        return Err(GitError::UnknownBranch(branch.into()));
    }
    let out = GitCommand::new(dir, &["switch", "--no-guess", "--", branch.as_str()])
        .respect_trusted_hooks()
        .run()
        .await?;
    if out.success() {
        Ok(())
    } else {
        Err(out.failure())
    }
}

/// Bruhs data directory `worktrees/`, where new worktrees are created.
pub fn worktrees_root() -> Result<PathBuf, GitError> {
    crate::worktrees::locations::active().map_err(|e| GitError::Failed(e.to_string()))
}

/// Destination for a worktree of `project` on `branch`.
pub fn worktree_dest(project: &Path, branch: &str) -> Result<PathBuf, GitError> {
    let name = project.to_string_lossy();
    let root = worktrees_root()?;
    let dest = root
        .join(bruhs_models::logic::run_place::worktree_project_dir(&name))
        .join(bruhs_models::logic::run_place::worktree_dir_name(
            BranchName::try_from(branch)?.as_str(),
        ));
    if !resolve(&dest).starts_with(resolve(&root)) {
        return Err(GitError::Failed(
            "The worktree path points outside its managed folder.".into(),
        ));
    }
    Ok(dest)
}

/// Fetch a validated GitHub pull request into a managed checkout and run saved setup.
/// The caller must first confirm checkout and setup with the user.
pub async fn checkout_linked_pull(
    repo: &Path,
    pull: &bruhs_models::logic::app_link::PromptPullRequest,
    checkout_id: bruhs_models::Uuid,
    setup: &[SetupAction],
) -> Result<(PathBuf, String), GitError> {
    let branch = pull.checkout_branch(checkout_id);
    let dest = worktree_dest(repo, &branch)?;
    checkout_linked_pull_at(repo, pull, checkout_id, &dest, setup).await?;
    Ok((dest, branch))
}

/// Check out a pull request at the managed destination that the calling surface validated.
pub async fn checkout_linked_pull_at(
    repo: &Path,
    pull: &bruhs_models::logic::app_link::PromptPullRequest,
    checkout_id: bruhs_models::Uuid,
    dest: &Path,
    setup: &[SetupAction],
) -> Result<(), GitError> {
    if !project_identity(repo)
        .await
        .is_some_and(|identity| pull.repository.matches_remote(&identity.repository))
    {
        return Err(GitError::Failed(
            "the project no longer matches the pull request".into(),
        ));
    }
    let branch = pull.checkout_branch(checkout_id);
    if resolve(dest) != resolve(&worktree_dest(repo, &branch)?) {
        return Err(GitError::Failed(
            "The pull request worktree path is invalid.".into(),
        ));
    }
    let matches_branch = || async {
        Ok::<_, GitError>(worktree_branch(repo, dest).await?.flatten().as_deref() == Some(&branch))
    };
    if dest.exists() {
        if !matches_branch().await? {
            return Err(GitError::Failed(
                "The pull request worktree path is already in use.".into(),
            ));
        }
    } else {
        let remote = pull.repository.clone_url();
        let result = checkout_pull_head(
            repo,
            dest,
            &branch,
            &remote,
            pull.number,
            bruhs_models::Uuid::new_v4(),
        )
        .await;
        if result.is_err() && (!dest.exists() || !matches_branch().await?) {
            result?;
        }
    }
    run_project_setup(dest, setup).await
}

async fn checkout_pull_head(
    repo: &Path,
    dest: &Path,
    branch: &str,
    remote: &str,
    number: u64,
    checkout_id: bruhs_models::Uuid,
) -> Result<(), GitError> {
    let temp_ref = format!("refs/bruhs/pull-requests/{checkout_id}");
    let refspec = format!("refs/pull/{number}/head:{temp_ref}");
    let result = async {
        let fetched = GitCommand::new(
            repo,
            &[
                "fetch",
                "--no-tags",
                "--no-write-fetch-head",
                "--",
                remote,
                &refspec,
            ],
        )
        .allow_network()
        .run()
        .await?;
        if !fetched.success() {
            return Err(fetched.failure());
        }
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let path = dest
            .to_str()
            .ok_or_else(|| GitError::Failed("worktree path is not UTF-8".into()))?;
        let branch_ref = format!("refs/heads/{branch}");
        let existing = git(repo, &["rev-parse", "--verify", "--quiet", &branch_ref]).await?;
        let added = if existing.success() {
            let fetched = git(repo, &["rev-parse", "--verify", &temp_ref]).await?;
            if !fetched.success() || fetched.stdout != existing.stdout {
                return Err(GitError::Failed(
                    "The pull request worktree branch already has a different revision.".into(),
                ));
            }
            git(repo, &["worktree", "add", "--", path, branch]).await?
        } else {
            git(
                repo,
                &["worktree", "add", "-b", branch, "--", path, &temp_ref],
            )
            .await?
        };
        if !added.success() {
            return Err(added.failure());
        }
        Ok(())
    }
    .await;
    let _ = git(repo, &["update-ref", "-d", &temp_ref]).await;
    result
}

/// Add a worktree of `repo` at `dest` on `branch`, starting from `base`
/// when `branch` does not exist yet.
///
/// A second call is a no-op when `dest` already exists and its HEAD is
/// `branch`. The checkout at `repo` is left on its current branch.
///
/// Git checks the worktree out as usual. Then, unless the project turns it
/// off (`.bruhs/config.json` `worktree`), the checkout's ignored build
/// folders are cloned in copy-on-write, so the agent's first build or
/// install starts warm at almost no disk cost; see `docs/workbench.md`.
pub async fn add_worktree(
    repo: &Path,
    base: &str,
    dest: &Path,
    branch: &str,
) -> Result<(), GitError> {
    add_worktree_with_preferences(repo, base, dest, branch, Default::default()).await
}

/// Create a checkout from the chosen starting point and populate its submodules.
/// Retrying after a submodule failure resumes initialization in the same checkout.
pub async fn add_worktree_with_preferences(
    repo: &Path,
    base: &str,
    dest: &Path,
    branch: &str,
    prefs: bruhs_models::logic::run_place::WorktreePreferences,
) -> Result<(), GitError> {
    add_worktree_inner(repo, base, dest, branch, prefs, None).await
}

async fn add_worktree_inner(
    repo: &Path,
    base: &str,
    dest: &Path,
    branch: &str,
    prefs: bruhs_models::logic::run_place::WorktreePreferences,
    new_thread: Option<&str>,
) -> Result<(), GitError> {
    let branch = BranchName::try_from(branch)?;
    let base = BranchName::try_from(base)?;
    let base_ref = format!("refs/heads/{base}");
    let verify_base = GitCommand::new(repo, &["rev-parse", "--verify", "--quiet", &base_ref])
        .run()
        .await?;
    if !verify_base.success() {
        return Err(GitError::UnknownBranch(base.into()));
    }

    if dest.exists() {
        if new_thread.is_none()
            && resolve(repo) != resolve(dest)
            && worktree_branch(repo, dest).await?.flatten().as_deref() == Some(branch.as_str())
        {
            return initialize_worktree_submodules(repo, dest, prefs.submodules).await;
        }
        return Err(GitError::Failed(
            "worktree destination already exists".into(),
        ));
    }

    if let Some(parent) = dest.parent() {
        if new_thread.is_some() {
            crate::worktrees::create_project_dir(parent)
        } else {
            std::fs::create_dir_all(parent)
        }
        .map_err(|error| GitError::Failed(error.to_string()))?;
    }

    let dest_string = dest.to_string_lossy().into_owned();
    let branch_ref = format!("refs/heads/{branch}");
    let existing = GitCommand::new(repo, &["rev-parse", "--verify", "--quiet", &branch_ref])
        .run()
        .await?;
    let create_branch = !existing.success() || new_thread.is_some();
    let remote = if create_branch && prefs.start_from_remote {
        remote_worktree_base(repo, base.as_str()).await?
    } else {
        None
    };
    let start = if create_branch {
        remote.as_deref().unwrap_or(base.as_str())
    } else {
        branch.as_str()
    };
    let new_branch = create_branch.then_some(branch.as_str());
    #[cfg(target_os = "macos")]
    let cached = Box::pin(checkout_cache::try_checkout(repo, dest, new_branch, start)).await?;
    #[cfg(not(target_os = "macos"))]
    let cached = false;
    if !cached {
        register_checkout(repo, &dest_string, new_branch, start, false).await?;
    }
    #[cfg(target_os = "macos")]
    checkout_cache::warm_after_checkout(dest);
    if let Some(identity) = new_thread {
        thread_worktree::write_owner(dest, branch.as_str(), identity).await?;
    }
    initialize_worktree_submodules(repo, dest, prefs.submodules).await?;
    let seeded = seed_worktree_build_dirs(repo, dest).await;
    if !seeded.is_empty() {
        tracing::info!(
            "worktree {} shares build folders {seeded:?} with {}",
            dest.display(),
            repo.display()
        );
    }
    Ok(())
}

async fn register_checkout(
    repo: &Path,
    destination: &str,
    new_branch: Option<&str>,
    start: &str,
    no_checkout: bool,
) -> Result<(), GitError> {
    let mut args = vec!["worktree", "add"];
    if no_checkout {
        args.push("--no-checkout");
    }
    if let Some(branch) = new_branch {
        args.extend(["-b", branch]);
    }
    args.extend(["--", destination, start]);
    let out = GitCommand::new(repo, &args)
        .respect_trusted_hooks()
        .run()
        .await?;
    if out.success() {
        Ok(())
    } else {
        Err(out.failure())
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectCheckoutDefaults {
    pub submodules: Option<bruhs_models::logic::run_place::WorktreeSubmodules>,
    pub placement: Option<bruhs_models::logic::run_place::WorkspaceChoice>,
}

/// Read the repository defaults off the UI thread. An absent or invalid field inherits.
pub fn project_checkout_defaults(project: &Path) -> ProjectCheckoutDefaults {
    use bruhs_models::logic::run_place::{WorkspaceChoice, WorktreeSubmodules};
    let Some(config) = read_project_config(project) else {
        return ProjectCheckoutDefaults::default();
    };
    ProjectCheckoutDefaults {
        submodules: config
            .get("worktreeSubmodules")
            .and_then(|v| v.as_str())
            .and_then(WorktreeSubmodules::parse_choice),
        placement: match config.get("defaultThreadEnvMode").and_then(|v| v.as_str()) {
            Some("local") => Some(WorkspaceChoice::Checkout),
            Some("worktree") => Some(WorkspaceChoice::NewWorktree),
            _ => None,
        },
    }
}

pub fn project_submodules(
    project: &Path,
) -> Option<bruhs_models::logic::run_place::WorktreeSubmodules> {
    project_checkout_defaults(project).submodules
}

fn read_project_config(project: &Path) -> Option<serde_json::Value> {
    use std::io::Read;

    const MAX_BYTES: u64 = 64 * 1024;
    let path = project.join("bruhs.json");
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&data).ok()
}

async fn initialize_worktree_submodules(
    project: &Path,
    checkout: &Path,
    mode: bruhs_models::logic::run_place::WorktreeSubmodules,
) -> Result<(), GitError> {
    use bruhs_models::logic::run_place::WorktreeSubmodules;
    let mode = if mode == WorktreeSubmodules::FromProject {
        if !crate::workspace_trust::is_trusted(project) {
            tracing::info!(
                "skipping automatic submodule initialization for untrusted workspace {}",
                project.display()
            );
            return Ok(());
        }
        let project = project.to_path_buf();
        tokio::task::spawn_blocking(move || project_submodules(&project))
            .await
            .map_err(|err| GitError::Failed(err.to_string()))?
            .unwrap_or(WorktreeSubmodules::Recursive)
    } else {
        mode
    };
    let args: &[&str] = match mode {
        WorktreeSubmodules::None => return Ok(()),
        WorktreeSubmodules::TopLevel => &["submodule", "update", "--init"],
        WorktreeSubmodules::FromProject | WorktreeSubmodules::Recursive => {
            &["submodule", "update", "--init", "--recursive"]
        }
    };
    let update = GitCommand::new(checkout, args)
        .allow_network()
        .respect_trusted_hooks()
        .env("GIT_TERMINAL_PROMPT", "0")
        .run()
        .await?;
    if update.success() {
        Ok(())
    } else {
        Err(update.failure())
    }
}

/// Resolve the tracked branch on the remote (or the same name on origin).
/// A missing remote branch falls back to the local base. A transport error
/// is reported so the user can retry without silently branching from old code.
async fn remote_worktree_base(repo: &Path, base: &str) -> Result<Option<String>, GitError> {
    let local_ref = format!("refs/heads/{base}");
    let upstream = git(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream:remotename)%09%(upstream:remoteref)",
            &local_ref,
        ],
    )
    .await?;
    if !upstream.success() {
        return Err(upstream.failure());
    }
    let text = upstream.stdout_lossy();
    let fallback = format!("refs/heads/{base}");
    let (remote, remote_ref) = text
        .trim_end()
        .split_once('\t')
        .filter(|(remote, reference)| !remote.is_empty() && reference.starts_with("refs/heads/"))
        .unwrap_or(("origin", fallback.as_str()));
    if remote == "." {
        return Ok(Some(remote_ref.to_owned()));
    }
    let remotes = git(repo, &["remote"]).await?;
    if !remotes.success() {
        return Err(remotes.failure());
    }
    if !remotes.stdout_lossy().lines().any(|entry| entry == remote) {
        return Ok(None);
    }
    let advertised = GitCommand::new(
        repo,
        &[
            "ls-remote",
            "--exit-code",
            "--heads",
            "--",
            remote,
            remote_ref,
        ],
    )
    .allow_network()
    .respect_trusted_hooks()
    .env("GIT_TERMINAL_PROMPT", "0")
    .run()
    .await?;
    if advertised.status.and_then(|s| s.code()) == Some(2) {
        return Ok(None);
    }
    if !advertised.success() {
        return Err(advertised.failure());
    }
    let revision = advertised
        .stdout_lossy()
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(oid, reference)| {
            *reference == remote_ref
                && matches!(oid.len(), 40 | 64)
                && oid.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(|(oid, _)| oid.to_owned())
        .ok_or_else(|| {
            GitError::Failed("Git did not return the requested remote revision.".into())
        })?;
    if !git(repo, &["cat-file", "-e", &format!("{revision}^{{commit}}")])
        .await?
        .success()
    {
        let fetch = GitCommand::new(
            repo,
            &[
                "fetch",
                "--no-tags",
                "--no-write-fetch-head",
                "--",
                remote,
                remote_ref,
            ],
        )
        .allow_network()
        .respect_trusted_hooks()
        .env("GIT_TERMINAL_PROMPT", "0")
        .run()
        .await?;
        if !fetch.success() {
            return Err(fetch.failure());
        }
    }
    Ok(Some(revision))
}

/// Clone the build folders of `repo`'s checkout into the checked-out
/// worktree at `dest`: [`add_worktree`] calls it, and so does delivery after
/// its reviewed `git worktree add`. Best effort, and off when the project
/// says so.
pub async fn seed_worktree_build_dirs(repo: &Path, dest: &Path) -> Vec<String> {
    let Some(root) = cow::toplevel(repo).await else {
        return Vec::new();
    };
    let config = cow::options(&root).await;
    if !config.copy_on_write {
        return Vec::new();
    }
    cow::seed_build_dirs(&root, dest, &config).await
}

/// The branch checked out in `repo`'s linked worktree at `path`, from
/// `git worktree list --porcelain -z`. `Ok(None)` when Git does not list
/// that worktree; `Ok(Some(None))` when its HEAD is detached.
pub async fn worktree_branch(repo: &Path, path: &Path) -> Result<Option<Option<String>>, GitError> {
    let wanted = resolve(path);
    Ok(registered_worktrees(repo)
        .await?
        .into_iter()
        .find(|(listed, _)| resolve(listed) == wanted)
        .map(|(_, branch)| branch))
}

/// `path` with its nearest existing ancestor's symlinks resolved, so a
/// folder that is gone still compares equal to Git's resolved record of it
/// (`/var/…` and `/private/var/…` on macOS).
fn resolve(path: &Path) -> PathBuf {
    let mut existing = path;
    loop {
        if let Ok(resolved) = std::fs::canonicalize(existing) {
            // `join("")` would add a trailing separator.
            return match path.strip_prefix(existing) {
                Ok(rest) if !rest.as_os_str().is_empty() => resolved.join(rest),
                _ => resolved,
            };
        }
        match existing.parent() {
            Some(parent) => existing = parent,
            None => return path.to_path_buf(),
        }
    }
}

/// Whether `repo` has the local branch `branch`.
pub async fn branch_exists(repo: &Path, branch: &str) -> Result<bool, GitError> {
    let reference = format!("refs/heads/{branch}");
    Ok(git(repo, &["rev-parse", "--verify", "--quiet", &reference])
        .await?
        .success())
}

/// The main checkout a linked worktree at `worktree` belongs to: the parent
/// of the common Git directory. `None` for a bare repository or no repository.
pub async fn main_checkout(worktree: &Path) -> Option<PathBuf> {
    let common = common_git_dir(worktree).await.ok()?;
    (common.file_name()? == ".git")
        .then(|| common.parent().map(Path::to_path_buf))
        .flatten()
}

/// Shared repository identity, including when a working copy uses a separate Git directory.
pub(crate) async fn common_git_dir(checkout: &Path) -> Result<PathBuf, GitError> {
    let out = git(
        checkout,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?;
    if !out.success() {
        return Err(out.failure());
    }
    Ok(PathBuf::from(out.stdout_lossy().trim()))
}

/// Every worktree of `repo`, the main one included.
pub async fn worktree_paths(repo: &Path) -> Result<Vec<PathBuf>, GitError> {
    Ok(registered_worktrees(repo)
        .await?
        .into_iter()
        .map(|(path, _)| path)
        .collect())
}

pub(crate) async fn registered_worktrees(
    repo: &Path,
) -> Result<Vec<(PathBuf, Option<String>)>, GitError> {
    let out = git(repo, &["worktree", "list", "--porcelain", "-z"]).await?;
    if !out.success() {
        return Err(out.failure());
    }
    Ok(parse_worktree_list(&out.stdout))
}

/// `(path, branch)` per entry of `git worktree list --porcelain -z`.
pub(crate) fn parse_worktree_list(stdout: &[u8]) -> Vec<(PathBuf, Option<String>)> {
    let mut entries = Vec::new();
    let mut current: Option<(PathBuf, Option<String>)> = None;
    for field in stdout.split(|byte| *byte == 0) {
        let field = String::from_utf8_lossy(field);
        if let Some(path) = field.strip_prefix("worktree ") {
            entries.extend(current.take());
            current = Some((PathBuf::from(path), None));
        } else if let Some(branch) = field.strip_prefix("branch refs/heads/") {
            if let Some((_, slot)) = current.as_mut() {
                *slot = Some(branch.to_string());
            }
        }
    }
    entries.extend(current);
    entries
}

/// Delete `repo`'s linked worktree at `path` with `git worktree remove`,
/// without `--force`: Git refuses one with tracked changes or untracked
/// files, and deletes ignored build output along with it. Its branch stays.
pub async fn remove_worktree(repo: &Path, path: &Path) -> Result<(), GitError> {
    let path = path.to_string_lossy().into_owned();
    let out = git(repo, &["worktree", "remove", &path]).await?;
    if out.success() {
        Ok(())
    } else {
        Err(out.failure())
    }
}

/// Delete the folder tree at `path`, first making its folders writable,
/// since build output can contain read-only folders.
pub fn remove_tree(path: &Path) -> std::io::Result<()> {
    clone_fs::remove_partial(path)
}

/// Tree with no entries. `git hash-object -t tree --stdin </dev/null`.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// A 40-character hex object id. Not a proof that the object is a tree.
pub fn is_tree_oid(oid: &str) -> bool {
    oid.len() == 40 && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn add_reported_nothing(stderr: &str) -> bool {
    let stderr = stderr.to_ascii_lowercase();
    stderr.contains("nothing specified")
        || stderr.contains("nothing added")
        || stderr.contains("did not match any file")
}

/// Tree of `dir`'s worktree at this moment, including tracked files and
/// non-ignored untracked files. The repository's own index is left alone:
/// the snapshot uses a private `GIT_INDEX_FILE`.
///
/// Callers that talk to a user worktree must confine `dir` with
/// [`ensure_bruhs_worktree`] first. This function itself accepts any
/// repository so a test can use a temp dir.
pub async fn snapshot_worktree(dir: &Path) -> Result<String, GitError> {
    let index_dir =
        bruhs_os::temp::tempdir().map_err(|error| GitError::Failed(error.to_string()))?;
    let index_file = index_dir.path().join("index").into_os_string();
    // An empty index makes `add -A` skip even tracked paths covered by
    // ignore rules. Seed just those paths from this checkout's live index
    // (including staged additions and intent-to-add, excluding staged
    // deletions). Git resolves linked and split indexes in one read. Keep
    // the stage records NUL-delimited so every filename survives intact.
    let ignored = git(
        dir,
        &[
            "ls-files",
            "--cached",
            "--ignored",
            "--exclude-standard",
            "--stage",
            "-z",
        ],
    )
    .await?;
    if !ignored.success() {
        return Err(ignored.failure());
    }
    if !ignored.stdout.is_empty() {
        let seed = GitCommand::new(dir, &["update-index", "-z", "--index-info"])
            .env("GIT_INDEX_FILE", index_file.clone())
            .stdin(ignored.stdout)
            .run()
            .await?;
        if !seed.success() {
            return Err(seed.failure());
        }
    }
    let add = GitCommand::new(dir, &["add", "-A"])
        .env("GIT_INDEX_FILE", index_file.clone())
        .run()
        .await?;
    if !add.success() {
        if add_reported_nothing(&add.stderr) {
            return Ok(EMPTY_TREE.to_string());
        }
        return Err(add.failure());
    }
    let written = GitCommand::new(dir, &["write-tree"])
        .env("GIT_INDEX_FILE", index_file)
        .run()
        .await?;
    if !written.success() {
        return Err(written.failure());
    }
    let oid = written.stdout_lossy();
    let oid = oid.trim();
    if !is_tree_oid(oid) {
        return Err(GitError::Failed(format!("git write-tree returned {oid:?}")));
    }
    Ok(oid.to_string())
}

/// Put `dir`'s worktree and index back to `tree`. Files created after the
/// snapshot are removed. Ignored files stay (`git clean -fd`, not `-x`).
///
/// `tree` has to be a tree object in this repository. Callers must confine
/// `dir` with [`ensure_bruhs_worktree`] before calling this on a user path.
pub async fn restore_worktree(dir: &Path, tree: &str) -> Result<(), GitError> {
    let tree = tree.trim();
    if !is_tree_oid(tree) {
        return Err(GitError::Failed("checkpoint is not a tree".into()));
    }
    let kind = GitCommand::new(dir, &["cat-file", "-t", tree])
        .run()
        .await?;
    if !kind.success() || kind.stdout_lossy().trim() != "tree" {
        return Err(GitError::Failed("checkpoint is not a tree".into()));
    }
    let read = GitCommand::new(dir, &["read-tree", "--reset", tree])
        .run()
        .await?;
    if !read.success() {
        return Err(read.failure());
    }
    let checkout = GitCommand::new(dir, &["checkout-index", "-a", "-f"])
        .run()
        .await?;
    if !checkout.success() {
        return Err(checkout.failure());
    }
    let clean = GitCommand::new(dir, &["clean", "-fd"]).run().await?;
    if clean.success() {
        Ok(())
    } else {
        Err(clean.failure())
    }
}

/// Canonical `path` when it lives under the bruhs worktrees root.
///
/// The root is created when it is missing. A path that does not exist, or
/// that canonicalizes outside that root, is refused. Snapshot and restore
/// do not call this, so a temp repository can still be tested.
pub fn ensure_bruhs_worktree(path: &Path) -> Result<PathBuf, GitError> {
    let path = std::fs::canonicalize(path).map_err(|e| GitError::Failed(e.to_string()))?;
    if crate::worktrees::locations::for_path(&path)
        .map_err(|e| GitError::Failed(e.to_string()))?
        .is_some()
    {
        Ok(path)
    } else {
        Err(GitError::Failed("path is not a bruhs worktree".into()))
    }
}

#[cfg(test)]
mod tests;
