use super::*;
#[test]
fn sidebar_clear_restores_unchanged_rows_and_invalidates_on_rename() {
    let mut ui = Session::new(native_sidebar(512), 1280., 900.);
    let original = ui.model().rows.clone();
    ui.dispatch(Action::Search("quartz".into()));
    ui.dispatch(Action::Search("no matches".into()));
    ui.dispatch(Action::Clear);
    assert!(
        original.same_snapshot(&ui.model().rows),
        "clearing search rebuilt the unchanged thread list"
    );
    ui.dispatch(Action::Search("quartz".into()));
    let key = ui.model().rows.items()[0].id;
    ui.dispatch(Action::StartRename(key));
    ui.dispatch(Action::EditTitle("Renamed".into()));
    ui.dispatch(Action::CommitTitle {
        restore_focus: false,
    });
    ui.dispatch(Action::Search(String::new()));
    let rows = &ui.model().rows;
    assert_eq!(rows.items().len(), 512);
    assert_eq!(
        rows.items()[rows.position(key).unwrap()].label.as_ref(),
        "Renamed"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn sidebar_window_controls_clear_the_top_row_across_layouts() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 88.);
    ui.resize_window(1280., 900., true);
    assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 8.);
    ui.resize_window(1280., 900., false);
    assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 88.);
    assert!(ui.input("toggle", Input::Activate));
    assert!(ui.node("toggle").unwrap().bounds.x >= 86.);
    assert!(ui.input("toggle", Input::Activate));
    ui.resize(340., 650.);
    assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 88.);
    assert!(ui.input("threads", Input::Open(101)));
    assert!(ui.node("back").unwrap().bounds.x >= 88.);
    for key in ["back", "title", "details-toggle", "previous", "next"] {
        let node = ui.node(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            node.bounds.width >= 30. && node.bounds.x + node.bounds.width <= 340.,
            "{key} {:?}",
            node.bounds
        );
    }
    ui.resize_window(340., 650., true);
    assert!(ui.node("back").unwrap().bounds.x < 88.);
}

#[test]
fn sidebar_empty_search_reports_no_match_where_the_results_were() {
    let mut ui = Session::new(native_sidebar(512), 1280., 900.);
    let top = ui.node("threads").expect("thread list").bounds.y;
    assert!(ui.input(
        "filter",
        Input::Edit("no-native-title-matches-this-query".into())
    ));
    let message = ui
        .find(Role::Label, "No threads match.")
        .expect("empty search result");
    assert_eq!(message.bounds.y + message.bounds.height / 2., top + 33.);
    assert_eq!(
        message.bounds.width,
        ui.node("threads").unwrap().bounds.width
    );
    assert!(ui.find(Role::Label, "No visible threads").is_none());
    assert!(!ui.input("filter", Input::Activate));
    assert!(ui.input("filter", Input::Cancel));
    assert!(ui.find(Role::Label, "No threads match.").is_none());
    assert_eq!(ui.node("threads").unwrap().bounds.y, top);
    assert_eq!(ui.model().rows.items().len(), 512);
}

