use super::*;

#[test]
fn parent_dir_walks_toward_the_project_root() {
    assert_eq!(parent_dir(""), None);
    assert_eq!(parent_dir("/"), None);
    assert_eq!(parent_dir("src"), Some(""));
    assert_eq!(parent_dir("src/a"), Some("src"));
    assert_eq!(parent_dir("src/a/"), Some("src"));
}

#[test]
fn a_pull_request_opens_once_per_thread_branch_and_number() {
    let key = branch_pull_key("thread", "feature", 12);
    assert!(should_open_branch_pull(true, Some(12), None, &key));
    assert!(!should_open_branch_pull(true, Some(12), Some(&key), &key));
    assert!(!should_open_branch_pull(false, Some(12), None, &key));
    assert!(!should_open_branch_pull(true, None, None, &key));
    let next = branch_pull_key("thread", "feature", 13);
    assert!(should_open_branch_pull(true, Some(13), Some(&key), &next));
}

#[test]
fn only_http_urls_open_outside_the_app() {
    assert_eq!(
        github_pull_url(" https://github.com/acme/app/pull/3 "),
        Some("https://github.com/acme/app/pull/3")
    );
    assert_eq!(github_pull_url("file:///tmp/pr"), None);
    assert_eq!(pull_state_label("draft"), "Draft");
    assert_eq!(pull_state_label("queued"), "Pull request");
}

#[test]
fn copy_uses_the_open_pull_request_only() {
    assert_eq!(
        pull_copy_text(false, Some(4), Some("https://x"), false),
        Err(NO_PULL_OPEN)
    );
    assert_eq!(
        pull_copy_text(true, None, Some("https://x"), true),
        Err(NO_PULL_OPEN)
    );
    assert_eq!(
        pull_copy_text(true, Some(4), Some("file:///tmp/pr"), true),
        Err(PULL_LINK_NOT_WEB)
    );
    assert_eq!(
        pull_copy_text(
            true,
            Some(4),
            Some(" https://github.com/acme/app/pull/4 "),
            true
        )
        .as_deref(),
        Ok("https://github.com/acme/app/pull/4")
    );
    assert_eq!(
        pull_copy_text(true, Some(4), None, false).as_deref(),
        Ok("#4")
    );
}
