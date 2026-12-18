use super::*;

fn goal(text: &str, paused: bool) -> ThreadGoal {
    ThreadGoal {
        text: text.to_string(),
        paused,
    }
}

#[test]
fn goal_requires_a_word_boundary() {
    assert_eq!(
        classify_command("/goalpost", AgentProvider::Claude),
        CommandKind::Send
    );
    assert_eq!(
        classify_command("  /goal  ", AgentProvider::Claude),
        CommandKind::Show
    );
    assert_eq!(
        classify_command("/goal clear", AgentProvider::Codex),
        CommandKind::Clear
    );
    assert_eq!(
        classify_command("/goal ship the tests", AgentProvider::Claude),
        CommandKind::SetGoal("ship the tests".into())
    );
    assert_eq!(
        classify_command("hello\n/goal hi", AgentProvider::Claude),
        CommandKind::Send
    );
}

#[test]
fn pause_and_resume_are_codex_goals() {
    assert_eq!(
        classify_command("/goal pause", AgentProvider::Claude),
        CommandKind::CodexOnly
    );
    assert_eq!(
        classify_command("/goal resume", AgentProvider::Claude),
        CommandKind::CodexOnly
    );
    assert_eq!(
        classify_command("/goal pause", AgentProvider::Codex),
        CommandKind::Pause
    );
    assert_eq!(
        classify_command("/goal resume", AgentProvider::Codex),
        CommandKind::Resume
    );
}

#[test]
fn handoff_and_second_opinion_take_an_argument() {
    assert_eq!(
        classify_command("/handoff ship it", AgentProvider::Claude),
        CommandKind::Handoff("ship it".into())
    );
    assert_eq!(
        classify_command("/handoff", AgentProvider::Codex),
        CommandKind::Handoff(String::new())
    );
    assert_eq!(
        classify_command("/second-opinion races", AgentProvider::Claude),
        CommandKind::SecondOpinion("races".into())
    );
    assert_eq!(
        classify_command("/handoffs", AgentProvider::Claude),
        CommandKind::Send
    );
    let review = prepare_command("/second-opinion", AgentProvider::Claude, None, false);
    assert!(!review.send && !review.queue, "a review is never a turn");
    assert_eq!(
        classify_command("/role  Writer ", AgentProvider::Codex),
        CommandKind::Role("Writer".into())
    );
    assert_eq!(
        classify_command("/roles", AgentProvider::Claude),
        CommandKind::Send
    );
    let role = prepare_command("/role Writer", AgentProvider::Claude, None, true);
    assert!(
        !role.send && !role.queue && role.notice.is_none(),
        "the surface applies a role"
    );
    let handoff = prepare_command("/handoff x", AgentProvider::Claude, None, true);
    assert!(handoff.queue && !handoff.send, "waits for the running turn");
}

#[test]
fn compact_is_only_the_bare_command() {
    assert_eq!(
        classify_command("/compact", AgentProvider::Claude),
        CommandKind::Compact
    );
    assert_eq!(
        classify_command("/compact now", AgentProvider::Codex),
        CommandKind::Send
    );
}

#[test]
fn claude_compact_sends_and_codex_stays_local() {
    let claude = prepare_command("/compact", AgentProvider::Claude, None, false);
    assert!(claude.send);
    assert!(claude.notice.is_none());
    let queued = prepare_command("/compact", AgentProvider::Claude, None, true);
    assert!(queued.queue);
    assert!(!queued.send);
    let codex = prepare_command("/compact", AgentProvider::Codex, None, false);
    assert_eq!(codex.notice.as_deref(), Some(COMPACT_UNAVAILABLE));
    assert!(!codex.send);
}

#[test]
fn clear_and_pause_stop_only_while_the_goal_is_active() {
    let active = goal("ship it", false);
    let paused = goal("ship it", true);
    let clearing = prepare_command("/goal clear", AgentProvider::Claude, Some(&active), true);
    assert!(clearing.stop);
    assert!(matches!(clearing.write, GoalWrite::Remove));
    assert!(!prepare_command("/goal clear", AgentProvider::Claude, Some(&paused), true).stop);
    let pausing = prepare_command("/goal pause", AgentProvider::Codex, Some(&active), true);
    assert!(pausing.stop);
    assert!(!prepare_command("/goal pause", AgentProvider::Codex, Some(&paused), true).stop);
}

#[test]
fn a_new_goal_sends_when_idle_and_queues_while_streaming() {
    let idle = prepare_command("/goal ship it", AgentProvider::Claude, None, false);
    assert!(idle.send);
    assert!(matches!(idle.write, GoalWrite::Set(_)));
    let busy = prepare_command("/goal ship it", AgentProvider::Claude, None, true);
    assert!(busy.queue);
    assert!(matches!(busy.write, GoalWrite::Keep));
}

#[test]
fn resume_sends_when_a_goal_exists() {
    let missing = prepare_command("/goal resume", AgentProvider::Codex, None, false);
    assert!(!missing.send);
    assert_eq!(missing.notice.as_deref(), Some(GOAL_NONE));
    let active = goal("ship it", true);
    let resume = prepare_command("/goal resume", AgentProvider::Codex, Some(&active), false);
    assert!(resume.send);
    assert_eq!(
        resume.write,
        GoalWrite::Set(ThreadGoal {
            text: "ship it".into(),
            paused: false,
        })
    );
    let queued = prepare_command("/goal resume", AgentProvider::Codex, Some(&active), true);
    assert!(queued.queue);
    assert!(matches!(queued.write, GoalWrite::Keep));
}

#[test]
fn append_goal_skips_a_paused_goal_and_keeps_the_typed_prompt() {
    assert_eq!(append_goal("hello", None), "hello");
    assert_eq!(append_goal("hello", Some(&goal("ship it", true))), "hello");
    assert_eq!(
        append_goal("hello", Some(&goal(" ship it ", false))),
        "hello\n\nThe goal for this thread is: ship it\nWork until that is true."
    );
}

#[test]
fn skill_insertion_closes_the_token() {
    assert_eq!(
        insert_skill_mention("use $re please", 7, "review"),
        ("use $review please".into(), 12)
    );
    assert_eq!(
        insert_skill_mention("$re", 3, "review"),
        ("$review ".into(), 8)
    );
}