#[test]
fn sidebar_matches_native_desktop() {
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    let reference: Value =
        serde_json::from_str(include_str!("../tests/fixtures/sidebar.json")).unwrap();
    let count = usize::try_from(reference["threads"].as_u64().unwrap()).unwrap();
    let cases = reference["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 7);
    let input = std::env::var_os("BRUHS_PEEL_FIXTURE_INPUT")
        .map(|path| std::fs::read(path).expect("native fixture"));
    for (action, expected) in cases {
        let model = input.as_ref().map_or_else(
            || native_sidebar(count),
            |bytes| snapshot::decode(bytes, EpochMs::now()).expect("desktop workspace"),
        );
        let mut ui = Session::new(model, 1280., 640.);
        match action.as_str() {
            "redraw" => ui.redraw(),
            "search-hit" => assert!(ui.input("filter", Input::Edit("quartz".into()))),
            "search-miss" => assert!(ui.input(
                "filter",
                Input::Edit("no-native-title-matches-this-query".into())
            )),
            "clear-search" => {
                assert!(ui.input("filter", Input::Edit("quartz".into())));
                assert_eq!(ui.model().rows.items().len(), 1);
                assert!(ui.input("filter", Input::Edit(String::new())));
            }
            "previous-thread-wrap" => {
                assert!(ui.shortcut(Shortcut::character('{', true, false), Some("draft")))
            }
            "hide-sidebar" => {
                assert!(ui.shortcut(Shortcut::character('b', false, false), Some("filter")))
            }
            "show-sidebar" => {
                assert!(ui.input("toggle", Input::Activate));
                assert!(ui.node("threads").is_none());
                assert!(ui.shortcut(Shortcut::character('b', false, false), Some("draft")));
            }
            _ => panic!("unhandled reference action {action}"),
        }
        let model = ui.model();
        let ids = model.order();
        let digest = Sha256::digest(serde_json::to_vec(&ids).unwrap());
        let actual = json!({
            "active_thread_id": model.current,
            "sidebar_query": model.query,
            "sidebar_order_ids": ids.len(),
            "sidebar_order_sha256": format!("{digest:x}"),
            "sidebar_visible": ui.node("threads").is_some(),
        });
        assert_eq!(&actual, expected, "{action}");
        if let Some(list) = ui.node("threads") {
            let sidebar = ui.backgrounds().first().unwrap();
            assert_eq!(
                sidebar.bounds,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 248.,
                    height: 640.
                }
            );
            assert_eq!(list.bounds.x, 8.);
            if action == "search-miss" {
                let message = ui.find(Role::Label, "No threads match.").unwrap();
                assert_eq!(message.bounds.x, list.bounds.x);
                assert_eq!(
                    message.bounds.y + message.bounds.height / 2.,
                    84. + 24. + 9.
                );
                assert_eq!(list.bounds.y, 84. + 24. + 18.);
                assert!(model.rows.items().is_empty());
            } else {
                assert!(ui.node("no-matches").is_none());
                assert_eq!(list.bounds.y, 84.);
            }
            let divider = Rect {
                x: sidebar.bounds.width - 1.,
                width: 1.,
                ..sidebar.bounds
            };
            assert!(ui.backgrounds().iter().any(|fill| fill.bounds == divider));
            let inset = if cfg!(target_os = "macos") { 0. } else { 8. };
            assert_eq!(list.bounds.x + list.bounds.width, divider.x - inset);
            assert!(list.bounds.height > 0.);
            let Control::List { rows, .. } = &list.control else {
                panic!("missing list")
            };
            assert!(rows.same_snapshot(&model.rows));
            if model.query.is_empty() {
                assert_eq!(
                    list.selected,
                    Some(model.threads[&model.current].key),
                    "{action} must select the active thread"
                );
            }
            assert_eq!(
                ui.node("title").unwrap().control.name(),
                model.threads[&model.current].title
            );
        }
    }
}

