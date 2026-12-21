use crate::{snapshot, EpochMs, Sidebar};
use peel::{Control, Input, Session, Shortcut};

fn workspace() -> Session<Sidebar> {
    let data = r#"{
        "idle_settle_days":0,
        "recent_projects":[{"path":"/alpha","name":"Alpha"},{"path":"/beta","name":"Beta"}],
        "threads":[
          {"id":"general","title":"General","project_name":"","messages":[]},
          {"id":"alpha","title":"Alpha room","project_name":"Alpha","project_path":"/alpha","messages":[]},
          {"id":"beta","title":"Beta room","project_name":"Beta","project_path":"/beta","settled":true,
           "messages":[{"role":"assistant","content":"Café orange"}]}
        ]
    }"#;
    Session::new(
        snapshot::decode(data.as_bytes(), EpochMs::now()).unwrap(),
        1280.,
        740.,
    )
}

fn primary() -> Shortcut {
    Shortcut::character('k', false, false)
}

#[test]
fn dock_palette_routes_to_tasks_settings_usage_and_back_to_chat() {
    let mut ui = workspace();
    let choose = |ui: &mut Session<Sidebar>, query: &str, focus| {
        assert!(ui.shortcut(primary(), Some(focus)));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(ui.input("command-query", Input::Activate), "{query}");
    };
    choose(&mut ui, "Tasks", "draft");
    assert!(ui.node("task-new").is_some());
    choose(&mut ui, "Settings", "task-new");
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-new"));
    choose(&mut ui, "Usage", "task-new");
    assert!(ui.input("usage-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-new"));
    choose(&mut ui, "Threads", "task-new");
    assert!(ui.node("draft").is_some());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn sidebar_navigation_palette_finds_collapsed_threads_independently_of_sidebar_search() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("half written 🍊".into())));
    assert!(ui.input("filter", Input::Edit("Alpha".into())));
    assert!(ui.shortcut(primary(), Some("filter")));
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(!ui.input("new", Input::Activate));
    assert!(ui.input("command-query", Input::Edit("orange CAFÉ".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.model().current, "beta");
    assert_eq!(ui.model().query, "Alpha");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("palette", Input::Activate));
    assert!(ui.input(
        "command-query",
        Input::Edit("bruhs://thread/general/".into())
    ));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.model().current, "general");
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor {value,..} if value=="half written 🍊")
    );
}

#[test]
fn sidebar_navigation_palette_toggle_escape_empty_results_and_focus() {
    let mut ui = workspace();
    assert!(ui.shortcut(primary(), Some("filter")));
    assert!(ui.input("command-query", Input::Edit("bruhs://thread/absent".into())));
    assert!(!ui.input("command-query", Input::Activate));
    assert!(ui.node("command-empty").is_some());
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("filter"));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.shortcut(primary(), Some("command-query")));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("palette", Input::Activate));
    assert!(ui.input("command-query", Input::Edit("toggle sidebar".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert!(ui.node("threads").is_none());
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("toggle sidebar".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert!(ui.node("threads").is_some());
}

#[test]
fn sidebar_navigation_project_filter_is_independent_of_the_active_chat() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("keep this".into())));
    assert!(ui.input("scope", Input::Activate));
    assert!(ui.input("scope-query", Input::Edit("Alpha".into())));
    assert!(ui.input("scope-query", Input::Activate));
    assert_eq!(ui.model().order(), vec!["alpha"]);
    assert_eq!(ui.model().current, "general");
    assert_eq!(ui.take_focus(), Some("scope"));
    assert!(ui.input("new", Input::Activate));
    let new = &ui.model().threads[&ui.model().current];
    assert_eq!(ui.model().project_name(new), "Alpha");
    assert_eq!(ui.model().threads["general"].draft, "keep this");
}

#[test]
fn sidebar_navigation_extend_remove_clear_and_wrap_scope_choices() {
    let mut ui = workspace();
    assert!(ui.input("threads", Input::Open(crate::folds::SETTLED)));
    let unfiltered = ui.model().order().join(",");
    assert_eq!(ui.model().order().len(), 3);
    assert!(ui.input("scope", Input::Activate));
    assert!(ui.input("scope-query", Input::Up));
    assert!(ui.input("scope-query", Input::Activate));
    assert_eq!(ui.model().order(), ["beta"]);
    assert!(ui.input("scope", Input::Activate));
    assert!(ui.input("scope-query", Input::Edit("Alpha".into())));
    assert!(ui.input("scope-query", Input::Extend));
    assert_eq!(ui.model().order(), ["alpha", "beta"]);
    assert_eq!(ui.model().current, "general");
    let selected = ui.node("scope-results").unwrap().selected.unwrap();
    assert!(ui.input("scope-results", Input::ExtendOpen(selected)));
    assert_eq!(ui.model().order(), ["beta"]);
    assert!(ui.input("scope-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("scope"));
    assert!(ui.input("scope", Input::Activate));
    assert!(ui.input("scope-query", Input::Activate));
    assert!(ui.model().scope.is_empty());
    assert_eq!(ui.model().order().join(","), unfiltered);
}

#[test]
fn sidebar_navigation_persisted_scope_matches_only_known_checkout_paths() {
    let raw=br#"{
        "idle_settle_days":0,
        "sidebar_project_filter":["/work/right","/deleted"],
        "threads":[
            {"id":"hidden","title":"Hidden","project_name":"Repo","project_path":"/work/left","messages":[]},
            {"id":"shown","title":"Shown","project_name":"Repo","project_path":"/work/right","messages":[]}
        ]
    }"#;
    let mut ui = Session::new(snapshot::decode(raw, EpochMs::now()).unwrap(), 1280., 740.);
    assert_eq!(ui.model().order(), ["shown"]);
    assert_eq!(ui.model().current, "hidden");
    assert!(ui.input("filter", Input::Edit("Hidden".into())));
    assert!(ui.model().order().is_empty());
    assert!(ui.input("new", Input::Activate));
    let index = ui.model().threads[&ui.model().current].project.unwrap();
    assert_eq!(ui.model().projects[index].path, "/work/right");
}

#[test]
fn sidebar_navigation_wraps_and_rejects_stale_thread_keys() {
    let mut ui = workspace();
    assert!(ui.shortcut(primary(), Some("draft")));
    let first = ui.node("command-results").unwrap().selected;
    let revision = ui.revision();
    assert!(ui.input("command-query", Input::Up));
    assert_ne!(ui.node("command-results").unwrap().selected, first);
    assert!(ui.input("command-query", Input::Down));
    assert_eq!(ui.node("command-results").unwrap().selected, first);
    assert_eq!(ui.revision(), revision);
    assert!(ui.input("command-query", Input::Edit("bruhs://thread/beta".into())));
    let old = ui.node("command-results").unwrap().selected.unwrap();
    assert!(ui.input("command-query", Input::Edit("bruhs://thread/alpha".into())));
    assert!(!ui.input("command-results", Input::Open(old)));
    assert_eq!(ui.model().current, "general");
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.model().current, "alpha");
}

