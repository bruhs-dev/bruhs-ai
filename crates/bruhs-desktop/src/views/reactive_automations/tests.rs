use super::{
    milliseconds, reactive_error, seconds, value, Editor, ReactiveAutomations, ReactiveSnapshot,
    ServerError,
};
use crate::theme;
use gpui::{AppContext as _, Entity, VisualTestContext};
use std::rc::Rc;
#[test]
fn native_interval_editor_round_trips_milliseconds_without_float_casts() {
    assert_eq!(milliseconds(&seconds(1250), false), Ok(1250));
    assert!(milliseconds("-1", false).is_err());
    assert!(milliseconds("0", false).is_err());
    assert_eq!(milliseconds("0", true), Ok(0));
}
#[test]
fn native_error_keeps_server_validation_instead_of_an_opaque_status() {
    let error = ServerError::Status {
        request: "POST /api/reactive/commands".into(),
        code: reqwest::StatusCode::BAD_REQUEST,
        body: r#"{"error":"Choose an existing working folder."}"#.into(),
    };
    assert_eq!(reactive_error(error), "Choose an existing working folder.");
}

#[gpui::test]
fn new_agent_editor_starts_paused_and_keeps_memory_independent_of_snapshots(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.loaded = true;
        panel.open_agent(None, window, cx);
        let Some(Editor::Agent(editor)) = &mut panel.editor else {
            panic!("agent editor");
        };
        assert!(!editor.agent.enabled);
        editor.memory.update(cx, |input, cx| {
            input.set_value("Bills need review before payment.", window, cx)
        });
        panel.snapshot = Some(ReactiveSnapshot::default());
        let Some(Editor::Agent(editor)) = &panel.editor else {
            panic!("agent editor");
        };
        assert_eq!(
            value(&editor.memory, cx),
            "Bills need review before payment."
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("reactive-Save agent").is_some());
}

/// One Space or Enter on a focused toggle flips it once, as a click
/// does: the keyboard's own click never runs the action a second time.
#[gpui::test]
fn a_key_press_on_a_toggle_flips_it_once(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.loaded = true;
        panel.open_agent(None, window, cx);
    });
    cx.run_until_parked();
    let enabled = |panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| match &panel.editor {
            Some(Editor::Agent(editor)) => editor.agent.enabled,
            _ => panic!("agent editor"),
        })
    };
    let toggle = cx
        .debug_bounds("reactive-Agent paused")
        .expect("the toggle");
    cx.simulate_click(toggle.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(enabled(&panel, cx), "a click flips it once");
    for key in ["space", "enter"] {
        let before = enabled(&panel, cx);
        let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        cx.run_until_parked();
        assert_ne!(enabled(&panel, cx), before, "{key} flips it once");
    }
}

#[gpui::test]
fn an_app_event_source_picks_its_topic_from_the_web_list(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.loaded = true;
        panel.open_source(None, window, cx);
        let Some(Editor::Source(editor)) = &mut panel.editor else {
            panic!("source editor");
        };
        editor.kind = "app_event";
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    for (_, label) in bruhs_models::reactive::APP_EVENT_TOPICS {
        assert!(
            cx.debug_bounds(Box::leak(format!("reactive-{label}").into_boxed_str()))
                .is_some(),
            "{label} is offered"
        );
    }
    let summary = cx.debug_bounds("reactive-Summary ready").expect("summary");
    cx.simulate_click(summary.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    panel.read_with(cx, |panel, cx| {
        let Some(Editor::Source(editor)) = &panel.editor else {
            panic!("source editor");
        };
        assert_eq!(value(&editor.value, cx), "meeting.summary");
    });
}

/// Ruling F18: an App or newer source opens read only with Save off, so
/// Save sends nothing and never turns it into another kind.
#[gpui::test]
fn app_and_newer_sources_open_read_only_and_never_save(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{EventSource, SourceKind};
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    let app = SourceKind::AppPoll {
        app: "github".into(),
        account: "v1-g".into(),
        query: bruhs_models::apps::AppQuery::GithubIssues { repo: "o/r".into() },
        poll_ms: 300_000,
    };
    for (kind, editor_kind) in [(app, "app_poll"), (SourceKind::Other, "other")] {
        let source = EventSource {
            id: "s".into(),
            name: "Watch".into(),
            enabled: true,
            kind,
        };
        panel.update_in(cx, |panel, window, cx| {
            panel.snapshot = Some(ReactiveSnapshot::default());
            panel.loaded = true;
            panel.open_source(Some(source.clone()), window, cx);
            let Some(Editor::Source(editor)) = &panel.editor else {
                panic!("source editor");
            };
            assert_eq!(editor.kind, editor_kind);
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let save = cx.debug_bounds("reactive-Save source").expect("save");
        cx.simulate_click(save.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        panel.update_in(cx, |panel, _, cx| {
            assert!(
                panel.sent_for_test().is_empty(),
                "{editor_kind} sent nothing"
            );
            // Even reached another way, Save builds no source.
            panel.save_editor(cx);
            assert!(
                panel.sent_for_test().is_empty(),
                "{editor_kind} built nothing"
            );
            let Some(Editor::Source(editor)) = &panel.editor else {
                panic!("source editor");
            };
            assert_eq!(editor.source, source);
        });
    }
}