#[test]
fn sidebar_saved_prompts_cross_threads_without_overwriting_a_draft() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    let stash = Shortcut::character('s', false, false);
    assert!(ui.input("draft", Input::Edit("Summarize the changes".into())));
    assert!(!ui.shortcut(stash, Some("filter")));
    assert!(ui.shortcut(stash, Some("draft")));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "");
    assert!(ui.input("next", Input::Activate));
    assert!(ui.input("draft", Input::Edit("First 🍊  ".into())));
    assert!(ui.input("stash", Input::Activate));
    assert!(ui.input("saved-prompts", Input::Activate));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "First 🍊\nSummarize the changes"
    );
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn sidebar_shortcuts_use_current_rows_and_preserve_unclaimed_editor_keys() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    let primary = |ch| Shortcut::character(ch, false, false);
    let revision = ui.revision();
    for key in ['c', 'v', 'z', 'a'] {
        assert!(!ui.shortcut(primary(key), Some("draft")));
    }
    assert_eq!(revision, ui.revision());
    let current = ui.model().current.clone();
    assert_eq!(
        ui.shortcut(primary('0'), Some("draft")),
        cfg!(target_os = "macos")
    );
    assert_eq!(ui.model().current, current);
    let order = ui.model().groups.flattened(ui.model().folds);
    for (index, digit) in ('1'..='9').enumerate() {
        assert!(ui.shortcut(primary(digit), Some("draft")));
        assert_eq!(ui.model().current, order[index]);
        assert_eq!(
            ui.node("threads").unwrap().selected,
            Some(ui.model().threads[&order[index]].key)
        );
    }
    assert!(ui.shortcut(Shortcut::character('}', true, false), Some("draft")));
    assert_eq!(ui.model().current, order[9]);
    for (key, expected) in [(ShortcutKey::Up, &order[8]), (ShortcutKey::Down, &order[9])] {
        assert!(ui.shortcut(
            Shortcut {
                primary: true,
                key,
                shift: false,
                alt: true
            },
            Some("filter")
        ));
        assert_eq!(&ui.model().current, expected);
    }
    ui.input("filter", Input::Edit("101: café".into()));
    assert!(!ui.shortcut(primary('2'), Some("filter")));
    assert!(ui.shortcut(primary('1'), Some("filter")));
    assert_eq!(ui.model().current, "thread-101");
    assert_eq!(ui.take_focus(), Some("draft"));
    for shortcut in [
        primary('n'),
        Shortcut::character('N', true, false),
        Shortcut::character('O', true, false),
    ] {
        assert!(ui.shortcut(shortcut, Some("draft")));
        assert!(ui.model().query.is_empty());
        assert_eq!(ui.take_focus(), Some("draft"));
    }
    assert_eq!(ui.model().threads.len(), 515);
}

#[test]
fn sidebar_open_thread_shows_the_answering_model_below_its_project() {
    let snapshot = serde_json::json!({
        "current_model": "claude-sonnet-4-6",
        "threads": [
            {"id":"a","title":"Asked","project_name":"","model_id":"claude-opus-4-1","updated_at_ms":4102444800000_u64,"messages":[
                {"role":"user","content":"Hi"},
                {"role":"assistant","content":"Hello","model":"claude-sonnet-4-6"}
            ]},
            {"id":"b","title":"Empty","project_name":"","updated_at_ms":4102444700000_u64,"messages":[]}
        ],
        "active_thread_id": "a"
    });
    let model = snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
    let mut ui = Session::new(model, 1280., 640.);
    let row = |ui: &Session<Sidebar>, id: &str| {
        let rows = &ui.model().rows;
        let key = ui.model().threads[id].key;
        rows.items()[rows.position(key).unwrap()].clone()
    };
    let open = row(&ui, "a");
    assert!(open.emphasized);
    assert_eq!(open.footer.as_deref(), Some("Sonnet 4.6"));
    assert_eq!(open.footer_icon.map(|icon| icon.alt), Some("Claude"));
    assert!(!row(&ui, "b").emphasized && row(&ui, "b").footer.is_none());
    let key = ui.model().threads["b"].key;
    ui.dispatch(Action::Open(key));
    assert!(row(&ui, "b").emphasized);
    assert!(
        row(&ui, "b").footer.is_none(),
        "an empty thread has no model line"
    );
    let left = row(&ui, "a");
    assert!(!left.emphasized && left.footer.is_none());
}

