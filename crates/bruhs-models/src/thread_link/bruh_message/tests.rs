use super::*;
use crate::crew::{BruhAccess, BruhLook, BruhState, BruhStatus};
use crate::reactive::{ReactiveRun, RunStatus};
use crate::thread_link::{
    delivery_prompt, parse_delivery, Answer, ThreadOperation, MAX_HOPS, MAX_MESSAGE_CHARS,
};

const ADA: &str = "a1b2c3d4-0000-4000-8000-000000000000";
const LOWER_ADA: &str = "ffff0000-0000-4000-8000-000000000000";
const CALLER: &str = "11111111-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

fn bruh(id: &str, name: &str, status: BruhStatus) -> BruhState {
    BruhState {
        agent_id: id.into(),
        name: name.into(),
        look: BruhLook::default(),
        access: BruhAccess::default(),
        effort: None,
        status,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    }
}

fn crew() -> Vec<BruhState> {
    vec![
        bruh(ADA, "Ada", BruhStatus::Asleep),
        bruh(LOWER_ADA, "ada", BruhStatus::Working),
        bruh("b9", "Bo", BruhStatus::Asleep),
    ]
}

fn outgoing<'a>(
    to: &'a str,
    message: &'a str,
    wait: bool,
    caller_prompt: &'a str,
) -> BruhOutgoing<'a> {
    BruhOutgoing {
        caller_id: CALLER,
        caller_title: "Sender",
        caller_prompt,
        ids: &[CALLER],
        name_or_id: to,
        message,
        wait,
        max_hops: MAX_HOPS,
        caller_full_access: false,
    }
}

fn run(id: &str, status: RunStatus) -> ReactiveRun {
    let mut run: ReactiveRun = serde_json::from_value(serde_json::json!({
        "id": id, "agent_id": "b9", "source_id": null, "subscription_id": null,
        "event_id": null, "status": "queued", "prompt": id, "thread_id": "t",
        "session_id": null, "created_at": 1, "updated_at": 1,
        "not_before": 1, "result": null, "error": null,
    }))
    .unwrap();
    run.status = status;
    run
}

#[test]
fn a_bruh_is_found_by_id_name_or_prefix_and_ambiguity_is_refused() {
    let bruhs = crew();
    assert_eq!(resolve_bruh("Bo", &bruhs).unwrap().agent_id, "b9");
    assert_eq!(resolve_bruh(" bo ", &bruhs).unwrap().agent_id, "b9");
    assert_eq!(resolve_bruh("b9", &bruhs).unwrap().name, "Bo");
    assert_eq!(resolve_bruh(ADA, &bruhs).unwrap().name, "Ada");
    assert_eq!(resolve_bruh("a1b2", &bruhs).unwrap().name, "Ada");
    // Three characters are too few for a prefix.
    assert!(!resolve_bruh("a1b", &bruhs).unwrap_err().ok);
    let ambiguous = resolve_bruh("ADA", &bruhs).unwrap_err();
    assert!(!ambiguous.ok);
    assert_eq!(
        ambiguous.text,
        "Not sent: \"ADA\" matches more than one bruh: Ada, ada. Use the id from list_threads."
    );
    let unknown = resolve_bruh("Zed", &bruhs).unwrap_err();
    assert!(!unknown.ok);
    assert_eq!(
        unknown.text,
        "Not sent: no bruh is called \"Zed\". list_threads names them."
    );
    let prefixes = [
        bruh("abcd0001", "One", BruhStatus::Asleep),
        bruh("abcd0002", "Two", BruhStatus::Asleep),
    ];
    assert!(resolve_bruh("abcd", &prefixes)
        .unwrap_err()
        .text
        .contains("more than one bruh: One, Two"));
}

