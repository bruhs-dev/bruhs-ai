#[path = "../examples/picker/model.rs"]
mod model;
use model::Picker;
use peel::*;

fn picker() -> Session<Picker> {
    Session::new(Picker::sample(), 540., 570.)
}

fn search(ui: &mut Session<Picker>, query: &str) -> Request<model::Action> {
    assert!(ui.input("query", Input::Edit(query.into())));
    ui.take_requests().pop().expect("search started")
}

#[test]
fn picker_back_restores_selected_item() {
    let mut ui = picker();
    let result = search(&mut ui, "999").run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.find(Role::Label, "19 conversations").is_some());
    ui.input("query", Input::Down);
    ui.input("query", Input::Activate);
    assert!(ui.node("title").unwrap().control.name().ends_with("#01999"));
    assert_eq!(ui.take_focus(), Some("back"));
    ui.input("back", Input::Activate);
    assert_eq!(ui.take_focus(), Some("query"));
    assert_eq!(ui.node("results").unwrap().selected, Some(1998));
}

#[test]
fn picker_stale_completions_never_overwrite_new_results() {
    let mut ui = picker();
    let old = search(&mut ui, "design").run().unwrap();
    let fresh = search(&mut ui, "#10000").run().unwrap();
    assert!(ui.complete(fresh));
    assert!(ui.find(Role::Label, "1 conversation").is_some());
    assert!(!ui.complete(old));
    assert_eq!(ui.node("results").unwrap().selected, Some(9999));
    let previous = search(&mut ui, "design").run().unwrap();
    ui.input("query", Input::Cancel);
    assert!(!ui.complete(previous));
    assert!(ui.find(Role::Label, "10000 conversations").is_some());
}

#[test]
fn picker_request_is_scoped_to_its_session() {
    let mut ui = picker();
    let pending = search(&mut ui, "a");
    let old = search(&mut ui, "b").run().unwrap();
    assert!(pending.run().is_none());
    let mut other = picker();
    let new = search(&mut other, "c");
    assert!(!other.complete(old));
    drop(other);
    assert!(new.run().is_none());
}

#[test]
fn picker_reorder_preserves_identity_without_rebuilding_on_arrows() {
    let mut ui = picker();
    let before = ui.revision();
    for _ in 0..4096 {
        assert!(ui.input("query", Input::Down));
    }
    assert_eq!(ui.revision(), before);
    ui.input("reverse", Input::Activate);
    assert_eq!(ui.node("results").unwrap().selected, Some(4096));
    ui.input("query", Input::Down);
    assert_eq!(ui.node("results").unwrap().selected, Some(4095));
    ui.input("results", Input::Open(9999));
    assert!(ui.node("title").unwrap().control.name().ends_with("#10000"));
}

#[test]
fn picker_disabled_and_empty_controls_do_not_dispatch() {
    let mut ui = picker();
    assert!(!ui.input("clear", Input::Activate));
    let result = search(&mut ui, "no matches here").run().unwrap();
    assert!(!ui.input("reverse", Input::Activate));
    assert!(ui.complete(result));
    assert!(!ui.input("results", Input::Open(0)));
    assert!(!ui.input("query", Input::Activate));
    assert!(ui
        .node("count")
        .unwrap()
        .control
        .name()
        .starts_with("No matches"));
}

#[test]
fn picker_layout_fills_remaining_space_at_compact_size() {
    let mut ui = picker();
    ui.resize(340., 250.);
    for a in ui.nodes() {
        let r = a.bounds;
        assert!(r.width > 0. && r.height > 0. && r.x + r.width <= 340. && r.y + r.height <= 250.);
        for b in ui.nodes().iter().filter(|b| b.key != a.key) {
            assert!(!b.bounds.contains(r.x, r.y));
        }
    }
    let first = ui.node("results").unwrap().bounds;
    ui.resize(340., 500.);
    assert_eq!(
        ui.node("results").unwrap().bounds.height,
        first.height + 250.
    );
}

#[test]
fn picker_stream_is_scoped_to_the_open_thread_and_preserves_drafts() {
    let mut ui = picker();
    let draft = "hello 🦀";
    ui.input("results", Input::Open(0));
    ui.input("draft", Input::Edit(draft.into()));
    ui.input("stream", Input::Activate);
    let first = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(first));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    ui.input("draft", Input::Cancel);
    ui.input("results", Input::Open(1));
    assert!(!ui.complete(late));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Field {value, ..} if value.is_empty())
    );
    ui.input("back", Input::Activate);
    ui.input("results", Input::Open(0));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Field {value, ..} if value == draft)
    );
    assert!(matches!(&ui.node("transcript").unwrap().control,
        Control::Document{text, ..} if text.text().matches('🍊').count() == 1));
}
