use super::*;
use bruhs_models::logic::git::{is_valid_branch, DirtyFile, FileStatus};

#[tokio::test]
async fn linked_pull_checkout_uses_the_pull_head_and_preserves_the_original_checkout() {
    let source = Repo::new();
    source.write("README.md", "pull request change\n");
    source.git(&["commit", "-q", "-am", "pull head"]);
    source.git(&["update-ref", "refs/pull/42/head", "HEAD"]);
    let local = Repo::new();
    local.write("README.md", "local change\n");
    let output = bruhs_os::temp::tempdir().unwrap();
    let checkout = output.path().join("review");
    checkout_pull_head(
        local.path(),
        &checkout,
        "bruhs/pr-test",
        source.path().to_str().unwrap(),
        42,
        bruhs_models::Uuid::new_v4(),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(checkout.join("README.md")).unwrap(),
        "pull request change\n"
    );
    assert_eq!(local.read("README.md"), "local change\n");
    assert_eq!(local.git(&["branch", "--show-current"]).trim(), "main");
    assert!(local
        .git(&["for-each-ref", "refs/bruhs/pull-requests"])
        .is_empty());
    local.git(&["worktree", "remove", checkout.to_str().unwrap()]);
    checkout_pull_head(
        local.path(),
        &checkout,
        "bruhs/pr-test",
        source.path().to_str().unwrap(),
        42,
        bruhs_models::Uuid::new_v4(),
    )
    .await
    .unwrap();
    assert_eq!(
        worktree_branch(local.path(), &checkout)
            .await
            .unwrap()
            .flatten()
            .as_deref(),
        Some("bruhs/pr-test")
    );
    let wrong = bruhs_models::logic::app_link::PromptPullRequest::parse("example/demo#42").unwrap();
    assert!(
        checkout_linked_pull(local.path(), &wrong, bruhs_models::Uuid::new_v4(), &[])
            .await
            .is_err()
    );
}

/// A throwaway repository with one commit on `main`. Git runs with an
/// isolated config so the user's settings and hooks never apply.
pub(super) struct Repo {
    dir: bruhs_os::temp::TempDir,
}

impl Repo {
    pub(super) fn new() -> Self {
        let repo = Self {
            dir: bruhs_os::temp::tempdir().unwrap(),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("README.md", "hello\n");
        repo.git(&["add", "README.md"]);
        repo.git(&["commit", "-q", "-m", "init"]);
        repo
    }

    pub(super) fn path(&self) -> &Path {
        self.dir.path()
    }

    pub(super) fn git(&self, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(self.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.path().join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path().join(rel)).unwrap()
    }

    fn current_branch(&self) -> String {
        self.git(&["branch", "--show-current"]).trim().to_string()
    }
}

#[tokio::test]
async fn change_ranking_uses_the_same_paths_as_nested_file_search() {
    let repo = Repo::new();
    #[cfg(unix)]
    let name = "with\nnewline.txt";
    #[cfg(not(unix))]
    let name = "with space.txt";
    repo.write("nested/older.txt", "first");
    repo.write(&format!("nested/{name}"), "first");
    repo.write("sibling/older.txt", "unrelated");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "nested files"]);
    repo.write(&format!("nested/{name}"), "second");
    repo.write("older.txt", "unrelated");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "change a nested file"]);

    let nested = repo.path().join("nested");
    let tracked = tracked_files(&nested).await.unwrap();
    assert_eq!(tracked, ["older.txt", name]);
    let changes = recently_changed_files(&nested, 2).await.unwrap();
    assert_eq!(changes, [name, "older.txt", name]);
}

/// `checkout(".")` used to run `git checkout .`, discarding every
/// unstaged change. Names git itself refuses never reach `git`.
#[tokio::test]
async fn checkout_refuses_pathspec_like_names() {
    for name in [".", "./", "a/.", ".hidden", "HEAD", "@", "x.lock", "a//b"] {
        assert!(!is_valid_branch(name), "{name:?}");
        assert!(
            matches!(
                checkout(Path::new("/nonexistent"), name).await,
                Err(GitError::InvalidBranch(_))
            ),
            "{name:?}"
        );
    }
}

