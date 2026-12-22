use super::*;

const DRAFT: &str = "```bruhs-choice\nDraft 🍊\n## Diff\n− Tue\n+ Thu\n## Original\nLaunch Tuesday.\n## Revised\nLaunch Thursday.\n```";
const RUNS: &str = "```bruhs-choice\nTests\n## Baseline\n2 errors\n## Current\nAll passed\n```";

fn controls(ui: &Session<impl App>) -> Vec<(String, u64)> {
    let Control::Document { actions, text, .. } = &ui.node("reply").unwrap().control else {
        panic!("missing transcript")
    };
    let units: Vec<_> = text.text().encode_utf16().collect();
    actions
        .iter()
        .filter(|action| action.name.starts_with("Draft 🍊,") || action.name.starts_with("Tests,"))
        .map(|action| {
            let caption = String::from_utf16(&units[action.utf16.clone()]).unwrap();
            assert!(caption.contains(action.name.split(", ").nth(1).unwrap()));
            assert_eq!(caption.contains('✓'), action.name.ends_with(", selected"));
            (action.name.clone(), action.id())
        })
        .collect()
}

#[test]
fn choice_stays_interactive_through_activity_resize_and_completion() {
    let (mut model, log) = test_model(None);
    model.compact_detail = true;
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "What changed?");
    deliver(&mut ui, &log, Event::Text("📎 **Launch date**".into()));
    let original = reply(&ui);
    deliver(
        &mut ui,
        &log,
        Event::Text(format!("\n\n{}", &DRAFT[..DRAFT.len() - 1])),
    );
    assert!(controls(&ui).is_empty());
    deliver(&mut ui, &log, Event::Text("`\n".into()));
    let initial = controls(&ui);
    assert_eq!(initial.len(), 3);
    assert_eq!(initial[0].0, "Draft 🍊, Diff, selected");
    assert!(shown(&ui).contains("− Tue\n+ Thu"));
    assert!(!shown(&ui).contains("Launch Tuesday."));
    assert!(status(&ui).is_some());
    ui.take_focus();
    assert!(ui.input("reply", Input::Open(initial[1].1)));
    assert_eq!(ui.take_focus(), None);
    assert!(shown(&ui).contains("Launch Tuesday."));
    assert!(!shown(&ui).contains("− Tue"));
    let selected = controls(&ui);
    assert_eq!(
        selected[1],
        ("Draft 🍊, Original, selected".into(), initial[1].1)
    );
    ui.resize(390., 780.);
    for event in [
        Event::Thinking("Reviewing".into()),
        tool("1", "date"),
        Event::Text("\nThat's **two days** later.".into()),
        Event::Done,
    ] {
        deliver(&mut ui, &log, event);
        assert_eq!(controls(&ui), selected);
        assert!(shown(&ui).contains("Launch Tuesday."));
        assert!(reply(&ui).same_document(&original));
    }
    assert!(shown(&ui).contains("two days later."));
    assert!(ui.input("reply", Input::Open(initial[2].1)));
    assert!(shown(&ui).contains("Launch Thursday."));
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn choice_multiple_blocks_and_later_turns_have_independent_selections() {
    let (mut ui, log) = window();
    send(&mut ui, "Compare");
    deliver(&mut ui, &log, Event::Text(format!("{DRAFT}\n\n{RUNS}")));
    let first = controls(&ui);
    assert!(ui.input("reply", Input::Open(first[4].1)));
    assert!(shown(&ui).contains("All passed"));
    assert!(shown(&ui).contains("− Tue"));
    deliver(&mut ui, &log, Event::Done);
    send(&mut ui, "Again");
    log.borrow()[1].borrow_mut().send(Event::Text(RUNS.into()));
    ui.poll_local(|| {});
    let all = controls(&ui);
    assert_eq!(all.len(), 7);
    assert_ne!(first[4].1, all[6].1);
    assert!(shown(&ui).contains("All passed"));
    assert!(shown(&ui).contains("2 errors"));
    assert!(ui.input("reply", Input::Open(all[6].1)));
    assert_eq!(shown(&ui).matches("All passed").count(), 2);
    assert_eq!(log.borrow().len(), 2);
}