#[test]
fn sidebar_navigation_saved_shortcut_and_stash_follow_the_active_draft() {
    let raw = br#"{
        "keybinding_schema":1, "keybindings":[{"command":"command.palette","key":"mod+r"}],
        "threads":[{"id":"a","title":"Hello","project_name":"","messages":[]}]
    }"#;
    let mut ui = Session::new(snapshot::decode(raw, EpochMs::now()).unwrap(), 1280., 740.);
    assert!(ui.input("draft", Input::Edit("my draft 🍊".into())));
    assert!(!ui.shortcut(primary(), Some("draft")));
    assert!(ui.shortcut(Shortcut::character('r', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("stash prompt".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.model().threads["a"].draft.is_empty());
    assert_eq!(ui.model().prompts.snapshot().len(), 1);
}

#[test]
fn sidebar_pin_shortcut_restores_settled_thread_without_losing_draft() {
    let mut ui = workspace();
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("bruhs://thread/beta".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    let pin = Shortcut::character('p', true, false);
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(ui.model().order(), ["beta", "alpha", "general"]);
    assert_eq!(ui.node("threads").unwrap().selected, Some(2));
    assert_eq!(ui.take_focus(), None);
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(ui.model().order(), ["alpha", "beta", "general"]);
    assert_eq!(ui.model().current, "beta");
    assert_eq!(ui.model().threads["beta"].draft, "keep 🍊");
    assert_eq!(ui.node("threads").unwrap().selected, Some(2));
}

#[test]
fn sidebar_pin_palette_targets_active_thread_during_search() {
    let mut ui = workspace();
    assert!(ui.input("filter", Input::Edit("Alpha".into())));
    assert!(ui.shortcut(primary(), Some("filter")));
    assert!(ui.input("command-query", Input::Edit("pin thread".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some("filter"));
    assert_eq!(ui.model().order(), ["alpha"]);
    assert_eq!(ui.model().groups.pinned, ["general"]);
    assert!(ui.input("filter", Input::Edit(String::new())));
    assert_eq!(ui.model().order(), ["general", "alpha"]);
}

#[test]
fn sidebar_pin_undo_follows_original_thread_and_expires() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 740.);
    let pin = Shortcut::character('p', true, false);
    assert!(ui.shortcut(pin, Some("draft")));
    assert!(ui.node("undo-shelf").is_some());
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("threads", Input::Open(3)));
    assert!(ui.input("undo-shelf", Input::Activate));
    assert_eq!(ui.model().current, "thread-3");
    assert_eq!(ui.model().groups.pinned[0], "thread-0");
    assert!(ui.input("threads", Input::Open(4)));
    assert!(ui.shortcut(pin, Some("draft")));
    assert!(!ui.complete(stale));
    assert!(ui.node("undo-shelf").is_some());
    let expire = ui.take_requests().pop().unwrap();
    assert_eq!(expire.delay(), Some(std::time::Duration::from_secs(5)));
    assert!(ui.complete(expire.run().unwrap()));
    assert!(!ui.input("undo-shelf", Input::Activate));
    assert!(!ui.model().groups.pinned.iter().any(|id| id == "thread-4"));
}

#[test]
fn sidebar_shelf_settle_and_restore_keeps_draft_and_active_identity() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    assert!(ui.shortcut(Shortcut::character('s', true, false), Some("draft")));
    assert_eq!(ui.model().order(), ["alpha"]);
    assert_eq!(ui.model().current, "general");
    assert_eq!(ui.node("threads").unwrap().selected, None);
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("settle thread".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.model().order(), ["alpha", "general"]);
    assert_eq!(ui.node("threads").unwrap().selected, Some(0));
    assert_eq!(ui.model().threads["general"].draft, "keep 🍊");
}

#[test]
fn sidebar_snooze_uses_the_clicked_card_and_centers_only_the_custom_form() {
    let mut ui = workspace();
    let rect = peel::Rect {
        x: 8.,
        y: 156.,
        width: 232.,
        height: 68.,
    };
    assert!(!ui.context_menu_at("threads", 999, "snooze", rect));
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.context_menu_at("threads", 1, "snooze", rect));
    let options = ui.dialog_bounds().unwrap();
    assert_eq!((options.x, options.y), (193., 193.));
    ui.resize(320., 360.);
    let narrow = ui.dialog_bounds().unwrap();
    assert!(narrow.x + narrow.width <= 312.);
    assert!(narrow.y + narrow.height <= 352.);
    ui.resize(1280., 740.);
    assert_eq!(ui.dialog_bounds(), Some(options));
    assert!(ui.input("snooze-options", Input::Open(8)));
    let form = ui.dialog_bounds().unwrap();
    assert_eq!(form.x * 2. + form.width, 1280.);
    assert_eq!(form.y * 2. + form.height, 740.);
    assert!(ui.dismiss_dialog());
    assert!(ui.input("threads", Input::ContextMenu(1, "snooze")));
    let centered = ui.dialog_bounds().unwrap();
    assert_eq!(centered.x * 2. + centered.width, 1280.);
    assert!(ui.dismiss_dialog());
    let low = peel::Rect { y: 650., ..rect };
    assert!(ui.context_menu_at("threads", 1, "snooze", low));
    let above = ui.dialog_bounds().unwrap();
    assert_eq!(above.y + above.height, 655.);
    assert_eq!(ui.model().current, "general");
}

