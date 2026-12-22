use super::*;
use crate::chat::Event;

const RUNS: &str = "```bruhs-choice\nTests\n## First\n1 failed\n## Second\nAll passed\n```";

#[test]
fn choice_content_is_literal_and_phone_and_recovery_keep_the_source() {
    let mut history = History::default();
    history.begin("Try it".into(), vec![]);
    let source = RUNS.replace(
        "1 failed",
        "![image](https://example.invalid/a.png)\n<script>read()</script>",
    );
    history.apply(Event::Text(source.clone()));
    let shown = history.snapshot(None).text();
    assert!(shown.contains("<script>read()</script>"));
    assert!(shown.contains("![image]"));
    assert!(history.pictures.borrow().is_empty());
    assert_eq!(history.actions().len(), 2);
    history.select_choice(1, 0, 1);
    history.finish(false, None);
    assert!(history.snapshot(None).text().contains("All passed"));
    assert!(history.pictures.borrow().is_empty());
    assert_eq!(history.phone_row(1, 4096).unwrap().text, source);
    let (export, widgets) = history.export(1, "thread").unwrap();
    assert_eq!(export, source);
    assert!(widgets.is_empty());
    let saved = history.checkpoint();
    assert_eq!(saved[1].content, source);
    let restored = History::recovered(saved, String::new());
    assert!(restored
        .snapshot(None)
        .text()
        .contains("<script>read()</script>"));
    assert_eq!(restored.actions()[0].name, "Tests, First, selected");
}

#[test]
fn choice_does_not_enable_other_rich_blocks_during_streaming() {
    let mut history = History::default();
    history.begin("Tools".into(), vec![]);
    let html = "```bruhs-html Counter\n<button>Count</button>\n```";
    history.apply(Event::Text(format!("{html}\n\n{RUNS}\n\n{RUNS}")));
    history.snapshot(None);
    assert_eq!(history.actions().len(), 4);
    let id = history.actions()[3].id();
    history.select_choice(1, 1, 1);
    history.finish(false, None);
    let text = history.snapshot(None).text();
    assert!(text.contains("All passed"));
    assert!(text.contains("1 failed"));
    assert!(history
        .actions()
        .iter()
        .any(|a| a.id() == id && a.name.ends_with(", selected")));
}

#[test]
fn choice_plain_followup_reuses_the_rendered_prefix_and_can_add_another_control() {
    let mut history = History::default();
    history.begin("Compare".into(), vec![]);
    history.apply(Event::Text("Summary".into()));
    history.snapshot(None);
    history.apply(Event::Text(format!("\n\n{RUNS}\n\nMore")));
    let first = history.snapshot(None).clone();
    let id = history.actions()[1].id();
    history.apply(Event::Text(" words".into()));
    let next = history.snapshot(None);
    assert_eq!(next.appended_since(&first), Some(first.byte_len()));
    assert!(next.text().ends_with("More words"));
    history.apply(Event::Text(format!("\n\n{RUNS}\n\nResults")));
    history.snapshot(None);
    assert_eq!(history.actions().len(), 4);
    assert_eq!(history.actions()[1].id(), id);
    history.select_choice(1, 0, 1);
    assert!(history.snapshot(None).text().ends_with("Results"));
    history.finish(false, None);
    let shown = history.snapshot(None).text();
    assert!(shown.contains("More words") && shown.contains("Results"));
    assert_eq!(shown.matches("All passed").count(), 1);
}

#[test]
fn choice_renders_the_same_however_the_provider_splits_the_text() {
    let second = RUNS.replace("Tests", "Build").replace("```", "~~~");
    let source =
        format!("Two checks\n\n{RUNS}\n\nMore words\n\nThen **this**\n\n{second}\n\nDone now");
    let shown = |size: usize| {
        let mut history = History::default();
        history.begin("Compare".into(), vec![]);
        let letters: Vec<char> = source.chars().collect();
        for part in letters.chunks(size) {
            history.apply(Event::Text(part.iter().collect()));
            history.snapshot(None);
        }
        let live = history.snapshot(None).text();
        let live_answer = live[live.find("Two checks").unwrap()..].to_owned();
        let names: Vec<_> = history.actions().iter().map(|a| a.name.clone()).collect();
        assert_eq!(names.len(), 4, "chunks of {size}");
        history.select_choice(1, 1, 1);
        history.finish(false, None);
        let finished = history.snapshot(None).text();
        assert!(finished.contains("1 failed") && finished.contains("All passed"));
        (live_answer, names)
    };
    let whole = shown(source.len());
    for size in 1..=24 {
        assert_eq!(shown(size), whole, "chunks of {size}");
    }
}

#[test]
fn choice_panel_padding_stays_clear_of_the_labels_and_what_follows() {
    for tail in ["", "\n\nMore"] {
        let mut history = History::default();
        history.begin("Compare".into(), vec![]);
        let source = RUNS.replace("1 failed", "1 failed\n2 passed");
        history.apply(Event::Text(format!("{source}{tail}")));
        let shown = history.snapshot(None);
        let (text, runs) = (shown.text(), shown.runs());
        let layout = |needle: &str| {
            let at = text.find(needle).unwrap();
            let run = runs.iter().find(|run| run.bytes.contains(&at));
            run.unwrap().paragraph.unwrap()
        };
        let (first, second) = (layout("1 failed"), layout("2 passed"));
        let Some(TextDecoration::Background { padding_y, .. }) = first.decoration else {
            panic!("the first line has the panel behind it");
        };
        assert!(first.before > padding_y);
        assert!(second.before == 0 && second.decoration == first.decoration);
        let end = text.find("2 passed").unwrap() + "2 passed\n".len();
        let gap = runs.iter().find(|run| run.bytes.start == end);
        let gap = gap.unwrap().paragraph.unwrap();
        assert!(gap.decoration.is_none() && gap.line_height > padding_y);
        assert!(text.contains("\u{a0}✓\u{a0}First\u{a0}   Second\n"));
    }
}
