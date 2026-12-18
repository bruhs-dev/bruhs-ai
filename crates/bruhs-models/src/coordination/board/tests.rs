use super::*;
use crate::{agent::PermissionMode, coordination::TaskMessage};

mod reviews;

fn task(relationship: Relationship, state: TaskState, at: i64) -> CoordinatedTask {
    CoordinatedTask {
        id: ThreadId::new_v4(),
        work_item_origin: None,
        parent_id: None,
        source_context: vec![],
        source_revision: None,
        review_workspace: None,
        relationship,
        title: "Fix toast".into(),
        project_path: "/p".into(),
        working_path: "/p".into(),
        model: "claude-sonnet-4-5".into(),
        effort: None,
        execution_timeout_seconds: None,
        permission_mode: PermissionMode::Default,
        spec_id: None,
        spec_revision: None,
        state,
        messages: vec![TaskMessage {
            role: "user".into(),
            text: "go".into(),
            at: EpochMs::saturating_from_i64(at),
        }],
        live_output: String::new(),
        error: None,
        session_id: None,
        approvals: vec![],
        created_at: EpochMs::saturating_from_i64(at),
        updated_at: EpochMs::saturating_from_i64(at),
        resume_at: None,
        auto_resume_on_limit: false,
        limit_reported: false,
        archived_at: None,
        removed_worktree: None,
    }
}

fn child(
    parent: &CoordinatedTask,
    relationship: Relationship,
    state: TaskState,
    at: i64,
) -> CoordinatedTask {
    let mut child = task(relationship, state, at);
    child.parent_id = Some(parent.id.clone());
    child.source_context = parent.messages.clone();
    child.source_revision = Some(1);
    child.review_workspace = Some("fixture".into());
    child
}

fn pull(state: PullState, checks: ChecksState, review: Option<&str>, mergeable: &str) -> TaskPull {
    TaskPull {
        number: 7,
        title: "Fix toast".into(),
        url: "https://example.test/pull/7".into(),
        state,
        checks,
        review_decision: review.map(str::to_owned),
        mergeable: mergeable.into(),
        comments: 0,
        updated_at: None,
    }
}

fn board(tasks: Vec<CoordinatedTask>, links: &[(usize, Vec<TaskPull>)]) -> Vec<BoardCard> {
    let mut links: BTreeMap<_, _> = links
        .iter()
        .map(|(index, pulls)| {
            (
                tasks[*index].id.clone(),
                TaskLink {
                    branch: Some("bruhs/task".into()),
                    pulls: pulls.clone(),
                    workspace_fingerprint: Some("fixture".into()),
                },
            )
        })
        .collect();
    for task in &tasks {
        links
            .entry(task.id.clone())
            .or_default()
            .workspace_fingerprint = Some("fixture".into());
    }
    let snapshot = CoordinationSnapshot {
        tasks,
        ..CoordinationSnapshot::default()
    };
    cards(&snapshot, &links)
}

fn only(cards: &[BoardCard]) -> (Lane, &str) {
    assert_eq!(cards.len(), 1, "{cards:?}");
    (cards[0].lane, cards[0].status.label.as_str())
}

#[test]
fn a_working_agent_without_a_pull_request_is_building() {
    let cards = board(vec![task(Relationship::Root, TaskState::Running, 1)], &[]);
    assert_eq!(only(&cards), (Lane::Building, "Working"));
    assert!(cards[0].status.busy);
}

#[test]
fn a_finished_turn_without_a_pull_request_is_idle_building() {
    let cards = board(vec![task(Relationship::Root, TaskState::Completed, 1)], &[]);
    assert_eq!(only(&cards), (Lane::Building, "Idle"));
}

#[test]
fn verification_folds_into_its_parent_and_moves_it_to_validating() {
    let parent = task(Relationship::Root, TaskState::Completed, 1);
    let running = child(&parent, Relationship::Verify, TaskState::Running, 2);
    let cards = board(vec![parent, running], &[]);
    assert_eq!(only(&cards), (Lane::Validating, "Verifying"));
    assert_eq!(cards[0].verifications, 1);
}