#[test]
fn sidebar_snooze_applies_to_inactive_row_and_undo_cancels_deadline() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    assert!(ui.input("threads", Input::ContextMenu(1, "snooze")));
    assert_eq!(ui.take_focus(), Some("snooze-options"));
    assert!(!ui.input("threads", Input::Open(1)));
    let start = EpochMs::now().as_millis();
    assert!(ui.input("snooze-options", Input::Activate));
    let end = EpochMs::now().as_millis();
    assert_eq!(ui.model().current, "general");
    assert_eq!(ui.model().order(), ["general"]);
    let until = ui.model().threads["alpha"].shelf.snoozed_until_ms.unwrap();
    assert!((start + 3_600_000..=end + 3_600_000).contains(&until));
    let requests = ui.take_requests();
    assert_eq!(requests.len(), 2);
    let timer = requests
        .into_iter()
        .max_by_key(peel::Request::delay)
        .unwrap();
    assert!(timer.delay().unwrap().as_secs() > 3500);
    let stale = timer.run().unwrap();
    assert!(ui.input("undo-shelf", Input::Activate));
    assert!(!ui.complete(stale));
    assert_eq!(ui.model().order(), ["alpha", "general"]);
    assert_eq!(ui.model().threads["general"].draft, "keep 🍊");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn sidebar_snooze_saved_deadline_rejoins_the_list_without_input() {
    let raw = br#"{"idle_settle_days":0,"threads":[
        {"id":"a","title":"One","project_name":"","messages":[],"pinned":true,"snoozed_until_ms":2000},
        {"id":"b","title":"Two","project_name":"","messages":[],"snoozed_until_ms":3000}
    ]}"#;
    let mut ui = Session::new(
        snapshot::decode(raw, EpochMs::saturating_from_i64(1000)).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.model().order().is_empty());
    let pending = ui.take_requests();
    assert_eq!(pending.len(), 1, "one timer for the nearest saved deadline");
    assert!(ui.complete(pending.into_iter().next().unwrap().run().unwrap()));
    assert_eq!(ui.model().order(), ["a", "b"]);
    assert_eq!(ui.node("threads").unwrap().selected, Some(0));
    assert!(!ui.input("threads", Input::ContextMenu(0, "wake")));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn sidebar_shelf_menu_targets_filtered_background_thread_and_rejects_stale_commands() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("keep draft".into())));
    assert!(ui.input("filter", Input::Edit("Alpha".into())));
    let commands = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
            panic!("missing thread list");
        };
        let row = &rows.items()[0];
        assert_eq!(row.id, 1);
        row.commands
            .as_ref()
            .unwrap()
            .iter()
            .map(|entry| entry.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        commands(&ui),
        [
            "Pin",
            "Settle",
            "Snooze",
            "",
            "Rename",
            "",
            "Archive thread",
            "Delete thread"
        ]
    );
    assert!(!ui.input("threads", Input::ContextMenu(0, "pin")));
    assert!(ui.input("threads", Input::ContextMenu(1, "pin")));
    assert_eq!(
        commands(&ui),
        [
            "Unpin",
            "Settle",
            "Snooze",
            "",
            "Rename",
            "",
            "Archive thread",
            "Delete thread"
        ]
    );
    assert!(!ui.input("threads", Input::ContextMenu(1, "pin")));
    assert!(ui.input("threads", Input::ContextMenu(1, "settle")));
    assert_eq!(
        commands(&ui),
        [
            "Pin",
            "Unsettle",
            "Snooze",
            "",
            "Rename",
            "",
            "Archive thread",
            "Delete thread"
        ]
    );
    assert!(!ui.input("threads", Input::ContextMenu(1, "settle")));
    assert_eq!(ui.node("threads").unwrap().selected, None);
    assert!(ui.input("undo-shelf", Input::Activate));
    assert_eq!(
        commands(&ui),
        [
            "Unpin",
            "Settle",
            "Snooze",
            "",
            "Rename",
            "",
            "Archive thread",
            "Delete thread"
        ]
    );
    assert_eq!(ui.model().current, "general");
    assert_eq!(ui.model().threads["general"].draft, "keep draft");
    assert_eq!(ui.model().query, "Alpha");
    assert_eq!(ui.take_focus(), None);
}