#[test]
fn sidebar_open_thread_shows_its_branch_before_the_model() {
    let snapshot = serde_json::json!({
        "current_model": "claude-sonnet-4-6",
        "threads": [
            {"id":"a","title":"Asked","project_name":"","model_id":"claude-sonnet-4-6","updated_at_ms":4102444800000_u64,"branch":"peel/sidebar","messages":[
                {"role":"user","content":"Hi"},
                {"role":"assistant","content":"Hello","model":"claude-sonnet-4-6"}
            ]},
            {"id":"b","title":"Fresh","project_name":"","model_id":"claude-opus-4-1","updated_at_ms":4102444700000_u64,"branch":"main","messages":[]},
            {"id":"c","title":"Blank","project_name":"","updated_at_ms":4102444600000_u64,"branch":" ","messages":[]}
        ],
        "active_thread_id": "a"
    });
    let model = snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
    let mut ui = Session::new(model, 1280., 640.);
    let row = |ui: &Session<Sidebar>, id: &str| {
        let rows = &ui.model().rows;
        let key = ui.model().threads[id].key;
        rows.items()[rows.position(key).unwrap()].clone()
    };
    let open = row(&ui, "a");
    assert_eq!(open.footer_lead.as_deref(), Some("peel/sidebar"));
    assert_eq!(open.footer_max, MODEL_LINE_MAX);
    assert_eq!(
        open.secondary_text().as_deref(),
        Some("No project, peel/sidebar, Claude, Sonnet 4.6")
    );
    assert!(row(&ui, "b").footer.is_none() && row(&ui, "b").footer_lead.is_none());
    let key = ui.model().threads["b"].key;
    ui.dispatch(Action::Open(key));
    let fresh = row(&ui, "b");
    assert_eq!(fresh.footer_lead.as_deref(), Some("main"));
    assert!(
        fresh.footer.is_some(),
        "a branch shows the model line before any reply"
    );
    let key = ui.model().threads["c"].key;
    ui.dispatch(Action::Open(key));
    assert!(
        row(&ui, "c").footer.is_none(),
        "a blank branch is no branch"
    );
    let quick = |ui: &Session<Sidebar>, id: &str| {
        row(ui, id)
            .actions
            .map(|actions| actions.iter().map(|a| a.key).collect::<Vec<_>>())
    };
    assert_eq!(quick(&ui, "a"), Some(vec!["snooze", "settle"]));
    assert_eq!(quick(&ui, "b"), Some(vec!["snooze", "settle"]));
    assert_eq!(
        quick(&ui, "c"),
        None,
        "a thread without work keeps its menu"
    );
    let key = ui.model().threads["a"].key;
    ui.dispatch(Action::Shelf(key, shelf::Change::Pin));
    assert_eq!(
        quick(&ui, "a"),
        None,
        "only active threads offer quick actions"
    );
}

#[test]
fn sidebar_shortcuts_respect_saved_conditions_and_inherit_the_project() {
    let snapshot = serde_json::json!({
        "threads":[{"id":"t","project_name":"Peel","title":"Hi","messages":[]}],
        "keybinding_schema":1,
        "keybindings":[{"command":"chat.new", "key":"mod+r", "when":"composerFocus && composerDraft"}]
    });
    let model = snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
    let mut ui = Session::new(model, 1280., 640.);
    let new = Shortcut::character('r', false, false);
    assert!(!ui.shortcut(Shortcut::character('n', false, false), Some("draft")));
    assert!(!ui.shortcut(new, Some("draft")));
    ui.input("draft", Input::Edit("saved".into()));
    assert!(!ui.shortcut(new, Some("filter")));
    assert!(ui.shortcut(new, Some("draft")));
    assert_eq!(
        ui.model()
            .project_name(&ui.model().threads[&ui.model().current]),
        "Peel"
    );
    assert_eq!(ui.model().threads["t"].draft, "saved");
    assert!(ui.input("new", Input::Activate));
    assert!(ui.model().threads[&ui.model().current].project.is_none());
}

