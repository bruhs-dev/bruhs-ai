use super::*;
use peel::{Guide, Paragraph};

#[test]
fn guide_lines_join_group_members_and_opened_thinking_without_entering_the_text() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, Event::Thinking("First.\nSecond.".into()));
    deliver(&mut ui, &log, Event::Text("Answer".into()));
    deliver(&mut ui, &log, tool("one", "ls"));
    let single = reply(&ui);
    assert!(single
        .runs()
        .iter()
        .all(|run| run.paragraph.is_none_or(|p| p.guides == [None, None])));
    deliver(&mut ui, &log, tool("two", "pwd"));
    let text = reply(&ui);
    let line = |text: &TextSnapshot, label: &str| -> (Paragraph, Option<Guide>) {
        let paragraph = paragraph_at(text, label).unwrap();
        (paragraph, paragraph.guides[0])
    };
    assert_eq!(line(&text, "Ran 2 commands").1, None);
    let (group, _) = line(&text, "Ran 2 commands");
    let (member, first) = line(&text, "Running ls");
    let (_, last) = line(&text, "Running pwd");
    let (first, last) = (first.unwrap(), last.unwrap());
    assert_eq!((first.inset, last.inset), (12, 12));
    assert_eq!((first.above, first.below), (3, member.after));
    assert_eq!((last.above, last.below), (3, 3));
    assert!(first.inset > 0 && first.inset < member.inset && group.inset < member.inset);
    assert_eq!(group.end_inset + 2, member.end_inset);

    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("missing transcript")
    };
    let thought = actions
        .iter()
        .find(|action| action.name.starts_with("Thought process"))
        .expect("thinking action")
        .action
        .clone();
    ui.dispatch(thought);
    let open = reply(&ui);
    let (body, guide) = line(&open, "First.");
    let (end, tail) = line(&open, "Second.");
    let (guide, tail) = (guide.unwrap(), tail.unwrap());
    assert_eq!((guide.inset, guide.above, guide.below), (28, 0, 0));
    assert_eq!((tail.inset, tail.above, tail.below), (28, 0, 0));
    assert_eq!((body.after, end.after), (0, 6));
    assert!(open
        .text()
        .contains("Thought process\nFirst.\nSecond.\nAnswer\nRan 2 commands"));
}

#[cfg(target_os = "macos")]
#[test]
fn opened_tool_output_sits_in_one_bordered_card_with_its_command_on_top() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, tool("one", "ls"));
    deliver(
        &mut ui,
        &log,
        Event::Output {
            id: "one".into(),
            text: "First file\n\nLast file\n".into(),
            error: false,
        },
    );
    deliver(&mut ui, &log, Event::Text("Answer".into()));
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("missing transcript")
    };
    let row = actions
        .iter()
        .find(|action| action.name == "Ran ls, expand activity")
        .expect("tool action")
        .action
        .clone();
    ui.dispatch(row);
    let open = reply(&ui);
    let line = |label| paragraph_at(&open, label).unwrap();
    let (title, body, row) = (line("$ ls"), line("First file"), line("Ran ls"));
    assert!(
        matches!(
            body.decoration,
            Some(peel::TextDecoration::Background {
                border: Some(_),
                ..
            })
        ),
        "opened output has no card"
    );
    assert!(title.decoration == body.decoration && line("Last file").decoration == body.decoration);
    assert!(title.inset == body.inset && body.inset > row.inset);
    assert!(title.before > 0 && body.before == 0 && line("Last file").after > body.after);
    assert!(
        open.text()
            .contains("Ran ls\n$ ls\n\nFirst file\n\nLast file"),
        "{}",
        open.text()
    );
}

fn opened(name: &str, input: serde_json::Value, output: &str, row: &str) -> TextSnapshot {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    let call = ToolCall {
        id: "one".into(),
        tool: name.into(),
        input,
        text_offset: None,
        output: None,
        is_error: false,
    };
    deliver(&mut ui, &log, Event::Tool(call));
    let result = Event::Output {
        id: "one".into(),
        text: output.into(),
        error: false,
    };
    deliver(&mut ui, &log, result);
    deliver(&mut ui, &log, Event::Text("Answer".into()));
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("missing transcript")
    };
    let toggle = actions
        .iter()
        .find(|action| action.name == format!("{row}, expand activity"))
        .unwrap_or_else(|| panic!("missing {row}"))
        .action
        .clone();
    ui.dispatch(toggle);
    reply(&ui)
}

#[test]
fn an_opened_edit_shows_its_changed_lines_in_one_card() {
    let input = serde_json::json!({
        "file_path": "src/fruit.rs",
        "old_string": "let a = 1;\nlet b = 2;",
        "new_string": "let a = 1;\nlet b = 3;",
    });
    let open = opened("Edit", input, "File updated.", "Edited src/fruit.rs");
    assert!(
        open.text()
            .contains("src/fruit.rs  +1 -1\n\n  let a = 1;\n- let b = 2;\n+ let b = 3;"),
        "opened edit has no diff: {:?}",
        open.text()
    );
    let line = |label| paragraph_at(&open, label).unwrap();
    let card = line("- let b = 2;");
    assert!(card.decoration.is_some());
    for label in ["  let a = 1;", "+ let b = 3;"] {
        assert!(line(label).decoration == card.decoration);
        assert!(line(label).first_line_inset < Some(line(label).inset));
    }
}

#[test]
fn an_opened_question_boxes_only_its_answer() {
    let input = serde_json::json!({"question": "Which fruit?", "options": ["Pear", "Plum"]});
    let open = opened("AskUserQuestion", input, "Plum", "Asked a question");
    assert!(
        open.text()
            .contains("Which fruit?\nPear\nPlum\nAnswer\nPlum"),
        "opened question has no layout: {:?}",
        open.text()
    );
    let line = |label| paragraph_at(&open, label).unwrap();
    assert!(line("Which fruit?").decoration.is_none() && line("Pear").decoration.is_none());
    assert!(line("Answer\nPlum").decoration.is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn working_labels_keep_the_desktops_own_line_inside_their_row() {
    let (mut ui, _log) = window();
    send(&mut ui, "Question");
    let bounds = |key| ui.node(key).unwrap().bounds;
    let (thinking, status) = (bounds("working-thinking"), bounds("working-status"));
    assert_eq!(
        (thinking.height, status.height),
        (19.5, 19.5),
        "a taller line rounds the text one pixel lower"
    );
    assert_eq!(status.y - thinking.y, 24.);
    let fraction = |y: f64| (y * 2.).fract();
    assert_eq!((fraction(thinking.y), fraction(status.y)), (0., 0.));
}
