use super::*;
use peel::{Guide, Paragraph};

#[test]
fn live_rows_clear_the_answer_and_status_by_the_same_gaps_as_the_reference() {
    let (mut ui, log) = window();
    let row = |ui: &Session<_>, label: &str| {
        paragraph_at(&reply(ui), label).unwrap_or_else(|| panic!("missing {label}"))
    };
    let footer = |ui: &Session<_>| {
        let Control::Document { footer_height, .. } = &ui.node("reply").unwrap().control else {
            panic!("missing transcript")
        };
        *footer_height
    };
    send(&mut ui, "Question");
    assert_eq!(footer(&ui), 58, "pending");
    deliver(&mut ui, &log, Event::Thinking("First.\nSecond.".into()));
    assert_eq!(row(&ui, "Thinking").after, 7);
    deliver(&mut ui, &log, Event::Text("Beginning 🍊".into()));
    assert_eq!(row(&ui, "Thought process").after, 9, "answer padding");
    assert_eq!(footer(&ui), 42, "status after prose");
    deliver(&mut ui, &log, tool("one", "ls"));
    assert_eq!(row(&ui, "Running ls").before, 11, "tool after prose");
    assert_eq!(footer(&ui), 45, "status after a tool");
    deliver(
        &mut ui,
        &log,
        Event::Text("\n\n```rust\nlet fruit = 7;".into()),
    );
    assert_eq!(row(&ui, "Running ls").before, 22, "tool after a code panel");
    deliver(&mut ui, &log, tool("two", "pwd"));
    assert_eq!(footer(&ui), 45, "status after grouped tools");
    assert_eq!(row(&ui, "Ran 2 commands").before, 22);
    assert_eq!(row(&ui, "Ran 2 commands").after, 5);
    let pitch = |label: &str| {
        let row = row(&ui, label);
        (row.before, row.line_height, row.after)
    };
    assert_eq!(pitch("Running ls"), (3, 24, 4));
    assert_eq!(pitch("Running pwd"), (3, 24, 11));
    deliver(&mut ui, &log, Event::Text("\n```\n\nDone.".into()));
    assert_eq!(row(&ui, "Ran 2 commands").before, 11);
    assert!(reply(&ui)
        .text()
        .ends_with("\nDone.\nRan 2 commands\nRunning ls\nRunning pwd"));
    deliver(&mut ui, &log, Event::Done);
    assert_eq!(footer(&ui), 0);
    assert_eq!(
        row(&ui, "Ran 2 commands").after,
        13,
        "answer after closed work"
    );
}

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