#[test]
fn a_bruh_message_carries_the_thread_header_and_the_hop_rule() {
    let bruhs = crew();
    let plan = plan_bruh_message(&outgoing("Bo", "check the notes", false, ""), &bruhs).unwrap();
    assert_eq!(plan.agent_id, "b9");
    assert_eq!(plan.name, "Bo");
    let view = parse_delivery(&plan.prompt).unwrap();
    assert_eq!(view.hops, 1);
    assert_eq!(view.from_title, "Sender");
    assert_eq!(view.from_id, "11111111");
    assert_eq!(view.body, "check the notes");
    assert!(!view.awaited);
    // A bruh has no thread tools: nothing tells it to message back.
    assert!(!plan.prompt.contains("message_thread"));
    assert!(plan
        .prompt
        .contains("Its agent does not see your reply; it stays in this chat."));

    let waited = plan_bruh_message(&outgoing("Bo", "sum it", true, &plan.prompt), &bruhs).unwrap();
    let view = parse_delivery(&waited.prompt).unwrap();
    assert_eq!(view.hops, 2);
    assert!(view.awaited);
    assert_eq!(
        (view.from_title, view.from_id, view.body),
        ("Sender", "11111111", "sum it")
    );
    assert!(waited
        .prompt
        .contains("your final reply to this message is returned to it"));
    assert!(!waited.prompt.contains("message_thread"));

    let at_limit = delivery_prompt("Sender", "11111111", MAX_HOPS, MAX_HOPS, false, "x");
    let refused =
        plan_bruh_message(&outgoing("Bo", "again", false, &at_limit), &bruhs).unwrap_err();
    assert!(!refused.ok);
    assert!(refused.text.contains("reached its limit of 6 messages"));

    let mut held = crew();
    held[2].status = BruhStatus::Paused;
    assert_eq!(
        plan_bruh_message(&outgoing("Bo", "go", false, ""), &held)
            .unwrap_err()
            .text,
        "Not sent: Bo is paused. Tell the user; they can resume it."
    );
    held[2].status = BruhStatus::Off;
    assert_eq!(
        plan_bruh_message(&outgoing("Bo", "go", false, ""), &held)
            .unwrap_err()
            .text,
        "Not sent: Bo is off. Tell the user."
    );
    // Busy bruhs still take work: it queues behind what they are doing.
    for status in [BruhStatus::Working, BruhStatus::NeedsYou] {
        held[2].status = status;
        assert!(plan_bruh_message(&outgoing("Bo", "go", false, ""), &held).is_ok());
    }
    assert!(
        !plan_bruh_message(&outgoing("Zed", "go", false, ""), &bruhs)
            .unwrap_err()
            .ok
    );
}

#[test]
fn a_bruh_message_needs_a_service_known_to_speak_rooms() {
    use crate::crew::{CREW_PROTOCOL, ROOMS_PROTOCOL};
    assert_eq!(bruh_service_refusal(None), Some(BRUH_SERVICE_UNKNOWN));
    assert_eq!(
        bruh_service_refusal(Some(ROOMS_PROTOCOL - 1)),
        Some(BRUH_SERVICE_OLD)
    );
    assert_eq!(bruh_service_refusal(Some(ROOMS_PROTOCOL)), None);
    assert_eq!(bruh_service_refusal(Some(CREW_PROTOCOL)), None);
}

#[test]
fn a_full_access_bruh_takes_messages_only_from_a_full_access_turn() {
    let mut bruhs = crew();
    bruhs[2].access.level = AccessLevel::Full;
    let refused = plan_bruh_message(&outgoing("Bo", "deploy", false, ""), &bruhs).unwrap_err();
    assert!(!refused.ok);
    assert_eq!(
            refused.text,
            "Not sent: Bo has Full access, and this thread doesn't. Ask the user to message Bo themselves, or to give this thread Full access."
        );
    let full = BruhOutgoing {
        caller_full_access: true,
        ..outgoing("Bo", "deploy", false, "")
    };
    assert_eq!(plan_bruh_message(&full, &bruhs).unwrap().agent_id, "b9");
    // Read only and Ask first bruhs take messages from any writing turn;
    // an Ask first bruh asks the owner before it acts.
    for level in [AccessLevel::ReadOnly, AccessLevel::Ask] {
        bruhs[2].access.level = level;
        assert!(plan_bruh_message(&outgoing("Bo", "deploy", false, ""), &bruhs).is_ok());
    }
}

#[test]
fn a_waited_chat_answers_from_its_run_or_the_run_it_merged_into() {
    let mut done = run("r1", RunStatus::Completed);
    done.result = Some("done".into());
    assert_eq!(chat_answer(&[done], "r1"), Some(Answer::Replied("done")));

    let cancelled = run("r1", RunStatus::Cancelled);
    assert_eq!(chat_answer(&[cancelled], "r1"), Some(Answer::Stopped));

    let mut failed = run("r1", RunStatus::Failed);
    failed.error = Some("x".into());
    assert_eq!(chat_answer(&[failed], "r1"), Some(Answer::Failed("x")));
    let interrupted = run("r1", RunStatus::Interrupted);
    assert_eq!(
        chat_answer(&[interrupted], "r1"),
        Some(Answer::Failed(STOPPED_LINE))
    );

    let mut merged = run("r2", RunStatus::Merged);
    merged.merged_into = Some("r3".into());
    let mut both = run("r3", RunStatus::Completed);
    both.result = Some("both".into());
    assert_eq!(
        chat_answer(&[merged.clone(), both], "r2"),
        Some(Answer::Replied("both"))
    );
    // Merged into a run that is still going: no answer yet.
    assert_eq!(
        chat_answer(&[merged.clone(), run("r3", RunStatus::Running)], "r2"),
        None
    );
    // A loop of merges never answers and never spins.
    let mut back = run("r3", RunStatus::Merged);
    back.merged_into = Some("r2".into());
    assert_eq!(chat_answer(&[merged, back], "r2"), None);

    assert_eq!(chat_answer(&[run("r1", RunStatus::Queued)], "r1"), None);
    assert_eq!(chat_answer(&[run("r1", RunStatus::Running)], "r1"), None);
    assert_eq!(chat_answer(&[], "r1"), None);

    assert_eq!(
        bruh_answer_reply("Bo", Answer::Replied("done")).text,
        "Bo answered:\n\ndone"
    );
    assert!(bruh_answer_reply("Bo", Answer::Replied("done")).ok);
    assert!(bruh_answer_reply("Bo", Answer::Replied("  ")).ok);
    let stopped = bruh_answer_reply("Bo", Answer::Stopped);
    assert_eq!(
        (stopped.ok, stopped.text.as_str()),
        (false, "Bo was stopped before it answered.")
    );
    let failed = bruh_answer_reply("Bo", Answer::Failed("no network"));
    assert_eq!(
        (failed.ok, failed.text.as_str()),
        (false, "Bo could not answer: no network")
    );
    let removed = bruh_answer_reply("Bo", Answer::Removed);
    assert_eq!(
        (removed.ok, removed.text.as_str()),
        (false, "Bo never ran the message.")
    );
    let sent = bruh_sent_reply("Bo");
    assert!(sent.ok);
    assert_eq!(
            sent.text,
            "Sent to Bo. Its answer stays in Bo's chat in the crew and does not come back here, so finish this turn."
        );
}