#[test]
fn a_failed_verification_is_reported_until_the_task_gets_new_work() {
    let mut parent = task(Relationship::Root, TaskState::Completed, 1);
    let failed = child(&parent, Relationship::Verify, TaskState::Failed, 2);
    let cards = board(vec![parent.clone(), failed.clone()], &[]);
    assert_eq!(only(&cards), (Lane::Validating, "Verifier failed"));

    parent.messages.push(TaskMessage {
        role: "user".into(),
        text: "fix it".into(),
        at: EpochMs::saturating_from_i64(3),
    });
    parent.state = TaskState::Running;
    let cards = board(vec![parent, failed], &[]);
    assert_eq!(only(&cards), (Lane::Building, "Working"));
}

#[test]
fn pull_request_progress_sets_the_lane() {
    let cases = [
        (
            pull(PullState::Draft, ChecksState::None, None, "MERGEABLE"),
            Lane::Building,
            "Draft PR",
        ),
        (
            pull(PullState::Open, ChecksState::Pending, None, "MERGEABLE"),
            Lane::Validating,
            "Checks running",
        ),
        (
            pull(PullState::Open, ChecksState::Failing, None, "MERGEABLE"),
            Lane::Validating,
            "Checks failing",
        ),
        (
            pull(
                PullState::Open,
                ChecksState::Passing,
                Some("REVIEW_REQUIRED"),
                "MERGEABLE",
            ),
            Lane::InReview,
            "Awaiting review",
        ),
        (
            pull(
                PullState::Open,
                ChecksState::Passing,
                Some("CHANGES_REQUESTED"),
                "MERGEABLE",
            ),
            Lane::InReview,
            "Changes requested",
        ),
        (
            pull(
                PullState::Open,
                ChecksState::Passing,
                Some("APPROVED"),
                "CONFLICTING",
            ),
            Lane::InReview,
            "Merge conflict",
        ),
        (
            pull(PullState::Open, ChecksState::None, None, "UNKNOWN"),
            Lane::InReview,
            "Awaiting review",
        ),
        (
            pull(
                PullState::Open,
                ChecksState::Passing,
                Some("APPROVED"),
                "MERGEABLE",
            ),
            Lane::Ready,
            "Mergeable",
        ),
        (
            pull(PullState::Open, ChecksState::None, None, "MERGEABLE"),
            Lane::Ready,
            "Mergeable",
        ),
        (
            pull(
                PullState::Merged,
                ChecksState::Passing,
                Some("APPROVED"),
                "UNKNOWN",
            ),
            Lane::Done,
            "Merged",
        ),
    ];
    for (pull, lane, label) in cases {
        let cards = board(
            vec![task(Relationship::Root, TaskState::Completed, 1)],
            &[(0, vec![pull.clone()])],
        );
        assert_eq!(only(&cards), (lane, label), "{pull:?}");
    }
}

#[test]
fn the_least_advanced_open_pull_request_holds_the_card_back() {
    let ready = pull(
        PullState::Open,
        ChecksState::Passing,
        Some("APPROVED"),
        "MERGEABLE",
    );
    let review = pull(
        PullState::Open,
        ChecksState::Passing,
        Some("REVIEW_REQUIRED"),
        "MERGEABLE",
    );
    let merged = pull(PullState::Merged, ChecksState::Passing, None, "UNKNOWN");
    let cards = board(
        vec![task(Relationship::Root, TaskState::Completed, 1)],
        &[(0, vec![ready, merged, review])],
    );
    assert_eq!(only(&cards), (Lane::InReview, "Awaiting review"));
}

#[test]
fn a_closed_unmerged_pull_request_leaves_the_task_building() {
    let closed = pull(PullState::Closed, ChecksState::Passing, None, "UNKNOWN");
    let cards = board(
        vec![task(Relationship::Root, TaskState::Completed, 1)],
        &[(0, vec![closed])],
    );
    assert_eq!(only(&cards), (Lane::Building, "Idle"));
}

#[test]
fn agent_activity_outranks_pull_request_status_but_keeps_the_lane() {
    let review = pull(
        PullState::Open,
        ChecksState::Passing,
        Some("CHANGES_REQUESTED"),
        "MERGEABLE",
    );
    let mut addressing = task(Relationship::Root, TaskState::WaitingApproval, 1);
    addressing
        .approvals
        .push(crate::coordination::PendingApproval {
            id: "a".into(),
            tool: "Bash".into(),
            input: serde_json::Value::Null,
        });
    let cards = board(vec![addressing], &[(0, vec![review])]);
    assert_eq!(only(&cards), (Lane::InReview, "Needs approval"));
    assert_eq!(cards[0].status.tone, Tone::Action);
    assert_eq!(cards[0].approvals, 1);
}

