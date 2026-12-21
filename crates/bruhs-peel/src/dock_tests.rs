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

#[test]
fn dispatch_composer_and_task_keys_leave_editors_and_overlays_alone() {
    let mut ui = Session::new(Sidebar::fixture(), 1100., 750.);
    assert!(ui.input("draft", Input::Edit("keep this draft".into())));
    assert!(!ui.character('/', Some("draft")));
    assert!(!ui.character('/', Some("filter")));
    assert!(!ui.character('c', Some("threads")));
    assert!(
        ui.character('/', Some("threads")),
        "Slash did not focus the chat composer"
    );
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("apps", Input::Activate));
    assert!(!ui.character('/', Some("apps-list")));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(!ui.character('/', Some("task-new")));
    assert!(
        ui.character('c', Some("task-new")),
        "Task creation shortcut did not open the task form"
    );
    assert_eq!(ui.take_focus(), Some("task-title"));
    assert!(ui.input("task-title", Input::Edit("crop".into())));
    assert!(!ui.character('c', Some("task-title")));
    assert!(!ui.character('c', None));
    assert!(!ui.shortcut(Shortcut::character('[', false, false), Some("task-title")));
    assert!(ui.node("task-title").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "keep this draft"
    );
}

#[test]
fn dispatch_navigation_replays_visited_pages_and_discards_abandoned_forward_history() {
    let mut ui = Session::new(Sidebar::fixture(), 1100., 750.);
    let back = Shortcut::character('[', false, false);
    let forward = Shortcut::character(']', false, false);
    assert!(!ui.shortcut(back, Some("draft")));
    assert!(!ui.shortcut(forward, Some("draft")));
    assert!(ui.input("draft", Input::Edit("keep this draft".into())));
    for id in [1, 2] {
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(id)));
    }
    assert!(
        ui.shortcut(back, Some("agenda-new")),
        "Back did not revisit Tasks"
    );
    assert_eq!(ui.take_focus(), Some("task-new"));
    assert!(ui.shortcut(back, None));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(!ui.shortcut(back, None));
    assert!(ui.shortcut(forward, Some("draft")));
    assert_eq!(ui.take_focus(), Some("task-new"));
    assert!(ui.shortcut(forward, None));
    assert_eq!(ui.take_focus(), Some("agenda-new"));
    assert!(!ui.shortcut(forward, None));
    assert!(ui.shortcut(back, None));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(0)));
    assert!(!ui.shortcut(forward, Some("draft")));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "keep this draft"
    );
}

#[test]
fn dispatch_custom_dismiss_respects_the_top_dialog_and_key_recorder() {
    use bruhs_models::logic::keybindings::default_keybindings;
    let mut model = Sidebar::fixture();
    let mut rules = default_keybindings();
    rules
        .iter_mut()
        .find(|row| row.command == "dialog.dismiss")
        .unwrap()
        .key = "mod+r".into();
    model.keybindings = dock::keyboard::Shortcuts::custom(rules);
    let mut ui = Session::new(model, 1100., 750.);
    let dismiss = Shortcut::character('r', false, false);
    assert!(!ui.shortcut(dismiss, Some("draft")));
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(
        ui.shortcut(dismiss, Some("keyboard-key")),
        "Custom dismiss did not close the shortcut editor"
    );
    assert!(ui.node("keyboard-key").is_none());
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(ui.input("keyboard-record", Input::Activate));
    assert!(ui.shortcut(dismiss, Some("keyboard-record")));
    assert!(ui.node("keyboard-key").is_some());
    assert!(ui.dismiss_dialog());
    assert!(ui.shortcut(dismiss, Some("keyboard-search")));
    assert_eq!(ui.take_focus(), Some("settings"));
}