#[test]
fn sidebar_snooze_settings_root_overrides_defaults_and_keeps_original_slots() {
    let raw = br#"{
        "idle_settle_days":0,
        "snooze_options":[{"kind":"after","minutes":135}],
        "project_defaults":{"/shared":{"snooze_choices":[
            {"kind":"after","minutes":55},{"kind":"after","minutes":0},
            {"kind":"after","minutes":5},{"kind":"after","minutes":5}
        ]}},
        "threads":[{"id":"a","title":"One","project_name":"","messages":[]},
        {"id":"b","title":"Two","project_name":"Work","project_path":"/worktree",
        "project_settings_root":"/shared","messages":[]}]
    }"#;
    let mut ui = Session::new(snapshot::decode(raw, EpochMs::now()).unwrap(), 1280., 740.);
    let options = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node("snooze-options").unwrap().control else {
            panic!()
        };
        rows.items()
            .iter()
            .map(|row| (row.id, row.label.to_string()))
            .collect::<Vec<_>>()
    };
    assert!(ui.input("threads", Input::ContextMenu(0, "snooze")));
    assert_eq!(
        options(&ui),
        [(0, "In 135 minutes".into()), (8, "Custom…".into())]
    );
    assert!(ui.input("snooze-options", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("threads"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("threads", Input::ContextMenu(1, "snooze")));
    assert_eq!(
        options(&ui),
        [
            (2, "In 5 minutes".into()),
            (3, "In 5 minutes".into()),
            (0, "In 55 minutes".into()),
            (8, "Custom…".into())
        ]
    );
    assert!(!ui.input("snooze-options", Input::Open(1)));
    let start = EpochMs::now().as_millis();
    assert!(ui.input("snooze-options", Input::Activate));
    let until = ui.model().threads["b"].shelf.snoozed_until_ms.unwrap();
    assert!((start..=EpochMs::now().as_millis()).contains(&(until - 300_000)));
}

#[test]
fn sidebar_snooze_calendar_duration_validation_and_replacement() {
    let mut ui = workspace();
    assert!(ui.input("threads", Input::ContextMenu(1, "snooze")));
    assert!(ui.input("snooze-options", Input::Open(8)));
    assert!(ui.input("snooze-submit", Input::Activate));
    assert!(!ui.node("snooze-error").unwrap().control.name().is_empty());
    assert!(ui.input("snooze-when", Input::Edit("2096-01-01T08:10".into())));
    assert!(ui.input("snooze-calendar", Input::Activate));
    assert!(ui.input("next-month", Input::Activate));
    assert_eq!(ui.node("month").unwrap().control.name(), "February 2096");
    assert!(ui.node("day-30").is_none());
    assert!(ui.input("day-29", Input::Activate));
    assert!(ui.input("snooze-hour", Input::Edit("11".into())));
    assert!(ui.input("snooze-minute", Input::Edit("46".into())));
    assert!(ui.input("date-done", Input::Activate));
    assert!(ui.input("snooze-submit", Input::Activate));
    let picked = bruhs_ui::snooze::local_datetime_ms("2096-02-29T11:46").unwrap();
    assert_eq!(
        ui.model().threads["alpha"].shelf.snoozed_until_ms,
        Some(picked)
    );
    let first = ui
        .take_requests()
        .into_iter()
        .max_by_key(peel::Request::delay)
        .unwrap();
    assert!(ui.input("threads", Input::Open(crate::folds::SNOOZED)));
    assert!(ui.input("threads", Input::ContextMenu(1, "snooze")));
    assert!(ui.input("snooze-options", Input::Open(8)));
    assert!(ui.input("snooze-when", Input::Edit("2096-01-01T08:10".into())));
    assert!(ui.input("days", Input::Activate));
    assert!(ui.input("snooze-amount", Input::Edit("2".into())));
    let start = EpochMs::now().as_millis();
    assert!(ui.input("snooze-submit", Input::Activate));
    let until = ui.model().threads["alpha"].shelf.snoozed_until_ms.unwrap();
    assert!((start..=EpochMs::now().as_millis()).contains(&(until - 2 * 86_400_000)));
    assert!(first.run().is_none());
    assert!(ui.input("undo-shelf", Input::Activate));
    assert_eq!(
        ui.model().threads["alpha"].shelf.snoozed_until_ms,
        Some(picked)
    );
    let timer = ui.take_requests().pop().unwrap();
    assert!(timer.delay().unwrap().as_secs() > 2 * 86_400);
    assert!(ui.complete(timer.run().unwrap()));
    assert_eq!(ui.model().groups.snoozed, ["alpha"]);
    assert_eq!(
        ui.take_requests().len(),
        1,
        "early wake must rearm the timer"
    );
}

#[test]
fn sidebar_rename_preserves_active_thread_and_cancels_without_saving() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("unsent 🍊".into())));
    assert!(!ui.input("threads", Input::ContextMenu(911, "rename")));
    assert!(!ui.input("threads", Input::DoubleClick(1)));
    assert!(ui.input("threads", Input::DoubleClick(0)));
    assert!(ui.input("rename", Input::Cancel));
    for (text, finish, expected) in [
        ("Discard", Input::Cancel, "Alpha room"),
        ("   ", Input::Activate, "Alpha room"),
        ("  Café 日本語 👩🏽‍💻  ", Input::Activate, "Café 日本語 👩🏽‍💻"),
    ] {
        let old = ui.model().threads["alpha"].title.clone();
        assert!(ui.input("threads", Input::ContextMenu(1, "rename")));
        assert_eq!(ui.take_focus(), Some("rename"));
        assert!(
            matches!(&ui.node("rename").unwrap().control, Control::Field{value,..} if *value == old)
        );
        assert!(ui.input("rename", Input::Edit(text.into())));
        ui.resize(1010., 660.);
        assert_eq!(ui.model().threads["alpha"].title, old);
        assert!(ui.input("rename", finish));
        assert_eq!(ui.take_focus(), Some("threads"));
        assert!(ui.node("rename").is_none());
        assert_eq!(ui.model().threads["alpha"].title, expected);
        assert_eq!(ui.model().current, "general");
        assert_eq!(ui.model().threads["general"].draft, "unsent 🍊");
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn sidebar_rename_keyboard_target_survives_filter_and_updates_search_results() {
    let mut ui = workspace();
    assert!(ui.input("filter", Input::Edit("room".into())));
    assert!(ui.input("threads", Input::Select(1)));
    assert!(ui.input("threads", Input::EditRow));
    assert_eq!(ui.take_focus(), Some("rename"));
    assert!(ui.input("rename", Input::Edit("Notes".into())));
    assert!(ui.input("rename", Input::Blur));
    assert_eq!(ui.take_focus(), None);
    assert_eq!(ui.model().current, "general");
    assert!(ui.model().rows.position(1).is_none());
    assert!(!ui.input("threads", Input::ContextMenu(1, "rename")));
    assert!(!ui.input("rename", Input::Activate));
    assert!(ui.input("filter", Input::Edit("Notes".into())));
    assert_eq!(ui.model().rows.items()[0].id, 1);
    assert!(ui.input("threads", Input::Open(1)));
    assert_eq!(ui.node("title").unwrap().control.name(), "Notes");
}

#[test]
fn sidebar_rename_hiding_the_sidebar_commits_once_and_drops_the_editor() {
    let mut ui = workspace();
    assert!(ui.input("threads", Input::ContextMenu(1, "rename")));
    assert!(ui.input("rename", Input::Edit("Background".into())));
    let toggle = Shortcut::character('b', false, false);
    assert!(ui.shortcut(toggle, Some("rename")));
    assert!(ui.node("threads").is_none());
    assert!(ui.shortcut(toggle, Some("draft")));
    assert!(ui.node("threads").is_some());
    assert!(ui.node("rename").is_none());
    assert_eq!(ui.model().threads["alpha"].title, "Background");
    assert_eq!(ui.model().current, "general");
}

#[test]
fn apple_palette_hides_unavailable_destinations_and_restores_the_draft_on_escape() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("still typing".into())));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.node("command-results").is_some());
    for query in [
        "Inbox",
        "Knowledge",
        "New document",
        "Save web clip",
        "People",
        "Life",
        "Whiteboards",
        "New whiteboard",
    ] {
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(ui.node("command-empty").is_some(), "{query}");
        assert!(!ui.input("command-query", Input::Activate));
    }
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "still typing"
    );
}