#[test]
fn a_merged_task_that_is_working_again_is_not_done() {
    let merged = pull(PullState::Merged, ChecksState::Passing, None, "UNKNOWN");
    let cards = board(
        vec![task(Relationship::Root, TaskState::Running, 1)],
        &[(0, vec![merged])],
    );
    assert_eq!(only(&cards), (Lane::Building, "Working"));
}

#[test]
fn delegates_get_their_own_cards_and_count_on_the_parent() {
    let parent = task(Relationship::Root, TaskState::WaitingChild, 1);
    let delegate = child(&parent, Relationship::Delegate, TaskState::Running, 2);
    let side = child(&parent, Relationship::SideChat, TaskState::Completed, 3);
    let parent_id = parent.id.clone();
    let cards = board(vec![parent, delegate, side], &[]);
    assert_eq!(cards.len(), 2);
    let parent = cards.iter().find(|card| card.id == parent_id).unwrap();
    assert_eq!((parent.children, parent.active_children), (1, 1));
    assert_eq!(parent.status.label, "Waiting on delegate");
    assert_eq!(parent.updated_at, EpochMs::saturating_from_i64(3));
}

#[test]
fn an_orphaned_verification_keeps_a_card() {
    let mut orphan = task(Relationship::Verify, TaskState::Completed, 1);
    orphan.parent_id = Some(ThreadId::new_v4());
    assert_eq!(board(vec![orphan], &[]).len(), 1);
}

#[test]
fn children_before_parents_preserve_card_and_review_ties() {
    let parent = task(Relationship::Root, TaskState::Completed, 1);
    let first = child(&parent, Relationship::Verify, TaskState::Running, 2);
    let last = child(&parent, Relationship::Verify, TaskState::Running, 2);
    let fork = child(&parent, Relationship::Fork, TaskState::Ready, 3);
    let mut orphan = task(Relationship::SideChat, TaskState::Ready, 3);
    orphan.parent_id = Some(ThreadId::new_v4());
    let expected = [fork.id.clone(), orphan.id.clone(), parent.id.clone()];
    let latest = last.id.clone();
    let snapshot = CoordinationSnapshot {
        tasks: vec![first, fork, orphan, last, parent],
        ..Default::default()
    };
    let index = BoardIndex::new(&snapshot);
    assert!(index.card_tasks().map(|task| &task.id).eq(&expected));
    let cards = index.cards(&BTreeMap::new());
    assert!(cards.iter().map(|card| &card.id).eq(&expected));
    let parent = &cards[2];
    assert_eq!((parent.children, parent.active_children), (1, 1));
    assert_eq!(parent.verifications, 2);
    assert_eq!(parent.verification.as_ref().unwrap().task_id, latest);
}

#[test]
#[ignore = "diagnostic release timings for card construction and sorting"]
fn board_projection_cost() {
    use std::{hint::black_box, time::Instant};
    for size in [25, 100, 1_000, 5_000] {
        let mut snapshot = CoordinationSnapshot::default();
        for i in 0..size / 5 {
            let at = i64::try_from(i * 5).unwrap();
            let root = task(Relationship::Root, TaskState::Completed, at);
            snapshot.tasks.extend([
                child(&root, Relationship::Delegate, TaskState::Running, at + 1),
                child(&root, Relationship::Verify, TaskState::Running, at + 2),
                child(&root, Relationship::SideChat, TaskState::Completed, at + 3),
                root,
                task(Relationship::Root, TaskState::Completed, at + 4),
            ]);
        }
        let links = BTreeMap::new();
        let build = || cards(black_box(&snapshot), &links);
        assert_eq!(build().len(), size * 3 / 5);
        let mut samples = (0..31)
            .map(|_| {
                let start = Instant::now();
                black_box(build());
                start.elapsed()
            })
            .collect::<Vec<_>>();
        samples.sort_unstable();
        println!("board / {size} tasks: median {:?}", samples[15]);
    }
}

