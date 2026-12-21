use super::*;

fn fixture() -> Session<Gallery> {
    Session::new(Gallery::default(), f64::from(WIDTH), f64::from(HEIGHT))
}

#[test]
fn gallery_reload_restores_unicode_draft_focus_and_reading_position_without_actions() {
    let mut ui = fixture();
    assert!(ui.input("add", Input::Activate));
    assert!(ui.input("review-mode", Input::Activate));
    assert!(ui.input("composer", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    ui.set_focus(Some("draft"));
    let text = " Keep this 🍊\nこんにちは  ";
    assert!(ui.input("draft", Input::Edit(text.into())));
    assert!(ui.scroll_at(140., 240., 280.));
    let saved = ui.model().state.encode(ui.focused());
    let mut next = Session::new(
        Gallery {
            state: State::decode(&saved).expect("snapshot"),
            ..Default::default()
        },
        f64::from(WIDTH),
        f64::from(HEIGHT),
    );
    assert_eq!(next.take_focus(), Some("draft"));
    assert_eq!(next.model().state.draft, text);
    assert_eq!(next.model().state.count, 1);
    assert_eq!(next.model().state.selected, 1);
    assert_eq!(next.model().state.offset, 280.);
    assert_eq!(
        ui.node("r08").expect("row").bounds,
        next.node("r08").expect("restored row").bounds
    );
}

#[test]
fn gallery_rejects_bad_snapshots_and_incomplete_styles() {
    for data in [
        "v2 false 0 0 0 - ",
        "v1 true NaN 0 2 - ",
        "v1 true 0 4 2 - ",
        "v1 false 0 1 2 - ff",
    ] {
        assert!(State::decode(data).is_none());
    }
    assert!(Style::parse("style 000000").is_none());
    assert_eq!(
        State::decode(&State::default().encode(None)),
        Some(State::default())
    );
}

#[test]
fn gallery_style_updates_relayout_the_same_tree_without_resetting_the_model() {
    let mut ui = fixture();
    assert!(ui.input("add", Input::Activate));
    ui.set_focus(Some("add"));
    let before = ui.node("add").expect("button").bounds;
    let mut style = ui.model().style;
    style.height += 4;
    style.size += 1;
    style.palette.accent[4] = 0x123456;
    ui.dispatch(Action::Style(style));
    assert_eq!(ui.focused(), Some("add"));
    assert_eq!(ui.model().state.count, 1);
    assert_eq!(ui.model().theme().expect("theme").body.size, style.size);
    assert_eq!(
        ui.node("add").expect("button").bounds.height,
        before.height + 4.
    );
    assert!(ui
        .backgrounds()
        .iter()
        .any(|b| b.color == Rgb::from_hex(0x123456)));
}

#[test]
fn live_layout_reorders_and_hides_sections_without_losing_state() {
    let mut ui = fixture();
    let old = ui.node("add").unwrap().bounds;
    assert!(ui.input("add", Input::Activate));
    let layout = design::Design::parse("layout Gallery\tChanged\t16\t10\ttrue\tfalse").unwrap();
    ui.dispatch(Action::Layout(layout));
    assert_eq!(ui.node("actions").unwrap().control.name(), "Changed");
    assert!(ui.node("add").unwrap().bounds.y > old.y);
    assert!(ui.node("keys").is_none());
    assert_eq!(ui.model().state.count, 1);
    assert!(design::Design::parse("layout X\tY\t90\t0\ttrue\tfalse").is_none());
}

#[test]
fn inspection_steps_through_the_control_geometry() {
    let mut ui = Session::new(
        Gallery {
            inspector: Some(inspect::Inspector::default()),
            ..Gallery::default()
        },
        760.,
        654.,
    );
    let info = |ui: &Session<Gallery>| ui.node("inspect-info").unwrap().control.name().to_owned();
    assert!(info(&ui).contains("title"));
    assert!(ui.input("inspect-next", Input::Activate));
    assert!(info(&ui).contains("controls"));
    assert!(ui.input("inspect-prev", Input::Activate));
    assert!(info(&ui).contains("title"));
}

#[test]
fn compiled_logic_changes_behavior_without_replacing_the_session() {
    let mut ui = fixture();
    assert!(ui.input("add", Input::Activate));
    ui.set_focus(Some("add"));
    let rules = rules::Rules::parse("rules-v1 4 2 8 2 0 6 1 0 99").unwrap();
    ui.dispatch(Action::Rules(rules));
    assert_eq!(ui.model().state.count, 1);
    assert_eq!(ui.focused(), Some("add"));
    assert_eq!(ui.node("add").unwrap().control.name(), "Add 4");
    assert!(ui.input("add", Input::Activate));
    assert_eq!(ui.model().state.count, 5);
    assert!(ui.input("soft", Input::Activate));
    assert_eq!(ui.model().state.count, 8);
    assert!(!ui.node("add").unwrap().control.is_enabled());
    assert!(ui.input("reset", Input::Activate));
    assert_eq!(ui.model().state.count, 2);
    assert!(ui.input("review-mode", Input::Activate));
    assert!(ui.input("add", Input::Activate));
    assert_eq!(ui.model().state.count, 4);
    for bad in [
        "rules-v1 4 2 8",
        "rules-v1 0 0 8 1 0 5 1 0 1",
        "rules-v1 1 9 8 1 0 5 1 0 1",
    ] {
        assert!(rules::Rules::parse(bad).is_none());
    }
}

fn worker_frame(worker: u64, revision: u64, status: &str) -> Action {
    let text = format!(
        "frame {worker} {revision} parts-v1\t0\ttrue\t144\t{status}\tDraft\tReview\tPublished\tStage\tOpen\tNew history\tEdit\tErase\tPrimary\tReset\ttrue\tStart over"
    );
    Action::Frame(Box::new(hot::Frame::parse(&text).unwrap()))
}

#[test]
fn component_swap_rebinds_actions_and_rejects_late_frames() {
    let mut ui = fixture();
    ui.dispatch(Action::Load(1));
    assert!(ui.input("add", Input::Activate));
    ui.set_focus(Some("add"));
    ui.dispatch(worker_frame(1, 0, "stale"));
    assert_eq!(ui.node("count").unwrap().control.name(), "Count   1");
    ui.dispatch(worker_frame(1, 1, "One"));
    assert_eq!(ui.focused(), Some("add"));
    assert_eq!(ui.node("count").unwrap().control.name(), "One");
    assert!(ui.node("count").unwrap().bounds.y < ui.node("add").unwrap().bounds.y);
    assert!(ui.node("soft").is_none());
    assert_eq!(ui.node("add").unwrap().control.name(), "Start over");
    assert!(ui.input("add", Input::Activate));
    assert_eq!(ui.model().state.count, 0);
    ui.dispatch(Action::Load(2));
    ui.dispatch(worker_frame(2, 2, "New"));
    ui.dispatch(worker_frame(1, 2, "Retired worker"));
    assert_eq!(ui.node("count").unwrap().control.name(), "New");
}

#[test]
fn component_failure_keeps_the_last_working_view_and_editor_state() {
    let mut ui = fixture();
    assert!(ui.input("composer", Input::Activate));
    assert!(ui.input("draft", Input::Edit("Review 🍊".into())));
    ui.set_focus(Some("draft"));
    assert!(ui.scroll_at(140., 240., 280.));
    let saved = ui.model().state.encode(ui.focused());
    ui.dispatch(Action::Load(1));
    ui.dispatch(worker_frame(1, 0, "Current"));
    ui.dispatch(Action::Load(2));
    ui.dispatch(Action::Frame(Box::new(
        hot::Frame::parse("frame 2 0 invalid").unwrap(),
    )));
    assert_eq!(ui.node("history").unwrap().control.name(), "New history");
    assert_eq!(ui.node("clear").unwrap().control.name(), "Erase");
    assert_eq!(ui.node("clear").unwrap().bounds.width, 144.);
    assert_eq!(ui.model().state.encode(ui.focused()), saved);
}

#[test]
fn component_protocol_rejects_unknown_actions_duplicate_keys_and_oversize_fields() {
    let view = "parts-v1\t0\ttrue\t144\tOne\tDraft\tReview\tPublished\tStage\tOpen\tHistory\tEdit\tErase\tPrimary\tCount\ttrue\tIncrement";
    assert!(parts::Parts::parse(view).is_some());
    for bad in [
        view.replace("Count", "Exit"),
        format!("{view}\tPrimary\tReset\ttrue\tAgain"),
        view.replace("144", "500"),
        view.replace("Erase", &"a".repeat(97)),
        view.replace("History", "A\nB"),
        view.replace("parts-v1", "parts-v2"),
    ] {
        assert!(parts::Parts::parse(&bad).is_none());
    }
}

#[test]
fn component_worker_failure_on_new_input_resumes_native_rendering() {
    let mut ui = fixture();
    ui.dispatch(Action::Load(1));
    ui.dispatch(worker_frame(1, 0, "Updated"));
    assert!(ui.input("review-mode", Input::Activate));
    ui.dispatch(Action::Frame(Box::new(
        hot::Frame::parse("frame 1 1 invalid").unwrap(),
    )));
    assert_eq!(ui.model().state.selected, 1);
    assert!(ui.input("add", Input::Activate));
    assert_eq!(ui.node("count").unwrap().control.name(), "Count   1");
}
