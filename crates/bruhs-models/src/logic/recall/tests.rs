use super::*;

fn prompts() -> Vec<SentPrompt> {
    sent_prompts([
        ("1", true, "older"),
        ("2", false, "reply"),
        ("3", true, "  "),
        ("4", true, "newer"),
        ("5", true, "newer"),
        ("6", true, "older"),
    ])
}

#[test]
fn history_skips_blanks_and_collapses_consecutive_duplicates() {
    let prompts = prompts();
    assert_eq!(
        prompts
            .iter()
            .map(|prompt| (prompt.id.as_str(), prompt.text.as_str()))
            .collect::<Vec<_>>(),
        [("1", "older"), ("5", "newer"), ("6", "older")]
    );
}

#[test]
fn arrow_up_in_an_empty_composer_walks_backward() {
    let prompts = prompts();
    let first = recall_step(&prompts, None, "", false, RecallDirection::Older, true);
    assert_eq!(first.action, RecallAction::Place("older".into()));
    assert_eq!(first.cursor.as_ref().map(|cursor| cursor.index), Some(2));

    let second = recall_step(
        &prompts,
        first.cursor.as_ref(),
        "older",
        false,
        RecallDirection::Older,
        true,
    );
    assert_eq!(second.action, RecallAction::Place("newer".into()));

    let third = recall_step(
        &prompts,
        second.cursor.as_ref(),
        "newer",
        false,
        RecallDirection::Older,
        true,
    );
    assert_eq!(third.action, RecallAction::Place("older".into()));
    let stayed = recall_step(
        &prompts,
        third.cursor.as_ref(),
        "older",
        false,
        RecallDirection::Older,
        true,
    );
    assert_eq!(stayed.action, RecallAction::Place("older".into()));
    assert_eq!(stayed.cursor.as_ref().map(|cursor| cursor.index), Some(0));
}

#[test]
fn arrow_down_walks_forward_and_clears_past_the_newest() {
    let prompts = prompts();
    let oldest = RecallCursor {
        index: 0,
        placed: "older".into(),
    };
    let mid = recall_step(
        &prompts,
        Some(&oldest),
        "older",
        false,
        RecallDirection::Newer,
        true,
    );
    assert_eq!(mid.action, RecallAction::Place("newer".into()));
    let newest = recall_step(
        &prompts,
        mid.cursor.as_ref(),
        "newer",
        false,
        RecallDirection::Newer,
        true,
    );
    assert_eq!(newest.action, RecallAction::Place("older".into()));
    let cleared = recall_step(
        &prompts,
        newest.cursor.as_ref(),
        "older",
        false,
        RecallDirection::Newer,
        true,
    );
    assert_eq!(
        cleared,
        RecallOutcome {
            action: RecallAction::Clear,
            cursor: None,
        }
    );
}

#[test]
fn arrows_move_the_caret_until_the_recalled_line_edge() {
    let prompts = prompts();
    let cursor = RecallCursor {
        index: 1,
        placed: "newer".into(),
    };
    let up = recall_step(
        &prompts,
        Some(&cursor),
        "newer",
        false,
        RecallDirection::Older,
        false,
    );
    assert_eq!(up.action, RecallAction::Pass);
    assert_eq!(up.cursor.as_ref().map(|cursor| cursor.index), Some(1));
    let down = recall_step(
        &prompts,
        Some(&cursor),
        "newer",
        false,
        RecallDirection::Newer,
        false,
    );
    assert_eq!(down.action, RecallAction::Pass);
}

#[test]
fn an_edited_recall_is_a_normal_draft() {
    let prompts = prompts();
    let cursor = RecallCursor {
        index: 2,
        placed: "older".into(),
    };
    let edited = recall_step(
        &prompts,
        Some(&cursor),
        "older!",
        false,
        RecallDirection::Older,
        true,
    );
    assert_eq!(
        edited,
        RecallOutcome {
            action: RecallAction::Pass,
            cursor: None,
        }
    );
}

#[test]
fn an_attachment_blocks_recall_from_an_empty_composer() {
    let prompts = prompts();
    let blocked = recall_step(&prompts, None, "", true, RecallDirection::Older, true);
    assert_eq!(blocked.action, RecallAction::Pass);
}

#[test]
fn arrow_down_in_a_normal_composer_passes() {
    let prompts = prompts();
    let down = recall_step(&prompts, None, "", false, RecallDirection::Newer, true);
    assert_eq!(down.action, RecallAction::Pass);
    let typed = recall_step(&prompts, None, "draft", false, RecallDirection::Older, true);
    assert_eq!(typed.action, RecallAction::Pass);
}

#[test]
fn logical_lines_follow_newlines_and_ignore_a_selection() {
    assert_eq!(logical_line_edges("one", 3, 3), Some((true, true)));
    assert_eq!(logical_line_edges("one\ntwo", 0, 0), Some((true, false)));
    assert_eq!(logical_line_edges("one\ntwo", 4, 4), Some((false, true)));
    assert_eq!(logical_line_edges("one\ntwo", 2, 2), Some((true, false)));
    assert_eq!(logical_line_edges("one", 0, 2), None);
    assert_eq!(logical_line_edges("é", 1, 1), Some((true, true)));
}

#[test]
fn rewind_keeps_the_draft_above_the_prompt() {
    assert_eq!(compose_after_rewind("", "fix the parser"), "fix the parser");
    assert_eq!(compose_after_rewind("draft", ""), "draft");
    assert_eq!(
        compose_after_rewind("draft", "fix the parser"),
        "draft\n\nfix the parser"
    );
    assert_eq!(
        compose_after_rewind("draft\n", "fix the parser"),
        "draft\n\nfix the parser"
    );
    assert_eq!(
        compose_after_rewind("draft\n\n", "fix the parser"),
        "draft\n\nfix the parser"
    );
}

#[test]
fn rewind_drops_the_selected_user_message_and_everything_after_it() {
    let messages = [(true, "a"), (false, "b"), (true, "c"), (false, "d")];
    assert_eq!(rewind_keep_end(&messages, "c"), Some(2));
    assert_eq!(rewind_keep_end(&messages, "b"), None);
    assert_eq!(rewind_keep_end(&messages, "missing"), None);
}
