use super::*;

#[test]
fn handoff_names_the_goal_and_forbids_tools() {
    let prompt = handoff_prompt("  ship the meter  ");
    assert!(prompt.contains("Its goal: ship the meter."));
    assert!(prompt.contains("Do not use tools"));
    assert!(handoff_prompt("").contains(HANDOFF_DEFAULT_GOAL));
}

#[test]
fn the_reviewer_is_the_other_provider() {
    assert_eq!(reviewer_for(AgentProvider::Claude), AgentProvider::Codex);
    assert_eq!(reviewer_for(AgentProvider::Codex), AgentProvider::Claude);
}

#[test]
fn second_opinion_keeps_the_end_of_a_long_answer() {
    let answer = format!("{}CONCLUSION", "x".repeat(SECOND_OPINION_MAX_CHARS * 2));
    let prompt = second_opinion_prompt("races", "fix it", &answer);
    assert!(prompt.contains("CONCLUSION"));
    assert!(prompt.contains("[…earlier text omitted]"));
    assert!(prompt.contains("Pay particular attention to: races"));
    assert!(prompt.len() < SECOND_OPINION_MAX_CHARS * 2);
    assert!(!second_opinion_prompt("", "t", "a").contains("particular attention"));
}

#[test]
fn the_followup_names_the_reviewer() {
    let draft = second_opinion_followup(AgentProvider::Codex, " - bug at a.rs:3 ");
    assert!(draft.starts_with("A second reviewer (Codex)"));
    assert!(draft.contains("- bug at a.rs:3\n"));
    assert!(draft.ends_with(SECOND_OPINION_FOLLOWUP_ASK));
}

/// A review that agrees ends there: no follow-up turn. Measured: of 15
/// Claude reviews of Codex chat answers, 14 agreed, and each follow-up
/// turn then cost ~25k tokens for nothing.
#[test]
fn an_agreeing_review_needs_no_follow_up() {
    assert!(review_holds_up("VERDICT: holds up\n"));
    assert!(review_holds_up("\n**VERDICT: holds up**"));
    assert!(review_holds_up("`verdict: Holds Up`"));
    assert!(!review_holds_up("VERDICT: problems\n- calc.py:2 subtracts"));
    assert!(
        !review_holds_up("Working through it: the answer holds up."),
        "no verdict line"
    );
    assert!(!review_holds_up(""));
    assert_eq!(
        second_opinion_agrees(AgentProvider::Codex),
        "Codex checked the last answer and found no problems."
    );
    assert!(second_opinion_prompt("", "t", "a").contains(VERDICT_HOLDS_UP));
}

/// The reviewer solves the problem itself, so a chat answer (no code to
/// read) still gets a real check.
#[test]
fn the_reviewer_works_the_problem_out_independently() {
    let prompt = second_opinion_prompt("", "How many km is 26.2 miles?", "40 km");
    assert!(prompt.contains("work the problem out yourself"));
    assert!(!prompt.contains("coding agent"), "not only for code");
}