/// `README.md` is a valid branch name and also a file. Without a branch
/// of that name, `git checkout README.md` would discard the edit.
#[tokio::test]
async fn checkout_never_discards_local_changes() {
    let repo = Repo::new();
    repo.write("README.md", "edited\n");

    assert!(matches!(
        checkout(repo.path(), ".").await,
        Err(GitError::InvalidBranch(_))
    ));
    assert!(matches!(
        checkout(repo.path(), "README.md").await,
        Err(GitError::UnknownBranch(name)) if name == "README.md"
    ));
    assert_eq!(repo.read("README.md"), "edited\n");
    assert_eq!(repo.current_branch(), "main");

    // A real branch named like the file is switched to as a branch.
    repo.git(&["branch", "README.md"]);
    checkout(repo.path(), "README.md").await.unwrap();
    assert_eq!(repo.current_branch(), "README.md");
    assert_eq!(repo.read("README.md"), "edited\n");
}

#[tokio::test]
async fn checkout_switches_to_an_existing_branch() {
    let repo = Repo::new();
    repo.git(&["branch", "feature/x"]);
    checkout(repo.path(), "feature/x").await.unwrap();
    assert_eq!(repo.current_branch(), "feature/x");
    let listed = branches(repo.path()).await.unwrap();
    assert_eq!(listed.current.as_deref(), Some("feature/x"));
    assert_eq!(listed.branches[0], "feature/x");
}

#[test]
fn review_inputs_reject_conflicts_missing_headers_and_outside_paths() {
    let header = "# branch.oid (initial)\0";
    for record in [
        "u UU N... 100644 100644 100644 100644 a b c sub/conflict\0",
        "? sub/../outside\0",
        "? elsewhere/file\0",
        "? sub/\0",
        "? sub/truncated",
        "1 incomplete\0",
        "# branch.oid other\0",
    ] {
        assert!(
            review_inputs("sub/", &format!("{header}{record}")).is_err(),
            "{record:?}"
        );
    }
    for status in ["? file\0", "# branch.oid \0", ""] {
        assert!(review_inputs("", status).is_err());
    }
    let (_, names) = review_inputs("sub/", &format!("{header}? sub/two words\0")).unwrap();
    assert_eq!(names, ["two words"]);
}

#[tokio::test]
async fn review_fingerprint_covers_unstaged_staged_untracked_and_committed_changes() {
    let repo = Repo::new();
    let original = review_fingerprint(repo.path()).await.unwrap();
    repo.write("README.md", "first");
    let edited = review_fingerprint(repo.path()).await.unwrap();
    assert_ne!(edited, original);
    repo.write("README.md", "other");
    assert_ne!(review_fingerprint(repo.path()).await.unwrap(), edited);
    repo.git(&["add", "README.md"]);
    let staged = review_fingerprint(repo.path()).await.unwrap();
    repo.write("nested/a b", "one");
    let nested = repo.path().join("nested");
    let before = review_fingerprint(&nested).await.unwrap();
    repo.write("nested/a b", "two");
    assert_ne!(before, review_fingerprint(&nested).await.unwrap());
    assert_eq!(
        repo.git(&["diff", "--cached", "--name-only"]).trim(),
        "README.md"
    );
    std::fs::remove_file(nested.join("a b")).unwrap();
    assert_eq!(staged, review_fingerprint(repo.path()).await.unwrap());
    repo.git(&["commit", "-qm", "tracked edit"]);
    let committed = review_fingerprint(repo.path()).await.unwrap();
    assert_ne!(committed, original);
    assert_ne!(committed, staged);
}

#[tokio::test]
async fn status_handles_awkward_paths_via_z() {
    let repo = Repo::new();
    repo.write("README.md", "edited\n");
    repo.write("a -> b.txt", "x");
    repo.write("quote\"d.txt", "x");
    let status = status(repo.path()).await.unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    let mut dirty: Vec<(String, FileStatus)> = status
        .dirty
        .into_iter()
        .map(|f| (f.path, f.status))
        .collect();
    dirty.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        dirty,
        vec![
            ("README.md".to_string(), FileStatus::Modified),
            ("a -> b.txt".to_string(), FileStatus::Untracked),
            ("quote\"d.txt".to_string(), FileStatus::Untracked),
        ]
    );
}