#[test]
fn sidebar_new_thread_clears_search_focuses_and_keeps_both_drafts() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    ui.input("draft", Input::Edit("original".into()));
    ui.input("filter", Input::Edit("missing text".into()));
    assert!(ui.model().order().is_empty());
    assert!(ui.input("new", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.node("threads").unwrap().selected, Some(512));
    assert_eq!(ui.model().order().len(), 513);
    assert_eq!(ui.model().groups.active[0], ui.model().current);
    assert!(ui.model().query.is_empty());
    assert!(ui.node("hero").is_some());
    ui.input("draft", Input::Edit("new 🍊".into()));
    ui.input("threads", Input::Open(0));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "original");
    ui.input("threads", Input::Open(512));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "new 🍊");
    ui.resize(390., 844.);
    ui.input("back", Input::Activate);
    assert!(ui.input("new", Input::Activate));
    assert!(ui.node("threads").is_none());
    assert!(ui.model().threads[&ui.model().current].draft.is_empty());
    assert_eq!(ui.model().threads["local-512"].draft, "new 🍊");
}

#[test]
fn sidebar_positions_the_empty_composer_inside_the_remaining_pane() {
    let mut ui = Session::new(native_sidebar(512), 1280., 900.);
    let draft = ui.node("draft").unwrap().bounds;
    assert_eq!((draft.x, draft.width), (397., 734.));
    let outer = ui
        .backgrounds()
        .iter()
        .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS)
        .unwrap();
    let inner = ui
        .backgrounds()
        .iter()
        .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS - 1)
        .unwrap();
    assert_eq!(
        (outer.bounds.x, outer.bounds.width, outer.bounds.height),
        (396., 736., 101.)
    );
    assert_eq!(inner.bounds.width, outer.bounds.width - 2.);
    assert_eq!(inner.bounds.height, outer.bounds.height - 2.);
    assert_eq!(draft.y, outer.bounds.y + 1.);
    let bookmark = ui.node("stash").unwrap().bounds;
    assert_eq!(
        (bookmark.x, bookmark.width, bookmark.height),
        (outer.bounds.x + 12., 30., 24.)
    );
    assert_eq!(bookmark.y, draft.y + draft.height + 4.);
    assert_eq!(
        bookmark.y + bookmark.height,
        outer.bounds.y + outer.bounds.height - f64::from(tokens::CHAT_COMPOSER_INPUT_INSET) - 4.
    );
    let send = ui.node("send").unwrap().bounds;
    assert_eq!((send.width, send.height), (32., 32.));
    assert_eq!(
        send.x + send.width,
        outer.bounds.x + outer.bounds.width - 13.
    );
    assert!(!ui.input("send", Input::Activate));
    assert_eq!(
        ui.node("hero").unwrap().control.name(),
        tokens::CHAT_HERO_GENERAL
    );
    let heading = ui.node("hero").unwrap().bounds;
    let choose = ui.node("choose").unwrap().bounds;
    assert_eq!(choose.y, heading.y + heading.height);
    assert_eq!(choose.height, 32.);
    assert_eq!(ui.model().rows.items()[0].trailing.as_deref(), Some("now"));
    assert_eq!(
        ui.model().rows.items()[0].detail.as_deref(),
        Some("No project")
    );
    assert!(ui.input("toggle", Input::Activate));
    assert_eq!(ui.node("draft").unwrap().bounds.x, 273.);
    assert!(ui.backgrounds().iter().all(|bg| bg.bounds.width != 248.));
    ui.resize(720., 480.);
    assert!(ui.input("toggle", Input::Activate));
    let draft = ui.node("draft").unwrap().bounds;
    assert_eq!((draft.x, draft.width), (261., 446.));
    assert_eq!(ui.backgrounds()[0].bounds.height, 480.);
}

#[test]
fn sidebar_search_finds_folded_threads_and_opening_one_opens_its_shelf() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    assert!(ui.input("threads", Input::Open(folds::SETTLED)));
    assert!(!ui.model().folds.settled);
    assert!(ui.input("filter", Input::Edit(" 101: CAFÉ ".into())));
    assert!(ui.model().rows.position(folds::SETTLED).is_none());
    assert!(ui.input("threads", Input::Open(101)));
    assert!(ui.model().folds.settled);
    assert!(ui.input("filter", Input::Cancel));
    assert_eq!(ui.node("threads").unwrap().selected, Some(101));
    assert!(ui.model().rows.position(folds::SETTLED).is_some());
}