#[test]
fn palette_shows_catalog_hints_groups_and_keyboard_help_without_extra_stops() {
    let mut ui = workspace();
    assert!(ui.shortcut(primary(), Some("draft")));
    let all = ui.node("command-results").unwrap().bounds.height;
    let Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!()
    };
    let mut previous = None;
    for (index, item) in rows.items().iter().enumerate() {
        let group = super::PALETTE_ACTIONS
            .iter()
            .find(|a| a.label == item.label.as_ref())
            .unwrap()
            .group;
        assert_eq!(rows.header_height_at(index) > 0, previous != Some(group));
        previous = Some(group);
    }
    assert!(ui.input("command-query", Input::Edit("Toggle sidebar".into())));
    let list = ui.node("command-results").unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!()
    };
    let action = super::PALETTE_ACTIONS
        .iter()
        .find(|a| a.action == super::Command::ToggleSidebar)
        .unwrap();
    assert_eq!(rows.items().len(), 1);
    assert_eq!(
        rows.items()[0].detail.as_deref(),
        Some(action.hint),
        "missing command hint"
    );
    assert_eq!(rows.items()[0].leading.as_deref(), Some(action.group));
    assert!(rows.header_height_at(0) > 0);
    assert!(list.bounds.height < all);
    assert!(list.bounds.height >= f64::from(rows.cell_height_at(0).unwrap()));
    assert!(ui
        .node("command-keys")
        .unwrap()
        .control
        .name()
        .contains("Return"));
    assert!(ui.input("command-query", Input::Up));
    assert!(ui.input("command-query", Input::Activate));
    assert!(ui.node("threads").is_none());
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("unmatched-🍊".into())));
    assert!(ui.node("command-empty").is_some());
    assert!(!ui
        .node("command-keys")
        .unwrap()
        .control
        .name()
        .contains("Return"));
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_palette_create_task_inherits_project_and_preserves_chat() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    let new_task = |ui: &mut Session<Sidebar>, focus| {
        assert!(ui.shortcut(primary(), Some(focus)));
        assert!(ui.input("command-query", Input::Edit("New task".into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing palette action New task"
        );
        assert_eq!(ui.take_focus(), Some("task-title"));
        assert!(!ui.shortcut(primary(), Some("task-title")));
    };
    new_task(&mut ui, "draft");
    assert!(ui.input("task-title", Input::Edit("Canceled".into())));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-new"));
    assert!(ui.model().dock.board.items.is_empty());
    assert!(ui.input("task-new-project", Input::Activate));
    let projects = ui.model().dock.board.saved_projects();
    new_task(&mut ui, "task-new");
    assert!(ui.input("task-title", Input::Activate));
    assert!(ui.node("task-error").is_some());
    assert!(ui.input("task-title", Input::Edit("Check forecast".into())));
    assert!(ui.input("task-title", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-new"));
    let items = &ui.model().dock.board.items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Check forecast");
    assert_eq!(items[0].status, "backlog");
    assert_eq!(items[0].project_id.as_ref(), Some(&projects[0].id));
    assert!(ui.input("tasks-chat", Input::Activate));
    assert_eq!(ui.model().threads["general"].draft, "keep 🍊");
}

#[test]
fn apple_palette_copy_thread_prompt_and_markdown_use_separate_sources() {
    use std::{cell::RefCell, rc::Rc};
    let raw = br#"{
        "threads":[{"id":"alpha","title":"Orchard","project_name":"","messages":[
            {"role":"user","content":"Question"},
            {"role":"assistant","content":"Answer","thinking":"private reasoning",
                "tool_calls":[{"id":"t","tool":"Read","input":{"path":"plan.md"}}]},
            {"role":"assistant","content":"bad output","error":"failure"},
            {"role":"user","content":"private prompt","local_only":true}
        ]}]
    }"#;
    let mut ui = Session::new(snapshot::decode(raw, EpochMs::now()).unwrap(), 1280., 740.);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let sink = writes.clone();
    ui.set_clipboard_writer(move |text| {
        sink.borrow_mut().push(text.to_owned());
        true
    });
    assert!(ui.input("draft", Input::Edit("Café & 🍊".into())));
    for query in [
        "Copy thread link",
        "Copy prompt link",
        "Copy thread as Markdown",
    ] {
        assert!(ui.shortcut(primary(), Some("draft")));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing palette action {query}"
        );
        assert_eq!(ui.take_focus(), Some("draft"));
    }
    assert_eq!(ui.model().threads["alpha"].draft, "Café & 🍊");
    assert!(ui.shortcut(Shortcut::character('c', true, false), Some("draft")));
    let copies = writes.borrow();
    assert_eq!(copies.len(), 4);
    assert_eq!(copies[0], "bruhs://thread/alpha");
    assert_eq!(
        copies[1],
        "https://bruhs.ai/prompt#/new?prompt=Caf%C3%A9+%26+%F0%9F%8D%8A"
    );
    assert!(copies[2].starts_with("# Orchard\n\n_Conversation from bruhs._"));
    assert!(copies[2].contains("## User\n\nQuestion"));
    assert!(copies[2].contains("## Assistant\n\n- tool `Read`: plan.md"));
    assert!(copies[2].contains("Answer"));
    for excluded in ["private", "bad output", "Café"] {
        assert!(!copies[2].contains(excluded));
    }
    assert_eq!(copies[3], copies[0]);
}

#[test]
fn apple_palette_copy_context_prompt_uses_only_the_recognized_repository_and_model() {
    use std::{cell::RefCell, rc::Rc};
    let mut app = crate::chat::build(
        "Orchard".into(),
        Some("/private/orchard".into()),
        "codex/test".into(),
        Box::new(|_| unreachable!()),
    );
    app.folders.enabled = true;
    app.folders.update(
        &Default::default(),
        "/private/orchard",
        Some(&crate::panel::Repository {
            repository: "remote:github.com/example/orchard".into(),
            relative_path: "private-folder".into(),
            label: "Orchard".into(),
        }),
    );
    let mut ui = Session::new(app, 1280., 740.);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let sink = writes.clone();
    ui.set_clipboard_writer(move |text| {
        sink.borrow_mut().push(text.to_owned());
        true
    });
    assert!(ui.input("draft", Input::Edit("Review".into())));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input(
        "command-query",
        Input::Edit("Copy prompt link for this repository".into())
    ));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing repository prompt action"
    );
    assert_eq!(*writes.borrow(), ["https://bruhs.ai/prompt#/new?prompt=Review&repo=example%2Forchard&provider=codex&model=codex%2Ftest"]);
    assert_eq!(ui.model().threads[&ui.model().current].draft, "Review");
}

#[test]
fn apple_palette_copy_rejects_unavailable_sources_and_keeps_the_draft_on_error() {
    let mut ui = workspace();
    ui.set_clipboard_writer(|_| panic!("unexpected clipboard write"));
    assert!(ui.shortcut(primary(), Some("draft")));
    for query in [
        "Copy prompt link",
        "Copy resume command",
        "Copy pull request",
        "Open project in editor",
    ] {
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(ui.node("command-empty").is_some(), "{query}");
    }
    assert!(ui.input("command-query", Input::Cancel));
    let draft = "a".repeat(8001);
    assert!(ui.input("draft", Input::Edit(draft.clone())));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Copy prompt link".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert!(ui.take_announcements().iter().any(|s| s.contains("8,000")));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads["general"].draft, draft);
    ui.set_clipboard_writer(|_| false);
    assert!(ui.shortcut(Shortcut::character('c', true, false), Some("draft")));
    assert!(ui
        .take_announcements()
        .iter()
        .any(|s| s.contains("Couldn’t copy")));
    assert_eq!(ui.model().threads["general"].draft, draft);
}

