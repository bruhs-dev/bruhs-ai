use super::*;

#[test]
fn dock_local_usage_drops_stale_periods_and_retries_without_rereading_on_sort() {
    use bruhs_models::agent_extensions::{UsageDashboardReport, UsageTotal};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let mut model = Sidebar::fixture();
    let attempts = AtomicUsize::new(0);
    model.dock.usage.load = Some(Arc::new(move |request| {
        let days = request.period.days.unwrap();
        if days == 7 && attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err("locked".into());
        }
        let mut data = UsageDashboardReport::default();
        data.report.by_model.insert(
            format!("model-{days}"),
            UsageTotal {
                turns: 2,
                input: 500,
                output: 42,
                ..Default::default()
            },
        );
        data.local_unpriced_models.insert("other".into());
        data.notices.push("Partial history".into());
        Ok(data)
    }));
    let mut ui = Session::new(model, 390., 720.);
    assert!(ui.input("usage", Input::Activate));
    assert!(ui.node("usage-loading").is_some());
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("usage-week", Input::Activate));
    assert!(!ui.complete(stale));
    let failure = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(failure));
    assert!(ui.node("usage-error").is_some());
    assert!(ui.input("usage-refresh", Input::Activate));
    let data = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(data));
    let read = |ui: &Session<Sidebar>| match &ui.node("usage-body").unwrap().control {
        Control::Document { text, .. } => text.text(),
        _ => panic!("usage document"),
    };
    let text = read(&ui);
    for fragment in ["model-7", "542 tokens", "Partial history", "other"] {
        assert!(text.contains(fragment), "{text}");
    }
    assert!(ui.input("usage-cost", Input::Activate));
    assert_ne!(read(&ui), text);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("usage-quarter", Input::Activate));
    let closing = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("usage-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("usage"));
    assert!(!ui.complete(closing));
}

#[test]
fn dock_keyboard_switch_and_settings_keep_the_current_draft() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    ui.input("draft", Input::Edit("keep 🍊".into()));
    let current = ui.model().current.clone();
    let buttons = if cfg!(target_os = "macos") {
        [
            ("apps", 8., 159.),
            ("usage", 173., 32.),
            ("settings", 207., 32.),
        ]
    } else {
        [
            ("apps", 8., 71.),
            ("usage", 85., 68.),
            ("settings", 155., 84.),
        ]
    };
    for (key, x, width) in buttons {
        let frame = ui
            .node(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .bounds;
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (x, 860., width, 32.)
        );
    }
    assert!(ui.input("apps", Input::Activate));
    assert_eq!(ui.take_focus(), Some("apps-list"));
    assert!(ui.input("apps-list", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("apps"));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Down));
    assert!(ui.input("apps-list", Input::Activate));
    assert!(ui.node("draft").is_none());
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.node("task-title").is_some());
    assert!(ui.input("task-title", Input::Edit("Review 🍊".into())));
    assert!(ui.input("task-title", Input::Activate));
    assert!(ui.input("task-list", Input::Check(0, true)));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Up));
    assert!(ui.input("apps-list", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    let width = ui.node("draft").unwrap().bounds.width;
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("width-full", Input::Activate));
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("draft").unwrap().bounds.width > width);
    assert_eq!(ui.model().current, current);
    assert_eq!(ui.model().threads[&current].draft, "keep 🍊");
}
