use super::*;
use serde_json::json;

fn answer(thread: &Thread, number: u64, state: &str) -> Lookup {
    Lookup {
        check: Check {
            project: thread.reply.settings_path().into(),
            branch: "topic".into(),
            threads: vec![("chat".into(), thread.key)],
            started: Instant::now(),
        },
        result: Ok(Some(Arc::new(PullRequest {
            number,
            title: "Synthetic review".into(),
            state: state.into(),
            url: format!("https://github.com/example/repo/pull/{number}"),
        }))),
    }
}

#[test]
fn pull_lifecycle_rejects_stale_and_unavailable_results_and_preserves_links() {
    let mut sidebar = Sidebar::fixture();
    let t = sidebar.threads.get_mut("thread-0").unwrap();
    t.reply.record_branch("topic");
    let mut state = State {
        owner: true,
        ..Default::default()
    };
    let mut old = answer(t, 12, "closed");
    let mut open = answer(t, 12, "open");
    open.check.started = old.check.started + Duration::from_secs(1);
    assert!(state.observe("chat", t, &open, true));
    assert!(!state.observe("chat", t, &old, true));
    old.check.started = open.check.started + Duration::from_secs(1);
    old.check.project.push_str("/other");
    assert!(!state.observe("chat", t, &old, true));
    assert!(!t.shelf.settled);
    let mut different = answer(t, 13, "closed");
    different.check.started = old.check.started;
    t.reply.record_branch("elsewhere");
    assert!(!state.observe("chat", t, &different, true));
    t.reply.record_branch("topic");
    let mut missing = answer(t, 0, "");
    missing.check.started = different.check.started;
    missing.result = Err("Signed out".into());
    assert!(!state.observe("chat", t, &missing, true));
    assert_eq!(state.observations["chat"].state, "open");
    missing.result = Ok(None);
    Arc::make_mut(&mut state.observations)
        .get_mut("chat")
        .unwrap()
        .explicit_link = true;
    assert!(!state.observe("chat", t, &missing, true));
    assert!(!state.observe("chat", t, &different, true));
    assert_eq!(state.observations["chat"].number, 12);
    assert!(!t.shelf.settled);
    Arc::make_mut(&mut state.observations)
        .get_mut("chat")
        .unwrap()
        .explicit_link = false;
    assert!(state.observe("chat", t, &missing, true));
    assert!(state.observations.is_empty());
}

#[test]
fn pull_lifecycle_only_marks_a_terminal_review_handled_once_it_can_settle() {
    let mut sidebar = Sidebar::fixture();
    let t = sidebar.threads.get_mut("thread-0").unwrap();
    t.reply.record_branch("topic");
    let merged = answer(t, 14, "merged");
    let saved = json!({"pull_preferences":{"merged":true},
        "project_defaults":{(t.reply.settings_path()):{"settle_merged":false}}})
    .to_string();
    let root = Object::parse(&saved).unwrap();
    assert!(!State::restore(&root, false).observe("chat", t, &merged, true));
    let mut state = State::restore(&root, true);
    assert!(state.observe("chat", t, &merged, true));
    assert!(!t.shelf.settled);
    state.projects.clear();
    t.shelf.pinned = true;
    assert!(!state.observe("chat", t, &merged, true));
    t.shelf.pinned = false;
    t.shelf.snoozed_until_ms = Some(9);
    assert!(!state.observe("chat", t, &merged, true));
    t.shelf.snoozed_until_ms = None;
    assert!(!state.observe("chat", t, &merged, false));
    assert!(!state.observations["chat"].handled);
    assert!(state.observe("chat", t, &merged, true));
    assert!(state.observations["chat"].handled);
    assert!(t.shelf.settled);
    t.shelf.restore(t.updated_at_ms);
    assert!(!state.observe("chat", t, &merged, true));
    assert_eq!(state.delay("chat", t), None);
    t.updated_at_ms += 1;
    assert_eq!(state.delay("chat", t), Some(86_400_000));
    assert!(!state.observe("chat", t, &merged, true));
    assert!(!t.shelf.settled);
    let closed = answer(t, 15, "closed");
    assert!(state.observe("chat", t, &closed, true));
    assert!(t.shelf.settled);
}