#[test]
fn message_bruh_is_a_write_and_round_trips() {
    let op: ThreadOperation = serde_json::from_str(
        r#"{"op":"message_bruh","name_or_id":"Bo","message":"hi","wait":true}"#,
    )
    .unwrap();
    assert!(op.writes() && op.waits() && op.validate().is_ok());
    assert_eq!(
        op,
        ThreadOperation::MessageBruh {
            name_or_id: "Bo".into(),
            message: "hi".into(),
            wait: true,
            caller_full_access: false,
        }
    );
    let plain: ThreadOperation =
        serde_json::from_str(r#"{"op":"message_bruh","name_or_id":"Bo","message":"hi"}"#).unwrap();
    assert!(plain.writes() && !plain.waits());
    // An unset wait stays off the wire.
    assert_eq!(
        serde_json::to_string(&plain).unwrap(),
        r#"{"op":"message_bruh","name_or_id":"Bo","message":"hi"}"#
    );
    assert!(serde_json::from_str::<ThreadOperation>(
        r#"{"op":"message_bruh","name_or_id":"Bo","message":"hi","access":"full"}"#
    )
    .is_err());

    let bruh_op = |name_or_id: &str, message: String| ThreadOperation::MessageBruh {
        name_or_id: name_or_id.into(),
        message,
        wait: false,
        caller_full_access: false,
    };
    let not_a_bruh = Err("name_or_id is not a bruh name or id.");
    assert_eq!(bruh_op(" ", "hi".into()).validate(), not_a_bruh);
    assert_eq!(
        bruh_op(&"x".repeat(129), "hi".into()).validate(),
        not_a_bruh
    );
    assert!(bruh_op(&"x".repeat(128), "hi".into()).validate().is_ok());
    assert_eq!(
        bruh_op("Bo", " ".into()).validate(),
        Err("message is empty.")
    );
    assert_eq!(
        bruh_op("Bo", "m".repeat(MAX_MESSAGE_CHARS + 1)).validate(),
        Err("message is too long.")
    );
}

fn bruh_wait(caller: &ThreadId, run_id: &str) -> BruhWait {
    BruhWait {
        request_id: format!("ask-{run_id}"),
        caller: caller.clone(),
        agent_id: "b9".into(),
        name: "Bo".into(),
        run_id: run_id.into(),
        seen: false,
    }
}

fn done(id: &str, result: &str) -> ReactiveRun {
    let mut run = run(id, RunStatus::Completed);
    run.result = Some(result.into());
    run
}

#[test]
fn a_held_bruh_wait_answers_once_from_the_run_page() {
    let caller = ThreadId::new_v4();
    let mut waits = vec![bruh_wait(&caller, "r-done"), bruh_wait(&caller, "r-busy")];
    let bruhs = crew();
    let pages = [(
        "b9".to_string(),
        vec![
            run("r-busy", RunStatus::Running),
            done("r-done", "All green."),
        ],
    )];
    let due = due_bruh_answers(&mut waits, &bruhs, &pages);
    assert_eq!(due.len(), 1, "only the completed run answers");
    assert_eq!(due[0].0.request_id, "ask-r-done");
    assert!(due[0].1.ok);
    assert_eq!(due[0].1.text, "Bo answered:\n\nAll green.");
    // The running one still waits, and the answered one never answers twice.
    assert_eq!(waits.len(), 1);
    assert_eq!(waits[0].run_id, "r-busy");
    assert!(due_bruh_answers(&mut waits, &bruhs, &pages).is_empty());
    // No page for its bruh (the read failed): nothing changes.
    assert!(due_bruh_answers(&mut waits, &bruhs, &[]).is_empty());
    assert_eq!(waits.len(), 1);
}

#[test]
fn a_bruh_wait_ends_as_removed_when_the_bruh_leaves_the_crew() {
    let caller = ThreadId::new_v4();
    let mut waits = vec![bruh_wait(&caller, "r-1")];
    let others = [bruh(ADA, "Ada", BruhStatus::Asleep)];
    // No page is needed, and a page still showing the run doesn't help.
    let page = [("b9".to_string(), vec![run("r-1", RunStatus::Running)])];
    let due = due_bruh_answers(&mut waits, &others, &page);
    assert_eq!(due.len(), 1);
    assert!(!due[0].1.ok);
    assert_eq!(due[0].1.text, "Bo never ran the message.");
    assert!(waits.is_empty());
}

#[test]
fn an_empty_crew_ends_no_wait_on_its_own() {
    let caller = ThreadId::new_v4();
    let mut waits = vec![bruh_wait(&caller, "r-1")];
    // A crew that has not loaded reads as empty: nobody has left it.
    assert!(due_bruh_answers(&mut waits, &[], &[]).is_empty());
    let page = [("b9".to_string(), vec![run("r-1", RunStatus::Running)])];
    assert!(due_bruh_answers(&mut waits, &[], &page).is_empty());
    assert_eq!(waits.len(), 1);
    // Its own run still answers it.
    let page = [("b9".to_string(), vec![done("r-1", "Done.")])];
    assert_eq!(due_bruh_answers(&mut waits, &[], &page).len(), 1);
}

#[test]
fn a_bruh_wait_ends_as_removed_when_a_run_it_saw_is_gone() {
    let caller = ThreadId::new_v4();
    let bruhs = crew();
    let mut waits = vec![bruh_wait(&caller, "r-1")];
    let empty = [("b9".to_string(), Vec::new())];
    // A run not shown yet may still be on its way.
    assert!(due_bruh_answers(&mut waits, &bruhs, &empty).is_empty());
    assert!(!waits[0].seen);
    // Once shown it counts as seen; missing after that, the wait ends.
    let shown = [("b9".to_string(), vec![run("r-1", RunStatus::Queued)])];
    assert!(due_bruh_answers(&mut waits, &bruhs, &shown).is_empty());
    assert!(waits[0].seen);
    let due = due_bruh_answers(&mut waits, &bruhs, &empty);
    assert_eq!(due.len(), 1);
    assert!(!due[0].1.ok);
    assert_eq!(due[0].1.text, "Bo never ran the message.");
    assert!(waits.is_empty());
}

#[test]
fn a_seen_run_missing_from_a_full_page_still_waits() {
    let caller = ThreadId::new_v4();
    let bruhs = crew();
    let mut waits = vec![bruh_wait(&caller, "r-1")];
    let shown = [("b9".to_string(), vec![run("r-1", RunStatus::Running)])];
    assert!(due_bruh_answers(&mut waits, &bruhs, &shown).is_empty());
    // A full page of newer runs may only have pushed it past the end.
    let newer: Vec<ReactiveRun> = (0..HISTORY_LIMIT)
        .map(|n| run(&format!("n-{n}"), RunStatus::Completed))
        .collect();
    let full = [("b9".to_string(), newer.clone())];
    assert!(due_bruh_answers(&mut waits, &bruhs, &full).is_empty());
    assert_eq!(waits.len(), 1);
    // One short of full, the page is the bruh's whole history: gone.
    let short = [("b9".to_string(), newer[1..].to_vec())];
    assert_eq!(due_bruh_answers(&mut waits, &bruhs, &short).len(), 1);
}

#[test]
fn a_turn_that_ends_drops_its_bruh_waits() {
    let ended = ThreadId::new_v4();
    let other = ThreadId::new_v4();
    let mut waits = vec![
        bruh_wait(&ended, "r-1"),
        bruh_wait(&other, "r-2"),
        bruh_wait(&ended, "r-3"),
    ];
    forget_bruh_waits_of(&mut waits, ended.as_str());
    assert_eq!(
        waits
            .iter()
            .map(|wait| wait.run_id.as_str())
            .collect::<Vec<_>>(),
        ["r-2"]
    );
}

#[test]
fn a_bruh_wait_is_kept_only_for_the_turn_that_sent_it() {
    assert!(same_turn(Some(4), Some(4)));
    assert!(!same_turn(Some(4), None), "the turn ended");
    assert!(!same_turn(Some(4), Some(5)), "a new turn began");
    assert!(!same_turn(None, None), "no turn sent it");
}