#[test]
fn sidebar_multiline_drafts_use_composer_edits_and_separate_undo_domains() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    let text = "- [x] café 🍊";
    assert!(ui.input("draft", Input::Edit(text.into())));
    let end = text.len();
    assert_eq!(
        ui.editor_command("draft", end..end, edit::Command::Enter),
        Some(end + 7..end + 7)
    );
    assert_eq!(
        ui.model().threads["thread-0"].draft,
        "- [x] café 🍊\n- [ ] "
    );
    assert!(ui.input("threads", Input::Open(101)));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor {document_id: 101, value, ..} if value.is_empty())
    );
    assert!(ui.input("threads", Input::Open(0)));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor {document_id: 0, value, ..} if value.ends_with("- [ ] "))
    );
}

#[test]
fn sidebar_project_controls_fit_beside_navigation_at_small_widths() {
    let mut ui = Session::new(Sidebar::fixture(), 320., 640.);
    assert!(ui.input("threads", Input::Open(101)));
    for width in [
        320., 390., 560., 589., 590., 639., 640., 680., 768., 837., 838., 868., 1037., 1038., 1280.,
    ] {
        ui.resize(width, 640.);
        for key in [
            "title",
            "project-crumb",
            "details-toggle",
            "previous",
            "next",
        ] {
            let bounds = ui
                .node(key)
                .unwrap_or_else(|| panic!("missing {key} at {width}"))
                .bounds;
            assert!(
                bounds.width >= 30. && bounds.x + bounds.width <= width,
                "{key} at {width}: {bounds:?}"
            );
        }
        assert!(ui.input("project-crumb", Input::Activate));
        assert!(ui.input("cancel-project", Input::Activate));
    }
}

#[test]
fn sidebar_compact_navigation_retains_selection_across_rotation() {
    let mut ui = Session::new(Sidebar::fixture(), 390., 790.);
    assert_eq!(ui.node("threads").unwrap().bounds.width, 366.);
    assert!(ui.node("draft").is_none());
    assert!(ui.input("threads", Input::Open(101)));
    assert!(ui.node("threads").is_none());
    assert!(ui.input("draft", Input::Edit("draft".into())));
    ui.resize(1024., 768.);
    assert_eq!(ui.node("threads").unwrap().selected, Some(101));
    assert!(ui.node("threads").is_some());
    assert!(ui.node("draft").is_some());
    ui.resize(390., 460.);
    assert!(ui.node("reply").unwrap().bounds.height > 0.);
    assert!(ui.input("back", Input::Activate));
    assert_eq!(ui.node("threads").unwrap().selected, Some(101));
    assert_eq!(ui.model().threads["thread-101"].draft, "draft");
}

#[test]
fn sidebar_order_matches_shared_keyboard_navigation_for_every_fold() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    for (toggle, count, headers) in [
        (folds::SETTLED, 384, ["Snoozed (128) ▾", "Settled (128) ▸"]),
        (folds::SNOOZED, 256, ["Snoozed (128) ▸", "Settled (128) ▸"]),
        (folds::SETTLED, 384, ["Snoozed (128) ▸", "Settled (128) ▾"]),
        (folds::SNOOZED, 512, ["Snoozed (128) ▾", "Settled (128) ▾"]),
    ] {
        assert!(ui.input("threads", Input::Open(toggle)));
        let m = ui.model();
        let ids: Vec<_> = m
            .thread_rows()
            .map(|row| format!("thread-{}", row.id))
            .collect();
        assert_eq!(ids.len(), count);
        assert_eq!(ids, m.groups.flattened(m.folds));
        let shown: Vec<_> = m
            .rows
            .items()
            .iter()
            .filter(|row| row.is_disclosure())
            .map(|row| row.primary_text().replace("  ", " "))
            .collect();
        assert_eq!(shown, headers);
    }
}