#[tokio::test]
async fn worktree_settings_follow_the_latest_upstream_even_when_its_name_differs() {
    use bruhs_models::logic::run_place::WorktreePreferences;
    let repo = Repo::new();
    let remote = Repo::new();
    remote.git(&["switch", "-qc", "trunk"]);
    repo.git(&["remote", "add", "origin", remote.path().to_str().unwrap()]);
    repo.git(&["fetch", "origin"]);
    repo.git(&["branch", "--set-upstream-to=origin/trunk", "main"]);
    remote.write("upstream.txt", "remote only");
    remote.git(&["add", "upstream.txt"]);
    remote.git(&["commit", "-qm", "upstream"]);
    let output = bruhs_os::temp::tempdir().unwrap();
    let dest = output.path().join("thread");
    add_worktree_with_preferences(
        repo.path(),
        "main",
        &dest,
        "bruhs/thread",
        WorktreePreferences {
            start_from_remote: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(dest.join("upstream.txt")).unwrap(),
        "remote only"
    );
    assert!(!repo.path().join("upstream.txt").exists());
    let local = Repo::new();
    let local_dest = output.path().join("offline");
    add_worktree_with_preferences(
        local.path(),
        "main",
        &local_dest,
        "bruhs/local",
        WorktreePreferences {
            start_from_remote: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(local_dest.join("README.md").is_file());
}

#[tokio::test]
async fn worktree_settings_retry_submodule_initialization_in_the_same_checkout() {
    use bruhs_models::logic::run_place::{WorktreePreferences, WorktreeSubmodules};
    let sub = Repo::new();
    let repo = Repo::new();
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--",
        sub.path().to_str().unwrap(),
        "module",
    ]);
    repo.git(&["commit", "-qm", "submodule"]);
    let output = bruhs_os::temp::tempdir().unwrap();
    // An untrusted repository never initializes submodules automatically under FromProject.
    let untrusted_dest = output.path().join("untrusted");
    let prefs = WorktreePreferences {
        submodules: WorktreeSubmodules::FromProject,
        ..Default::default()
    };
    add_worktree_with_preferences(
        repo.path(),
        "main",
        &untrusted_dest,
        "bruhs/untrusted",
        prefs,
    )
    .await
    .unwrap();
    assert!(!untrusted_dest.join("module/README.md").exists());

    // The caller sees an uncommitted repository preference on the original checkout
    // once the repository is trusted (or uses an explicit submodule policy).
    repo.write("bruhs.json", r#"{"worktreeSubmodules":"none"}"#);
    assert_eq!(
        project_submodules(repo.path()),
        Some(WorktreeSubmodules::None)
    );
    let dest = output.path().join("thread");
    add_worktree_with_preferences(
        repo.path(),
        "main",
        &dest,
        "bruhs/module",
        WorktreePreferences {
            submodules: WorktreeSubmodules::None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(!dest.join("module/README.md").exists());
    repo.write("bruhs.json", r#"{"worktreeSubmodules":"recursive"}"#);
    assert_eq!(
        project_submodules(repo.path()),
        Some(WorktreeSubmodules::Recursive)
    );
    // A registered checkout can resume using an existing local clone without
    // changing Git’s security policy for submodule transports.
    repo.git(&[
        "clone",
        "--",
        sub.path().to_str().unwrap(),
        dest.join("module").to_str().unwrap(),
    ]);
    add_worktree_with_preferences(
        repo.path(),
        "main",
        &dest,
        "bruhs/module",
        WorktreePreferences {
            submodules: WorktreeSubmodules::Recursive,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(dest.join("module/README.md").is_file());
}

#[tokio::test]
async fn working_tree_whitespace_preference_preserves_files_with_real_changes() {
    let repo = Repo::new();
    repo.write("README.md", "  hello  \n");
    repo.write("new.txt", "new content\n");
    let shown = diff(repo.path()).await.unwrap();
    assert!(shown.diff.contains("README.md"));
    let hidden = diff_with_whitespace(repo.path(), true).await.unwrap();
    assert!(!hidden.diff.contains("README.md"));
    assert!(hidden.diff.contains("+new content"));
}

#[tokio::test]
async fn writer_diff_reads_only_the_literal_selected_paths_and_keeps_the_index() {
    let repo = Repo::new();
    repo.write("README.md", "included tracked change");
    repo.write("notes[1].md", "included untracked change");
    repo.write("notes1.md", "excluded glob match");
    repo.write("other.md", "excluded file");
    let before = repo.git(&["write-tree"]);
    let patch = diff_paths(
        repo.path(),
        false,
        &["README.md".into(), "notes[1].md".into()],
    )
    .await
    .unwrap();
    assert!(patch.diff.contains("included tracked change"));
    assert!(patch.diff.contains("included untracked change"));
    assert!(!patch.diff.contains("excluded"));
    assert_eq!(repo.git(&["write-tree"]), before);
}

#[tokio::test]
async fn diff_includes_tracked_and_untracked_changes_without_touching_the_index() {
    let repo = Repo::new();
    repo.write("README.md", "edited\n");
    repo.write("new file.txt", "one\ntwo\n");
    repo.write("dir/*glob", "g\n");
    let index_before = std::fs::read(repo.path().join(".git/index")).unwrap();

    let got = diff(repo.path()).await.unwrap();
    assert!(!got.truncated);
    assert!(got.diff.contains("+edited"), "{}", got.diff);
    assert!(got.diff.contains("+++ b/new file.txt"), "{}", got.diff);
    assert!(got.diff.contains("+two"), "{}", got.diff);
    assert!(got.diff.contains("+++ b/dir/*glob"), "{}", got.diff);
    assert_eq!(got.diff.matches("new file mode").count(), 2);

    assert_eq!(
        std::fs::read(repo.path().join(".git/index")).unwrap(),
        index_before
    );
    let untracked = repo.git(&["ls-files", "--others", "--exclude-standard"]);
    assert_eq!(untracked.lines().count(), 2);
}

/// Untracked files can vanish between `ls-files` and `add`; one stale
/// path used to fail the whole diff (git exits 128 on a pathspec that
/// matches nothing).
#[tokio::test]
async fn untracked_files_that_vanish_are_skipped_not_fatal() {
    let repo = Repo::new();
    repo.write("kept.txt", "kept\n");
    let files = vec![b"kept.txt".to_vec(), b"gone.txt".to_vec()];
    let (out, complete) = untracked_diff(repo.path(), &files, DIFF_LIMIT_BYTES, &[])
        .await
        .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(out.contains("+++ b/kept.txt"), "{out}");
    assert!(!out.contains("gone.txt"), "{out}");
    assert!(!complete);

    // Nothing left at all: an empty, incomplete untracked part.
    let (out, complete) = untracked_diff(repo.path(), &[b"gone.txt".to_vec()], 1024, &[])
        .await
        .unwrap();
    assert!(out.is_empty());
    assert!(!complete);

    // And through `diff()`: the tracked part still comes back.
    repo.write("README.md", "edited\n");
    let got = diff(repo.path()).await.unwrap();
    assert!(got.diff.contains("+edited"));
    assert!(got.diff.contains("+++ b/kept.txt"));
}

/// Non-UTF-8 names (possible on Linux; APFS refuses them) must reach
/// `git add` byte for byte.
#[cfg(unix)]
#[tokio::test]
async fn non_utf8_untracked_names_are_passed_exactly() {
    use std::os::unix::ffi::OsStrExt;
    let repo = Repo::new();
    let name: &[u8] = b"caf\xe9.txt";
    let path = repo.path().join(std::ffi::OsStr::from_bytes(name));
    if std::fs::write(&path, "x\n").is_err() {
        return; // filesystem only allows UTF-8 names
    }
    let (files, more) = untracked_files(repo.path(), &[]).await.unwrap();
    assert!(!more);
    assert_eq!(files, vec![name.to_vec()]);
    let got = diff(repo.path()).await.unwrap();
    assert!(!got.truncated, "{got:?}");
    assert_eq!(got.diff.matches("new file mode").count(), 1);
}

#[tokio::test]
async fn diff_works_on_an_unborn_branch() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
    let got = diff(dir.path()).await.unwrap();
    assert!(got.diff.contains("+++ b/a.txt"), "{}", got.diff);
}

#[tokio::test]
async fn untracked_files_beyond_the_limit_mark_the_diff_truncated() {
    let repo = Repo::new();
    for i in 0..=UNTRACKED_LIMIT {
        repo.write(&format!("f{i:03}.txt"), "x\n");
    }
    let got = diff(repo.path()).await.unwrap();
    assert!(got.truncated);
    assert_eq!(got.diff.matches("new file mode").count(), UNTRACKED_LIMIT);
}

/// The diff used to be read whole and then cut; now git is stopped once
/// the limit is reached.
#[tokio::test]
async fn oversized_diffs_are_cut_at_the_limit() {
    let repo = Repo::new();
    let line = "x".repeat(1023) + "\n";
    repo.write("big.txt", &line.repeat(3 * 1024));
    repo.git(&["add", "big.txt"]);
    repo.git(&["commit", "-q", "-m", "big"]);
    repo.write("big.txt", &"y".repeat(1023).repeat(3 * 1024));
    let got = diff(repo.path()).await.unwrap();
    assert!(got.truncated);
    assert!(got.diff.len() <= DIFF_LIMIT_BYTES);
    assert!(got.diff.len() > DIFF_LIMIT_BYTES - 4);
}

#[tokio::test]
async fn capped_reads_stop_the_child() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    // `git help -a` prints far more than 16 bytes.
    let out = GitCommand::new(dir.path(), &["help", "-a"])
        .cap_stdout(16)
        .run()
        .await
        .unwrap();
    assert!(out.capped());
    assert_eq!(out.stdout.len(), 17);
}

#[tokio::test]
async fn errors_carry_git_stderr() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    match status(dir.path()).await {
        Err(GitError::Failed(msg)) => assert!(msg.contains("not a git repository"), "{msg}"),
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn branch_list_puts_current_first() {
    let out = " feature/a \nmain\n\nfix/b\n";
    assert_eq!(
        parse_branch_list(out, Some("main")),
        vec!["main", "feature/a", "fix/b"]
    );
    assert_eq!(
        parse_branch_list(out, None),
        vec!["feature/a", "main", "fix/b"]
    );
}

#[test]
fn status_json_shape_matches_the_web_contract() {
    let s = GitStatus {
        branch: Some("main".into()),
        ahead: 1,
        behind: 0,
        dirty: vec![DirtyFile {
            path: "a.rs".into(),
            status: FileStatus::Modified,
            staged: false,
        }],
    };
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(
        v,
        serde_json::json!({
            "branch": "main", "ahead": 1, "behind": 0,
            "dirty": [{ "path": "a.rs", "status": "M", "staged": false }]
        })
    );
}

fn head_of(dir: &Path) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A new worktree gets its own branch. The project's checkout, including
/// a dirty file, stays as it was. Calling again is a no-op.
#[tokio::test]
async fn add_worktree_keeps_the_checkout_and_is_idempotent() {
    let repo = Repo::new();
    repo.write("README.md", "dirty\n");
    let dest_root = bruhs_os::temp::tempdir().unwrap();
    let dest = dest_root.path().join("wt");

    add_worktree(repo.path(), "main", &dest, "bruhs/abc123")
        .await
        .unwrap();
    assert_eq!(head_of(&dest), "bruhs/abc123");
    assert_eq!(
        std::fs::read_to_string(dest.join("README.md")).unwrap(),
        "hello\n"
    );
    assert_eq!(repo.read("README.md"), "dirty\n");
    assert_eq!(repo.current_branch(), "main");

    add_worktree(repo.path(), "main", &dest, "bruhs/abc123")
        .await
        .unwrap();
    assert_eq!(repo.current_branch(), "main");

    let missing = dest_root.path().join("missing");
    assert!(matches!(
        add_worktree(repo.path(), "no-such", &missing, "bruhs/other").await,
        Err(GitError::UnknownBranch(name)) if name == "no-such"
    ));
    assert!(!missing.exists());
    assert!(matches!(
        add_worktree(repo.path(), "main", &missing, "bad..name").await,
        Err(GitError::InvalidBranch(_))
    ));

    let unrelated = Repo::new();
    for occupied in [repo.path(), unrelated.path()] {
        assert!(add_worktree(repo.path(), "main", occupied, "main")
            .await
            .is_err());
    }
    let occupied = dest_root.path().join("occupied");
    std::fs::create_dir_all(&occupied).unwrap();
    assert!(matches!(
        add_worktree(repo.path(), "main", &occupied, "bruhs/abc123").await,
        Err(GitError::Failed(message)) if message.contains("already exists")
    ));
}

/// `git status --porcelain` in `dir` with an isolated config.
fn porcelain(dir: &Path) -> String {
    let out = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A project with warm Cargo and npm output beside its checkout.
fn project_with_build_output() -> Repo {
    let repo = Repo::new();
    repo.write(".gitignore", "node_modules/\ntarget/\n.bruhs/\n");
    repo.write("package.json", "{}\n");
    repo.write("package-lock.json", "{}\n");
    repo.write("Cargo.toml", "[package]\nname = \"x\"\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "manifests"]);
    repo.write("node_modules/pkg/index.js", "module.exports = 1;\n");
    repo.write("target/.rustc_info.json", "{}\n");
    repo.write("target/debug/.cargo-lock", "");
    repo.write("target/debug/deps/libx.rlib", "rlib\n");
    repo.write("target/debug/incremental/x/query", "keyed by path\n");
    repo.write("target/release/x", "release\n");
    repo.write("cache/hits", "not ignored\n");
    repo
}

/// Git checks the worktree out; where the volume clones, the warm build
/// output arrives too, minus Cargo's path-keyed incremental state and
/// other profiles. A configured folder Git would show as untracked is
/// never cloned.
#[tokio::test]
async fn add_worktree_clones_build_output_and_still_matches_the_commit() {
    let repo = project_with_build_output();
    repo.write(
        ".bruhs/config.json",
        r#"{"worktree":{"build_dirs":["cache"]}}"#,
    );
    let dest_root = bruhs_os::temp::tempdir_in(repo.path().parent().unwrap()).unwrap();
    let dest = dest_root.path().join("wt");

    add_worktree(repo.path(), "main", &dest, "bruhs/cow")
        .await
        .unwrap();

    assert_eq!(head_of(&dest), "bruhs/cow");
    assert_eq!(porcelain(&dest), "");
    assert!(!dest.join("cache").exists());
    if clone_fs::clones_supported(dest_root.path()) {
        assert_eq!(
            std::fs::read_to_string(dest.join("node_modules/pkg/index.js")).unwrap(),
            "module.exports = 1;\n"
        );
        assert!(dest.join("target/.rustc_info.json").is_file());
        assert!(dest.join("target/debug/deps/libx.rlib").is_file());
        assert!(!dest.join("target/debug/incremental").exists());
        assert!(!dest.join("target/debug/.cargo-lock").exists());
        assert!(!dest.join("target/release").exists());
    }
}

/// A branch whose lockfile moved on gets `target` but no `node_modules`.
#[tokio::test]
async fn add_worktree_skips_node_modules_for_other_dependencies() {
    let repo = project_with_build_output();
    repo.git(&["switch", "-q", "-c", "upgrade"]);
    repo.write("package-lock.json", "{\"upgraded\":true}\n");
    repo.git(&["commit", "-q", "-am", "upgrade"]);
    repo.git(&["switch", "-q", "main"]);
    let dest_root = bruhs_os::temp::tempdir_in(repo.path().parent().unwrap()).unwrap();
    if !clone_fs::clones_supported(dest_root.path()) {
        eprintln!("skipped: this filesystem cannot clone");
        return;
    }
    let dest = dest_root.path().join("wt");
    add_worktree(repo.path(), "main", &dest, "upgrade")
        .await
        .unwrap();
    assert!(dest.join("target/debug/deps/libx.rlib").is_file());
    assert!(!dest.join("node_modules").exists());
}

/// The owner can turn cloning off, and a running Cargo build keeps its
/// half-written `target` to itself.
#[tokio::test]
async fn add_worktree_respects_the_project_switch_and_a_running_build() {
    let repo = project_with_build_output();
    let dest_root = bruhs_os::temp::tempdir_in(repo.path().parent().unwrap()).unwrap();
    if !clone_fs::clones_supported(dest_root.path()) {
        eprintln!("skipped: this filesystem cannot clone");
        return;
    }

    let lock = std::fs::File::open(repo.path().join("target/debug/.cargo-lock")).unwrap();
    lock.lock().unwrap();
    let building = dest_root.path().join("building");
    add_worktree(repo.path(), "main", &building, "bruhs/building")
        .await
        .unwrap();
    assert!(!building.join("target").exists());
    assert!(building.join("node_modules/pkg/index.js").is_file());
    lock.unlock().unwrap();

    repo.write(
        ".bruhs/config.json",
        r#"{"worktree":{"copy_on_write":false}}"#,
    );
    let off = dest_root.path().join("off");
    add_worktree(repo.path(), "main", &off, "bruhs/off")
        .await
        .unwrap();
    assert!(!off.join("node_modules").exists());
    assert!(!off.join("target").exists());
    assert_eq!(porcelain(&off), "");

    repo.write(".bruhs/config.json", "{ not json");
    let invalid = dest_root.path().join("invalid");
    add_worktree(repo.path(), "main", &invalid, "bruhs/invalid")
        .await
        .unwrap();
    assert!(!invalid.join("node_modules").exists());
}

#[test]
fn worktree_dest_is_one_directory_per_project_and_branch() {
    let dest = worktree_dest(Path::new("/repo/bruhs ai"), "bruhs/abc").unwrap();
    let dest = dest.to_string_lossy().replace('\\', "/");
    assert!(dest.ends_with("/worktrees/bruhs-ai/bruhs-abc"), "{dest}");
}

#[tokio::test]
async fn snapshot_leaves_the_index_and_restore_puts_files_back() {
    let repo = Repo::new();
    repo.write("README.md", "edited\n");
    repo.write("note.txt", "before\n");
    repo.write(".gitignore", "secret\n");
    repo.write("secret", "keep\n");
    let head_tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    let tree = snapshot_worktree(repo.path()).await.unwrap();
    assert!(is_tree_oid(&tree));
    assert_eq!(repo.git(&["write-tree"]), head_tree);

    repo.write("README.md", "later\n");
    repo.write("later.txt", "after\n");
    std::fs::remove_file(repo.path().join("note.txt")).unwrap();
    restore_worktree(repo.path(), &tree).await.unwrap();
    assert_eq!(repo.read("README.md"), "edited\n");
    assert_eq!(repo.read("note.txt"), "before\n");
    assert_eq!(repo.read(".gitignore"), "secret\n");
    assert_eq!(repo.read("secret"), "keep\n");
    assert!(!repo.path().join("later.txt").exists());
    assert_eq!(repo.git(&["write-tree"]).trim(), tree);

    assert!(restore_worktree(repo.path(), "nope").await.is_err());
    assert!(restore_worktree(repo.path(), &"a".repeat(40))
        .await
        .is_err());
    assert_eq!(repo.read("README.md"), "edited\n");
}

#[tokio::test]
async fn snapshot_keeps_ignored_tracked_files_and_leaves_the_index_alone() {
    let repo = Repo::new();
    repo.write(".gitignore", "generated/\n");
    repo.write("generated/tracked", "committed\n");
    repo.write("generated/removed", "committed\n");
    repo.git(&["add", "-f", ".gitignore", "generated"]);
    repo.git(&["commit", "-q", "-m", "track generated files"]);
    repo.git(&["rm", "--cached", "-q", "generated/removed"]);
    repo.write("generated/staged", "staged\n");
    repo.git(&["add", "-f", "generated/staged"]);
    repo.write("generated/staged", "working copy\n");
    repo.write("generated/intent", "intent\n");
    repo.git(&["add", "-f", "-N", "generated/intent"]);
    repo.write("generated/untracked", "local\n");
    repo.write("generated/tracked", "before\n");

    let original = repo.git(&["ls-files", "--stage", "--debug"]);
    let tree = snapshot_worktree(repo.path()).await.unwrap();
    assert_eq!(repo.git(&["ls-files", "--stage", "--debug"]), original);
    assert_eq!(
        repo.git(&["ls-tree", "-r", "--name-only", &tree, "generated"]),
        "generated/intent\ngenerated/staged\ngenerated/tracked\n"
    );

    repo.write("generated/tracked", "after\n");
    repo.write("generated/untracked", "still local\n");
    std::fs::remove_file(repo.path().join("generated/intent")).unwrap();
    restore_worktree(repo.path(), &tree).await.unwrap();
    assert_eq!(repo.read("generated/tracked"), "before\n");
    assert_eq!(repo.read("generated/staged"), "working copy\n");
    assert_eq!(repo.read("generated/intent"), "intent\n");
    assert_eq!(repo.read("generated/untracked"), "still local\n");
    assert_eq!(repo.git(&["write-tree"]).trim(), tree);
}

#[tokio::test]
async fn an_empty_worktree_snapshots_the_empty_tree() {
    let repo = Repo::new();
    std::fs::remove_file(repo.path().join("README.md")).unwrap();
    let tree = snapshot_worktree(repo.path()).await.unwrap();
    assert_eq!(tree, EMPTY_TREE);
    repo.write("later.txt", "after\n");
    restore_worktree(repo.path(), &tree).await.unwrap();
    assert!(!repo.path().join("README.md").exists());
    assert!(!repo.path().join("later.txt").exists());
}

#[test]
fn a_checkout_outside_the_worktrees_root_is_refused() {
    let repo = Repo::new();
    assert!(matches!(
        ensure_bruhs_worktree(repo.path()),
        Err(GitError::Failed(message)) if message.contains("not a bruhs worktree")
    ));
    assert!(ensure_bruhs_worktree(&repo.path().join("missing")).is_err());
}

/// Opening or inspecting an untrusted repository must never execute
/// `core.fsmonitor`, `diff.*.textconv`, `diff.external`, `filter.*`,
/// or `core.hooksPath` / `.git/hooks/post-checkout`.
#[cfg(unix)]
#[tokio::test]
async fn untrusted_repo_git_queries_and_checkouts_execute_no_repo_commands() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new();
    let marker_dir = bruhs_os::temp::tempdir().unwrap();
    let marker = marker_dir.path().join("ran");
    let helper = marker_dir.path().join("probe.sh");
    std::fs::write(
        &helper,
        format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cmd = helper.to_string_lossy().into_owned();

    // Configure every local execution vector in `.git/config` + `.gitattributes`.
    repo.git(&["config", "--local", "core.fsmonitor", &cmd]);
    repo.git(&["config", "--local", "diff.external", &cmd]);
    repo.git(&["config", "--local", "diff.custom.textconv", &cmd]);
    repo.git(&["config", "--local", "diff.custom.command", &cmd]);
    repo.git(&["config", "--local", "filter.Custom.clean", &cmd]);
    repo.git(&["config", "--local", "filter.Custom.smudge", &cmd]);
    repo.git(&["config", "--local", "filter.Custom.process", &cmd]);
    repo.git(&[
        "config",
        "--local",
        "core.hooksPath",
        marker_dir.path().to_str().unwrap(),
    ]);
    let hook = marker_dir.path().join("post-checkout");
    std::fs::copy(&helper, &hook).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    repo.write(".gitattributes", "*.md diff=custom filter=Custom\n");
    repo.write("README.md", "modified content\n");
    repo.write("untracked.md", "new file\n");
    repo.git(&["branch", "other"]);

    // Read-only queries that run on project open / diff view.
    let st = status(repo.path()).await.unwrap();
    assert!(!st.dirty.is_empty());
    let br = branches(repo.path()).await.unwrap();
    assert_eq!(br.current.as_deref(), Some("main"));
    let df = diff(repo.path()).await.unwrap();
    assert!(df.diff.contains("modified content"));
    let _ = tracked_files(repo.path()).await.unwrap();
    let _ = recently_changed_files(repo.path(), 5).await.unwrap();
    let _ = project_identity(repo.path()).await;

    // Untrusted branch switch and worktree add must also not run hooks/filters.
    checkout(repo.path(), "other").await.unwrap();
    let wt_root = bruhs_os::temp::tempdir().unwrap();
    add_worktree(
        repo.path(),
        "main",
        &wt_root.path().join("wt"),
        "bruhs/safe",
    )
    .await
    .unwrap();

    assert!(
        !marker.exists(),
        "untrusted repository config or hook executed during Git operation"
    );
}

#[test]
fn neutralizers_override_subsection_credential_helpers() {
    let raw = b"credential.https://example.com.helper\n!evil\0credential.helper\n!evil2\0";
    let overrides = neutralizers_from_null_config(raw, true);
    assert!(overrides.contains(&"credential.https://example.com.helper=".to_owned()));
    assert!(overrides.contains(&"credential.helper=".to_owned()));
}
