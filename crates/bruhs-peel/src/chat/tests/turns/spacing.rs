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