#[test]
fn sidebar_search_never_selects_an_unopened_match_by_default() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    let selected = |ui: &Session<Sidebar>| ui.node("threads").unwrap().selected;
    assert_eq!(selected(&ui), Some(0));
    assert!(ui.input("filter", Input::Edit("thread 10".into())));
    assert_eq!(ui.model().current, "thread-0");
    assert_eq!(selected(&ui), None);
    assert!(ui.input("filter", Input::Down));
    assert_eq!(selected(&ui), Some(10));
    assert!(ui.input("filter", Input::Down));
    assert_eq!(selected(&ui), Some(100));
    assert!(ui.input("draft", Input::Edit("still thread zero".into())));
    assert_eq!(selected(&ui), Some(100));
    assert!(ui.input("filter", Input::Edit("thread 100".into())));
    assert_eq!(selected(&ui), None);
    assert!(ui.input("filter", Input::Activate));
    assert_eq!(ui.model().current, "thread-100");
    assert_eq!(selected(&ui), Some(100));
    assert!(ui.input("filter", Input::Edit("thread 101".into())));
    assert_eq!(selected(&ui), None);
    assert!(ui.input("threads", Input::Open(101)));
    assert_eq!(ui.model().current, "thread-101");
    assert!(ui.input("filter", Input::Edit("no results".into())));
    assert!(!ui.input("filter", Input::Activate));
    assert!(ui.input("filter", Input::Cancel));
    assert_eq!(selected(&ui), Some(101));
    assert_eq!(ui.model().threads["thread-0"].draft, "still thread zero");
}

#[test]
fn sidebar_drafts_follow_thread_identity_through_filtering_and_folding() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
    assert!(ui.input("filter", Input::Edit("101: CAFÉ".into())));
    assert!(ui.find(Role::Label, "1 visible thread").is_some());
    assert!(ui.input("filter", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().current, "thread-101");
    let rows = ui.model().rows.clone();
    ui.input("draft", Input::Edit("draft".into()));
    assert!(
        !ui.model().rows.same_snapshot(&rows),
        "a first draft offers Discard draft"
    );
    let rows = ui.model().rows.clone();
    ui.input("draft", Input::Edit("draft 🍊".into()));
    assert!(ui.model().rows.same_snapshot(&rows));
    ui.input("filter", Input::Cancel);
    ui.input("threads", Input::Open(crate::folds::SETTLED));
    assert!(!ui.input("threads", Input::Open(101)));
    ui.input("threads", Input::Open(0));
    assert!(ui.model().threads["thread-0"].draft.is_empty());
    ui.input("threads", Input::Open(crate::folds::SETTLED));
    assert!(ui.input("threads", Input::Open(101)));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor {value, ..} if value == "draft 🍊")
    );
}