#[test]
fn apple_palette_copy_rejects_changed_thread_and_changed_repository() {
    let raw = br#"{"threads":[
        {"id":"a","title":"One","project_name":"","messages":[]},
        {"id":"b","title":"Two","project_name":"","messages":[]}
    ]}"#;
    let mut app = snapshot::decode(raw, EpochMs::now()).unwrap();
    let menu = app.menu_for(super::Page::Commands, "draft", "Copy thread link".into());
    let row = menu.rows.items()[0].id;
    app.menu = Some(menu);
    app.current = if app.current == "a" { "b" } else { "a" }.into();
    let mut ui = Session::new(app, 1280., 740.);
    ui.set_clipboard_writer(|_| panic!("copied a different thread"));
    assert!(ui.input("command-results", Input::Open(row)));
    assert_eq!(ui.take_focus(), Some("draft"));

    let mut app = crate::chat::build(
        "Orchard".into(),
        Some("/private/orchard".into()),
        "codex/test".into(),
        Box::new(|_| unreachable!()),
    );
    app.folders.enabled = true;
    app.threads.get_mut(&app.current).unwrap().draft = "Review".into();
    let update = |app: &mut Sidebar, repository: &str| {
        app.folders.update(
            &Default::default(),
            "/private/orchard",
            Some(&crate::panel::Repository {
                repository: repository.into(),
                relative_path: String::new(),
                label: "Orchard".into(),
            }),
        );
    };
    let menu = |app: &Sidebar| {
        app.menu_for(
            super::Page::Commands,
            "draft",
            "Copy prompt link for this repository".into(),
        )
    };
    update(&mut app, "remote:unrecognized.invalid/example/orchard");
    assert!(menu(&app).rows.items().is_empty());
    update(&mut app, "remote:github.com/example/orchard");
    let menu = menu(&app);
    let row = menu.rows.items()[0].id;
    app.menu = Some(menu);
    update(&mut app, "remote:github.com/other/orchard");
    let mut ui = Session::new(app, 1280., 740.);
    ui.set_clipboard_writer(|_| panic!("copied a different repository"));
    assert!(ui.input("command-results", Input::Open(row)));
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_palette_workspace_focus_cycles_from_the_previous_control_and_skips_hidden_areas() {
    let mut ui = workspace();
    let choose = |ui: &mut Session<Sidebar>, from, query: &str| {
        assert!(ui.shortcut(primary(), Some(from)));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing palette action {query}"
        );
    };
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    choose(&mut ui, "draft", "Focus next workspace area");
    assert_eq!(ui.take_focus(), Some("filter"));
    choose(&mut ui, "filter", "Focus previous workspace area");
    assert_eq!(ui.take_focus(), Some("draft"));
    choose(&mut ui, "draft", "Toggle sidebar");
    assert!(ui.node("filter").is_none());
    choose(&mut ui, "draft", "Focus next workspace area");
    assert_eq!(ui.take_focus(), Some("toggle"));
    assert_eq!(ui.model().threads["general"].draft, "keep 🍊");
}

#[test]
fn apple_workspace_focus_shortcut_restores_last_area_controls_and_respects_dialogs() {
    use peel::ShortcutKey;
    let mut ui = workspace();
    let f6 = |shift| Shortcut {
        key: ShortcutKey::Function(6),
        primary: false,
        shift,
        alt: false,
    };
    assert!(
        ui.shortcut(f6(false), Some("threads")),
        "F6 skipped workspace focus"
    );
    assert_eq!(ui.take_focus(), Some("toggle"));
    assert!(ui.shortcut(f6(true), Some("toggle")));
    assert_eq!(ui.take_focus(), Some("threads"));
    assert!(ui.shortcut(primary(), Some("threads")));
    assert!(!ui.shortcut(f6(false), Some("command-query")));
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("threads"));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.shortcut(f6(false), Some("settings-search")));
    assert_eq!(ui.take_focus(), Some("settings-close"));
    assert!(ui.shortcut(f6(true), Some("settings-close")));
    assert_eq!(ui.take_focus(), Some("settings-search"));
}

#[test]
fn apple_palette_report_bug_only_opens_a_release_metadata_link_on_activation() {
    use std::sync::{Arc, Mutex};
    let raw = br#"{"threads":[{"id":"a","title":"Private","project_name":"","messages":[]}]}"#;
    let mut app = snapshot::decode(raw, EpochMs::now()).unwrap();
    let opened = Arc::new(Mutex::new(Vec::new()));
    let sink = opened.clone();
    app.dock.about = Some(crate::dock::settings::About {
        version: "0.1.fixture",
        load: || unreachable!(),
        open: Arc::new(move |url| {
            sink.lock().unwrap().push(url.to_owned());
            false
        }),
    });
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("private draft".into())));
    for event in [Input::Cancel, Input::Activate] {
        assert!(ui.shortcut(primary(), Some("draft")));
        assert!(ui.input("command-query", Input::Edit("Report a bug".into())));
        assert!(
            ui.input("command-query", event),
            "missing report bug action"
        );
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(opened.lock().unwrap().is_empty());
    }
    let job = ui
        .take_requests()
        .into_iter()
        .find(|j| j.key() == Some("report-bug"))
        .expect("report action");
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(
        *opened.lock().unwrap(),
        [bruhs_models::logic::app_link::bug_report_url(
            "0.1.fixture",
            std::env::consts::OS
        )]
    );
    assert!(ui
        .take_announcements()
        .iter()
        .any(|text| text.contains("browser")));
    assert_eq!(ui.model().threads["a"].draft, "private draft");
}

#[test]
fn apple_workspace_focus_visits_the_transcript_and_follows_saved_keybindings() {
    use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
    let raw = br#"{"threads":[{"id":"a","title":"One","project_name":"","messages":[
        {"role":"assistant","content":"The reply"}
    ]}]}"#;
    let mut app = snapshot::decode(raw, EpochMs::now()).unwrap();
    let mut rules = default_keybindings();
    rules.retain(|rule| rule.command != "workspace.focusNext");
    rules.push(Keybinding {
        key: "mod+alt+u".into(),
        command: "workspace.focusNext".into(),
        when: None,
    });
    app.keybindings = crate::dock::keyboard::Shortcuts::new(rules);
    let mut ui = Session::new(app, 1280., 740.);
    let next = Shortcut::character('u', false, true);
    assert!(ui.shortcut(next, Some("filter")));
    assert_eq!(ui.take_focus(), Some("reply"));
    assert!(ui.shortcut(next, Some("reply")));
    assert_eq!(ui.take_focus(), Some("draft"));
    let bare = Shortcut {
        key: peel::ShortcutKey::Function(6),
        primary: false,
        shift: false,
        alt: false,
    };
    assert!(!ui.shortcut(bare, Some("draft")));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Report a bug".into())));
    assert!(ui.node("command-empty").is_some());
}

