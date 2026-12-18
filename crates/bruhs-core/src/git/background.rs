//! Background remote status and clean-checkout fast-forward operations.
use super::*;

/// Fetch the current branch's configured remote, or the repository's default remote.
pub async fn fetch_project_remote(repo: &Path) -> Result<(), GitError> {
    let out = GitCommand::new(repo, &["fetch", "--quiet", "--no-recurse-submodules"])
        .allow_network()
        .respect_trusted_hooks()
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .run()
        .await?;
    if out.success() {
        Ok(())
    } else {
        Err(out.failure())
    }
}

/// Bring the checked-out default branch up to its tracked remote HEAD.
/// Other branches, detached HEADs, local changes and locally divergent commits stay in place.
pub async fn fast_forward_clean_default(repo: &Path) -> Result<bool, GitError> {
    let head = git(repo, &["symbolic-ref", "--quiet", "HEAD"]).await?;
    if !head.success() {
        return Ok(false);
    }
    let local_ref = head.stdout_lossy();
    let relation = git(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream:remotename)%09%(upstream:remoteref)%09%(upstream)",
            local_ref.trim(),
        ],
    )
    .await?;
    if !relation.success() {
        return Err(relation.failure());
    }
    let relation = relation.stdout_lossy();
    let mut parts = relation.trim_end().split('\t');
    let (Some(remote), Some(remote_ref), Some(upstream)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return Ok(false);
    };
    if remote.is_empty()
        || remote == "."
        || remote_ref != local_ref.trim()
        || !upstream.starts_with("refs/remotes/")
    {
        return Ok(false);
    }
    let remote_head = format!("refs/remotes/{remote}/HEAD");
    let default = git(repo, &["symbolic-ref", "--quiet", &remote_head]).await?;
    if !default.success() || default.stdout_lossy().trim() != upstream {
        return Ok(false);
    }
    let state = git(
        repo,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )
    .await?;
    if !state.success() {
        return Err(state.failure());
    }
    if !state.stdout.is_empty() {
        return Ok(false);
    }
    let relation = git(
        repo,
        &[
            "rev-list",
            "--left-right",
            "--count",
            &format!("HEAD...{upstream}"),
        ],
    )
    .await?;
    if !relation.success() {
        return Err(relation.failure());
    }
    let relation = relation.stdout_lossy();
    if !matches!(relation.trim().split_once('\t'),Some(("0",behind)) if behind!="0") {
        return Ok(false);
    }
    let out = GitCommand::new(
        repo,
        &[
            "-c",
            "merge.autoStash=false",
            "merge",
            "--ff-only",
            "--no-overwrite-ignore",
            upstream,
        ],
    )
    .respect_trusted_hooks()
    .run()
    .await?;
    if !out.success() {
        return Err(out.failure());
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