#[test]
fn desktop_session_keeps_room_for_nested_phone_requests_on_the_default_stack() {
    let bytes = std::mem::size_of::<crate::Sidebar>();
    assert!(
        bytes <= 16 * 1024,
        "desktop session exceeds the stack budget at {bytes} bytes"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn transcript_scrolls_at_the_pane_edge_with_centered_reading_width() {
    for preset in [
        details::ChatWidth::Comfortable,
        details::ChatWidth::Wide,
        details::ChatWidth::Full,
    ] {
        let mut model = Sidebar::fixture();
        model.layout.width = preset;
        model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
        let mut ui = Session::new(model, 1280., 740.);
        let check = |ui: &Session<Sidebar>, edge: f64| {
            let reply = ui.node("reply").unwrap();
            let composer = ui
                .backgrounds()
                .iter()
                .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS)
                .unwrap()
                .bounds;
            let Control::Document {
                style: Some(style), ..
            } = &reply.control
            else {
                panic!("expected styled conversation");
            };
            assert_eq!(
                reply.bounds.x + reply.bounds.width,
                edge,
                "transcript scrollbar ends inside the reading column"
            );
            let inset = f64::from(style.text_padding.unwrap().0);
            let margin = inset - f64::from(TRANSCRIPT_SIDE_PADDING);
            let max_width = preset.limit().map_or(reply.bounds.width, f64::from);
            let column = reply.bounds.width.min(max_width);
            assert!((reply.bounds.width - 2. * margin - column).abs() <= 1.);
            let composer_margin = (reply.bounds.width - composer.width) / 2.;
            assert!(composer_margin >= margin - 0.5);
            assert!((reply.bounds.x + composer_margin - composer.x).abs() <= 0.5);
            assert!((edge - composer_margin - (composer.x + composer.width)).abs() <= 0.5);
            if reply.bounds.width >= max_width + 40. {
                assert!((composer.width - column).abs() <= 0.5);
            }
        };
        check(&ui, 1280.);
        ui.resize(945., 740.);
        check(&ui, 945.);
        ui.resize(1280., 740.);
        assert!(ui.input("toggle", Input::Activate));
        check(&ui, 1280.);
        assert!(ui.input("toggle", Input::Activate));
        ui.dispatch(Action::Panel(panel::Event::Open(panel::Tool::Tasks)));
        assert!(ui.node("panel-resize").is_some());
        check(&ui, 1280. - f64::from(ui.model().panel.docked()));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn compact_transcript_and_status_clear_the_docked_sidebar_border() {
    let mut ui = Session::new(Sidebar::fixture(), 680., 720.);
    let shift = |ui: &Session<Sidebar>| {
        let Control::Document {
            style: Some(style), ..
        } = &ui.node("reply").expect("conversation").control
        else {
            panic!("missing transcript style")
        };
        style.text_shift
    };
    assert_eq!(shift(&ui), 1);
    ui.resize(1280., 720.);
    assert_eq!(shift(&ui), 0, "the wide column is already centered");
    ui.resize(680., 720.);
    assert!(ui.input("toggle", Input::Activate));
    assert_eq!(shift(&ui), 0, "no sidebar border to clear");
}

#[cfg(target_os = "macos")]
#[test]
fn compact_chat_transcript_uses_the_full_pane_before_text_padding() {
    let mut ui = Session::new(Sidebar::fixture(), 680., 720.);
    for width in [680., 710., 540., 680.] {
        ui.resize(width, 720.);
        if width < bruhs_models::logic::layout::SM_BREAKPOINT {
            assert!(ui.input("threads", Input::Open(101)));
        }
        let reply = ui.node("reply").expect("conversation");
        assert!(reply.bounds.width < f64::from(tokens::TRANSCRIPT_MAX_WIDTH));
        let Control::Document {
            style: Some(style), ..
        } = &reply.control
        else {
            panic!("missing transcript style")
        };
        assert_eq!(
            style.text_padding.unwrap().0,
            TRANSCRIPT_SIDE_PADDING,
            "Composer margins reduced the narrow transcript at {width}"
        );
        let composer = ui
            .backgrounds()
            .iter()
            .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS)
            .unwrap()
            .bounds;
        let left = composer.x - reply.bounds.x;
        let right = reply.bounds.x + reply.bounds.width - composer.x - composer.width;
        assert!(left > 0. && (left - right).abs() <= 1.);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn scrolled_messages_reach_the_header_and_keep_the_composer_gap() {
    let mut ui = Session::new(Sidebar::fixture(), 680., 720.);
    for width in [680., 1280.] {
        ui.resize(width, 720.);
        let reply = ui.node("reply").expect("conversation").bounds;
        let header = f64::from(details::TOOLBAR);
        assert!(
            (0. ..=1.).contains(&(reply.y - header)),
            "messages are cut off {} points below the header at {width}",
            reply.y - header
        );
        let composer = ui
            .backgrounds()
            .iter()
            .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS)
            .expect("composer")
            .bounds;
        assert_eq!(composer.y + composer.height, 720. - 12.);
    }
}
