use super::*;
use crate::logic::git::is_valid_branch;

#[test]
fn a_worktree_branch_is_a_bruhs_prefixed_name_git_accepts() {
    let branch = worktree_branch("A1B2C3D4-E5F6-7890-ABCD-EF1234567890");
    assert_eq!(branch, "bruhs/a1b2c3d4e5f6");
    assert!(is_valid_branch(&branch));
    assert_eq!(worktree_branch("xyz"), "bruhs/thread");
    assert!(is_valid_branch(&worktree_branch("")));
}

#[test]
fn claude_effort_accepts_only_the_cli_list() {
    assert_eq!(claude_effort("high"), Some("high"));
    assert_eq!(claude_effort("max"), Some("max"));
    assert_eq!(claude_effort("minimal"), None);
    assert_eq!(claude_effort(""), None);
}

#[test]
fn workspace_choice_round_trips_its_pref_and_hides_unknown_values() {
    assert_eq!(
        WorkspaceChoice::parse(WorkspaceChoice::NewWorktree.as_str()),
        WorkspaceChoice::NewWorktree
    );
    assert_eq!(WorkspaceChoice::parse("nope"), WorkspaceChoice::Checkout);
    assert_eq!(
        WorkspaceChoice::PreviousWorktree.label(),
        "Previous worktree"
    );
}

#[test]
fn worktree_paths_stay_single_components() {
    assert_eq!(worktree_project_dir("/repo/bruhs ai"), "bruhs-ai");
    assert_eq!(worktree_dir_name("bruhs/abc"), "bruhs-abc");
}

fn remembered(path: &str) -> RememberedWorktree {
    RememberedWorktree {
        path: path.into(),
        branch: "bruhs/prev".into(),
        label: "Prev".into(),
    }
}

#[test]
fn the_first_send_stays_checks_out_or_creates_from_the_current_branch() {
    let stay = first_send(
        false,
        WorkspaceChoice::Checkout,
        Some("/repo"),
        "",
        Some("feature/x"),
        None,
        "abc",
    )
    .unwrap();
    assert_eq!(stay, FirstSend::Stay);
    let created = first_send(
        false,
        WorkspaceChoice::NewWorktree,
        Some("/repo"),
        "",
        Some("feature/x"),
        None,
        "A1B2C3D4-E5F6",
    )
    .unwrap();
    assert_eq!(
        created,
        FirstSend::Create {
            base: "feature/x".into(),
            branch: "bruhs/a1b2c3d4e5f6".into(),
        }
    );
    let picked = first_send(
        false,
        WorkspaceChoice::NewWorktree,
        Some("/repo"),
        "main",
        Some("feature/x"),
        None,
        "abc",
    )
    .unwrap();
    assert!(matches!(picked, FirstSend::Create { base, .. } if base == "main"));
}

#[test]
fn a_locked_thread_and_a_general_thread_do_not_move() {
    assert_eq!(
        first_send(
            true,
            WorkspaceChoice::NewWorktree,
            Some("/repo"),
            "main",
            Some("main"),
            None,
            "abc",
        )
        .unwrap(),
        FirstSend::Stay
    );
    assert_eq!(
        first_send(
            false,
            WorkspaceChoice::NewWorktree,
            None,
            "main",
            Some("main"),
            None,
            "abc",
        )
        .unwrap(),
        FirstSend::Stay
    );
}

#[test]
fn previous_worktree_needs_a_remembered_path_and_a_missing_base_waits() {
    let previous = remembered("/wt");
    assert_eq!(
        first_send(
            false,
            WorkspaceChoice::PreviousWorktree,
            Some("/repo"),
            "",
            Some("main"),
            Some(&previous),
            "abc",
        )
        .unwrap(),
        FirstSend::UsePath {
            path: "/wt".into(),
            branch: "bruhs/prev".into(),
        }
    );
    assert_eq!(
        first_send(
            false,
            WorkspaceChoice::PreviousWorktree,
            Some("/repo"),
            "",
            Some("main"),
            None,
            "abc",
        )
        .unwrap_err(),
        "No previous worktree."
    );
    assert_eq!(
        first_send(
            false,
            WorkspaceChoice::NewWorktree,
            Some("/repo"),
            "",
            None,
            None,
            "abc",
        )
        .unwrap_err(),
        "Wait for the branch list, then choose a base branch."
    );
    assert_eq!(
        first_send(
            false,
            WorkspaceChoice::NewWorktree,
            Some("/repo"),
            "bad..name",
            Some("main"),
            None,
            "abc",
        )
        .unwrap_err(),
        "Choose a branch this repository has."
    );
}