#[test]
fn cards_needing_the_owner_sort_first_within_a_lane() {
    let quiet = task(Relationship::Root, TaskState::Completed, 9);
    let mut asking = task(Relationship::Root, TaskState::WaitingApproval, 1);
    asking.title = "Asking".into();
    let cards = board(vec![quiet, asking], &[]);
    assert_eq!(cards[0].title, "Asking");
}

#[test]
fn checks_summary_prefers_failures_over_pending_work() {
    let check = |state: &str, conclusion: Option<&str>| Check {
        name: "ci".into(),
        state: state.into(),
        conclusion: conclusion.map(str::to_owned),
        url: None,
    };
    assert_eq!(ChecksState::of(&[]), ChecksState::None);
    assert_eq!(
        ChecksState::of(&[
            check("IN_PROGRESS", None),
            check("COMPLETED", Some("FAILURE"))
        ]),
        ChecksState::Failing
    );
    assert_eq!(
        ChecksState::of(&[check("IN_PROGRESS", None)]),
        ChecksState::Pending
    );
    assert_eq!(
        ChecksState::of(&[check("COMPLETED", Some("SUCCESS"))]),
        ChecksState::Passing
    );
}

#[test]
fn new_work_after_a_merge_keeps_the_card_on_the_board() {
    let mut merged = pull(PullState::Merged, ChecksState::Passing, None, "UNKNOWN");
    merged.updated_at = Some(EpochMs::saturating_from_i64(5));
    let mut task = task(Relationship::Root, TaskState::Completed, 1);
    let cards = board(vec![task.clone()], &[(0, vec![merged.clone()])]);
    assert_eq!(only(&cards), (Lane::Done, "Merged"));

    task.messages.push(TaskMessage {
        role: "user".into(),
        text: "follow up".into(),
        at: EpochMs::saturating_from_i64(9),
    });
    let cards = board(vec![task], &[(0, vec![merged])]);
    assert_eq!(only(&cards), (Lane::Building, "Idle"));
}

#[test]
fn running_work_is_never_filed_away_as_archived() {
    let mut task = task(Relationship::Root, TaskState::WaitingApproval, 1);
    task.archived_at = Some(EpochMs::saturating_from_i64(2));
    assert!(!board(vec![task.clone()], &[])[0].archived);
    task.state = TaskState::Completed;
    assert!(board(vec![task], &[])[0].archived);
}

#[test]
fn forge_times_parse_as_utc_and_odd_ones_are_unknown() {
    assert_eq!(
        parse_utc("2026-11-13T00:00:00Z"),
        EpochMs::new(1_794_528_000_000).ok()
    );
    assert_eq!(
        parse_utc("1970-01-01T00:00:01.250Z"),
        EpochMs::new(1_000).ok()
    );
    assert_eq!(
        parse_utc("2024-02-29T12:00:00+00:00"),
        EpochMs::new(1_709_208_000_000).ok()
    );
    assert_eq!(parse_utc("2026-11-13T00:00:00+02:00"), None);
    assert_eq!(parse_utc("yesterday"), None);
    assert_eq!(parse_utc(""), None);
}

#[test]
fn requests_settled_before_the_task_existed_are_earlier_work_on_the_branch() {
    let at = |ms| Some(EpochMs::saturating_from_i64(ms));
    let mut old_merge = pull(PullState::Merged, ChecksState::Passing, None, "UNKNOWN");
    old_merge.updated_at = at(5);
    let mut current = pull(PullState::Draft, ChecksState::None, None, "MERGEABLE");
    current.number = 8;
    current.updated_at = at(3);
    let task = task(Relationship::Root, TaskState::Completed, 10);

    let cards = board(vec![task.clone()], &[(0, vec![old_merge.clone()])]);
    assert_eq!(
        only(&cards),
        (Lane::Building, "Idle"),
        "an old merge is not Done"
    );
    assert!(cards[0].pulls.is_empty());

    let cards = board(vec![task], &[(0, vec![current, old_merge])]);
    assert_eq!(
        cards[0].pulls.len(),
        1,
        "the open request counts even if older"
    );
    assert_eq!(only(&cards), (Lane::Building, "Draft PR"));
}