#[test]
fn apple_palette_terminal_page_reuses_shells_without_exposing_the_chat_drawer() {
    use crate::terminal::{Shell, Status};
    use std::{cell::RefCell, rc::Rc, task::Poll};
    struct FakeShell(Rc<RefCell<Vec<peel::DocumentKey>>>);
    impl Shell for FakeShell {
        fn poll(&mut self, _: &mut std::task::Context<'_>) -> Poll<Result<Status, String>> {
            Poll::Pending
        }
        fn input(&mut self, key: peel::DocumentKey) -> Result<(), String> {
            self.0.borrow_mut().push(key);
            Ok(())
        }
        fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
            Ok(())
        }
        fn screen(&self) -> peel::TextSnapshot {
            peel::TextBuffer::default().snapshot()
        }
        fn title(&self) -> String {
            "Synthetic shell".into()
        }
    }
    let mut app = Sidebar::fixture();
    let starts = Rc::new(RefCell::new(Vec::new()));
    let sessions = starts.clone();
    app.terminal.launch = Some(Box::new(move |location| {
        assert!(location.prefill.is_none() && location.script.is_none());
        let keys = Rc::new(RefCell::new(Vec::new()));
        sessions.borrow_mut().push(keys.clone());
        Box::new(FakeShell(keys))
    }));
    let mut ui = Session::new(app, 1280., 780.);
    let choose = |ui: &mut Session<Sidebar>, from, query: &str| {
        assert!(ui.shortcut(primary(), Some(from)));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing terminal destination {query}"
        );
    };
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    choose(&mut ui, "draft", "Tasks");
    choose(&mut ui, "task-new", "shells, no thread needed");
    assert_eq!(ui.take_focus(), Some("terminal"));
    assert!(ui.node("draft").is_none());
    assert!(ui.node("terminal").unwrap().bounds.height > 500.);
    assert!(ui.model().binding_context(None, false).terminal_open);
    assert!(ui.node("task-all").is_none());
    assert!(ui.node("filter").is_some());
    assert!(ui.shortcut(Shortcut::character('j', false, false), Some("filter")));
    assert_eq!(ui.take_focus(), Some("terminal"));
    assert!(ui.input(
        "terminal",
        Input::DocumentKey(peel::DocumentKey::Text("local".into()))
    ));
    assert_eq!(starts.borrow()[0].borrow().len(), 1);
    choose(&mut ui, "terminal", "shells, no thread needed");
    assert_eq!(starts.borrow().len(), 1);
    choose(&mut ui, "terminal", "New terminal");
    assert_eq!(starts.borrow().len(), 2);
    assert!(ui.input("apps", Input::Activate));
    assert_eq!(ui.node("apps-list").unwrap().selected, Some(4));
    assert!(ui.input("apps-list", Input::Open(0)));
    assert!(ui.node("terminal").is_none());
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep 🍊");
    assert!(ui.input("terminal-toggle", Input::Activate));
    assert_eq!(starts.borrow().len(), 2);
    assert!(ui.node("terminal").unwrap().bounds.height < 320.);
    assert!(ui.node("draft").is_some());
}

#[test]
fn apple_palette_search_opens_a_saved_message_without_indexing_the_draft() {
    let mut ui = workspace();
    assert!(ui.input("draft", Input::Edit("half written".into())));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("everything, instantly".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing workspace search destination"
    );
    assert_eq!(ui.take_focus(), Some("search-query"));
    assert!(ui.input("search-query", Input::Edit("half written".into())));
    assert!(ui.node("search-empty").is_some());
    assert!(ui.input("search-query", Input::Edit("orange CAFÉ".into())));
    assert!(ui.input("search-filter-tasks", Input::Activate));
    assert!(ui.node("search-empty").is_some());
    assert!(ui.input("search-filter-chat", Input::Activate));
    assert!(ui.input("search-query", Input::Activate));
    assert_eq!(ui.model().current, "beta");
    assert_eq!(ui.model().threads["general"].draft, "half written");
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_palette_search_shortcut_clears_the_query_and_returns_to_chat() {
    let mut ui = workspace();
    let find = Shortcut::character('f', true, false);
    assert!(
        ui.shortcut(find, Some("draft")),
        "missing global search shortcut"
    );
    assert_eq!(ui.take_focus(), Some("search-query"));
    assert!(ui.input("search-query", Input::Edit("room".into())));
    let obsolete = ui.node("search-results").unwrap().selected.unwrap();
    assert!(ui.input("search-query", Input::Edit("Alpha".into())));
    ui.input("search-results", Input::Open(obsolete));
    assert_eq!(ui.model().current, "general");
    assert!(ui.input("search-query", Input::Cancel));
    assert!(ui.node("search-results").is_none());
    assert!(ui.input("search-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_command_records_find_tasks_and_restore_the_open_chat_draft() {
    let data = br#"{
        "threads":[{"id":"a","title":"General","project_name":"","messages":[]}],
        "work_items":[{"id":"task","title":"Order seeds","description":"Beetroot selection","priority":"none","status":"todo","updated_at":1}]
    }"#;
    let mut ui = Session::new(snapshot::decode(data, EpochMs::now()).unwrap(), 1280., 760.);
    assert!(ui.input("draft", Input::Edit("still typing".into())));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("beetroot".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing task in command records"
    );
    assert_eq!(ui.take_focus(), Some("task-detail-title"));
    assert_eq!(ui.model().threads["a"].draft, "still typing");
}

#[test]
fn apple_command_records_open_a_local_draft_and_return_to_the_palette_caller() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let note = bruhs_models::CaptureRecord::new(
        bruhs_models::CaptureKind::MessageDraft,
        "Beetroot delivery",
        1,
    )
    .unwrap();
    let bytes = serde_json::to_vec(&serde_json::json!({"captures":[note]})).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    let mut ui = Session::new(app, 1280., 760.);
    ui.take_requests();
    assert!(ui.shortcut(primary(), Some("filter")));
    assert!(ui.input("command-query", Input::Edit("beetroot".into())));
    for job in ui.take_requests() {
        assert!(ui.complete(job.run().unwrap()));
    }
    assert!(
        ui.input("command-query", Input::Activate),
        "missing saved command record"
    );
    assert_eq!(ui.take_focus(), Some("command-record-back"));
    assert!(ui.node("command-record").is_some());
    assert!(ui.input("command-record-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("filter"));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn apple_search_filters_include_matches_below_the_default_page_limit() {
    let tasks = (0..65).map(|n|{
        serde_json::json!({"id":format!("t{n}"),"title":"Beetroot","priority":"none","status":"todo","updated_at":2})
    }).collect::<Vec<_>>();
    let data = serde_json::to_vec(&serde_json::json!({
        "threads":[{"id":"a","title":"Beetroot launch","project_name":"","messages":[]}],
        "work_items":tasks
    }))
    .unwrap();
    let mut ui = Session::new(
        snapshot::decode(&data, EpochMs::now()).unwrap(),
        1280.,
        760.,
    );
    assert!(ui.shortcut(Shortcut::character('f', true, false), Some("draft")));
    assert!(ui.input("search-query", Input::Edit("beetroot".into())));
    assert!(ui.input("search-filter-chat", Input::Activate));
    assert!(
        ui.node("search-results").is_some(),
        "chat hit lost behind first fifty tasks"
    );
    assert!(ui.input("search-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_command_records_deduplicate_thread_rows_and_limit_the_ranked_group() {
    let mut ui = workspace();
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Beta room".into())));
    let Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].leading.as_deref(), Some("Threads"));
    let notes = (0..28)
        .map(|n| {
            bruhs_models::MeetingNote::new(format!("Lighthouse {n}"), "Marine report".into(), n)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut app = Sidebar::fixture();
    app.dock.agenda.notes = std::sync::Arc::new(notes);
    let mut ui = Session::new(app, 1280., 760.);
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Lighthouse".into())));
    let Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 20);
    assert_eq!(rows.items()[0].leading.as_deref(), Some("Records"));
    assert_eq!(
        rows.items()[0].label.as_ref(),
        "Meeting note: Lighthouse 27"
    );
    let obsolete = rows.items()[0].id;
    assert!(ui.input("command-query", Input::Edit("Lighthouse 15".into())));
    assert!(!ui.input("command-results", Input::Open(obsolete)));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control,Control::Field{value,..} if value=="Lighthouse 15")
    );
}

#[test]
fn apple_command_records_suppress_superseded_scans_and_keep_private_messages_out() {
    let large = "prairie ".repeat(40000);
    let data = serde_json::to_vec(&serde_json::json!({
        "threads":[{"id":"a","title":"Current","project_name":"","messages":[
            {"role":"assistant","content":large},
            {"role":"assistant","content":"restrictedtest","local_only":true},
            {"role":"assistant","content":"visible","thinking":"restrictedtest"},
            {"role":"system","content":"restrictedtest"}
        ]}]
    }))
    .unwrap();
    let mut ui = Session::new(
        snapshot::decode(&data, EpochMs::now()).unwrap(),
        1280.,
        760.,
    );
    ui.take_requests();
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("prairie".into())));
    assert!(ui.node("command-results").is_none());
    let indexing = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(indexing));
    let obsolete = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("command-query", Input::Edit("restrictedtest".into())));
    assert!(!ui.complete(obsolete));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.node("command-results").is_none());
    assert!(ui.input("command-query", Input::Edit("prairie".into())));
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("command-query", Input::Cancel));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(!ui.complete(old));
    assert_eq!(ui.take_focus(), Some("command-query"));
}