#[test]
fn dispatch_usage_keys_follow_the_visible_overlay_and_pause_in_provider_selection() {
    let mut model = Sidebar::fixture();
    model.dock.usage.load = Some(std::sync::Arc::new(|_| Ok(Default::default())));
    let mut ui = Session::new(model, 1100., 750.);
    assert!(ui.input("usage", Input::Activate));
    assert!(
        ui.character('c', Some("usage-close")),
        "C did not switch the Usage dialog to Cost"
    );
    assert!(!ui.input("usage-cost", Input::Activate));
    assert!(ui.character('t', Some("usage-close")));
    assert!(!ui.input("usage-tokens", Input::Activate));
    for (digit, key) in [
        ('1', "usage-day"),
        ('2', "usage-week"),
        ('3', "usage-month"),
        ('4', "usage-quarter"),
    ] {
        assert!(ui.shortcut(Shortcut::character(digit, true, false), Some("usage-close")));
        assert!(!ui.input(key, Input::Activate));
    }
    assert!(ui.shortcut(Shortcut::character('!', true, false), Some("usage-close")));
    assert!(!ui.input("usage-day", Input::Activate));
    assert!(ui.input("usage-providers", Input::Activate));
    assert!(!ui.character('c', Some("usage-provider-list")));
    assert!(!ui.shortcut(
        Shortcut::character('3', true, false),
        Some("usage-provider-list")
    ));
    assert!(ui.dismiss_dialog());
    assert!(!ui.input("usage-day", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(!ui.character('t', Some("threads")));
}

#[test]
fn dispatch_custom_plain_keys_obey_context_and_precedence() {
    use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
    let mut model = Sidebar::fixture();
    let mut bindings = default_keybindings();
    bindings
        .iter_mut()
        .find(|row| row.command == "composer.focus")
        .unwrap()
        .key = "f".into();
    bindings.push(Keybinding {
        key: "f".into(),
        command: "task.new".into(),
        when: Some("composerDraft && !editableFocus".into()),
    });
    model.keybindings = dock::keyboard::Shortcuts::custom(bindings);
    let mut ui = Session::new(model, 1100., 750.);
    assert!(!ui.character('/', Some("threads")));
    assert!(ui.character('f', Some("threads")));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    assert!(!ui.character('f', Some("threads")));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.character('f', Some("task-new")));
    assert_eq!(ui.take_focus(), Some("task-title"));
}

#[test]
fn dock_usage_keeps_a_readable_report_during_refresh_and_after_failure() {
    use bruhs_models::agent_extensions::UsageDashboardReport;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let mut model = Sidebar::fixture();
    let first = AtomicBool::new(true);
    model.dock.usage.load = Some(Arc::new(move |_| {
        if first.swap(false, Ordering::SeqCst) {
            Ok(UsageDashboardReport::default())
        } else {
            Err("Disconnected".into())
        }
    }));
    let mut ui = Session::new(model, 780., 660.);
    assert!(ui.input("usage", Input::Activate));
    let first = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(first));
    assert!(ui.node("usage-body").is_some());
    assert!(ui.input("usage-refresh", Input::Activate));
    assert!(
        ui.node("usage-body").is_some(),
        "refresh discarded the previous usage report"
    );
    assert!(!ui.input("usage-refresh", Input::Activate));
    let refresh = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(refresh));
    assert!(ui.node("usage-error").is_some());
    assert!(ui.node("usage-body").is_some());
    assert!(ui.input("usage-week", Input::Activate));
    assert!(ui.node("usage-body").is_none());
}

#[test]
fn dock_usage_model_breakdown_preserves_unpriced_and_cached_tokens() {
    use bruhs_models::agent_extensions::{UsageDashboardReport, UsageTotal};
    let mut model = Sidebar::fixture();
    model.dock.usage.load = Some(std::sync::Arc::new(|_| {
        let mut report = UsageDashboardReport::default();
        let total = UsageTotal {
            turns: 3,
            unpriced_turns: 1,
            input: 12,
            output: 7,
            cache_read: 51,
            cache_write: 5,
            ..Default::default()
        };
        report
            .report
            .by_model
            .insert("Orchard".into(), total.clone());
        report.report.by_day.insert("2026-11-13".into(), total);
        Ok(report)
    }));
    let mut ui = Session::new(model, 620., 570.);
    assert!(ui.input("usage", Input::Activate));
    let first = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(first));
    let body = |ui: &Session<Sidebar>| match &ui.node("usage-body").unwrap().control {
        Control::Document { text, .. } => text.text(),
        _ => panic!("usage document"),
    };
    let report = body(&ui);
    assert!(
        report.contains("Cache read 51"),
        "model breakdown omitted cache reads"
    );
    assert!(report.contains("Cache write 5"));
    assert!(report.contains("75 tokens"));
    assert!(ui.input("usage-by-time", Input::Activate));
    assert!(body(&ui).contains("2026-11-13"));
    assert!(ui.input("usage-cost", Input::Activate));
    assert!(!body(&ui).contains("$0.00"));
    assert!(ui.take_requests().is_empty());
}