#[test]
fn apple_command_records_revalidate_a_document_before_opening_a_saved_link() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let document = bruhs_models::KnowledgeDocument::new("Lighthouse", "Projection", 1);
    let bytes = serde_json::to_vec(&serde_json::json!({"knowledge_documents":[document]})).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    let mut ui = Session::new(app, 1280., 760.);
    ui.take_requests();
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Lighthouse".into())));
    let work = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(work));
    let removed = br#"{"knowledge_documents":[]}"#;
    std::fs::write(&path, removed).unwrap();
    assert!(ui.input("command-query", Input::Activate));
    let work = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(work));
    assert!(ui.node("library-error").is_some());
    assert!(ui.node("knowledge-detail").is_none());
    assert_eq!(std::fs::read(path).unwrap(), removed);
}

#[test]
fn apple_agent_workflows_palette_reads_saved_steps_and_audit_without_starting_a_job() {
    let mut state = bruhs_models::AutomationState::default();
    let (id, _) =
        state.create_workflow_preview("Focus block", bruhs_models::focus_workflow_operations(1), 1);
    assert!(state
        .audit
        .iter()
        .any(|entry| entry.workflow_id.as_deref() == Some(&id)));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let bytes =
        serde_json::to_vec(&serde_json::json!({"threads":[],"automation_state":state})).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    let mut ui = Session::new(app, 1280., 760.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("keep this".into())));
    assert!(ui.shortcut(primary(), Some("draft")));
    assert!(ui.input(
        "command-query",
        Input::Edit("permissions, jobs & audit".into())
    ));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing Agent workflows destination"
    );
    let job = ui.take_requests().pop().unwrap();
    assert!(ui.complete(job.run().unwrap()));
    assert!(ui.input("automation-list", Input::Activate));
    let Control::Document { text, .. } = &ui.node("automation-detail").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Focus block"));
    assert!(text.text().contains("Protected focus"));
    assert!(ui.input("automation-history", Input::Activate));
    let Control::Document { text, .. } = &ui.node("automation-detail").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains(&state.audit[0].message));
    assert!(ui.node("automation-new").is_none());
    assert!(ui.input("automation-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep this");
    assert!(ui.take_requests().is_empty());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn apple_smart_scheduling_opens_planning_at_both_widths_without_changing_focus_rules() {
    for (width, height) in [(1280., 860.), (390., 740.)] {
        let mut ui = workspace();
        assert!(ui.input("draft", Input::Edit("Keep this draft".into())));
        ui.resize(width, height);
        let focus = if ui.node("draft").is_some() {
            "draft"
        } else {
            "palette"
        };
        assert!(ui.shortcut(primary(), Some(focus)));
        assert!(ui.input("command-query", Input::Edit("Smart scheduling".into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing Smart scheduling destination"
        );
        assert_eq!(ui.take_focus(), Some("toggle-focus-protection"));
        assert_eq!(ui.node("calendar-drawer-close").is_some(), width < 600.);
        assert!(ui.node("calendar-hours").is_some(), "missing availability");
        assert!(ui.node("toggle-focus-protection").is_some());
        let saved = ui
            .node("toggle-focus-protection")
            .unwrap()
            .control
            .name()
            .to_owned();
        assert!(ui.input("toggle-focus-protection", Input::Activate));
        assert_ne!(
            ui.node("toggle-focus-protection").unwrap().control.name(),
            saved
        );
        assert!(ui.input("toggle-focus-protection", Input::Activate));
        assert_eq!(
            ui.node("toggle-focus-protection").unwrap().control.name(),
            saved
        );
        if width < 600. {
            assert!(ui.dismiss_dialog());
        }
        assert_eq!(
            ui.model().threads[&ui.model().current].draft,
            "Keep this draft"
        );
    }
}
