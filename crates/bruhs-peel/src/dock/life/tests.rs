use super::*;
use peel::{Control, Input, Session};
use std::fs;

fn open(path: &Path, writable: bool) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.to_owned());
    model.dock.library.writable = writable;
    let mut ui = if cfg!(target_os = "macos") {
        Session::with_scroll_areas(model, 1280., 820.)
    } else {
        Session::new(model, 1280., 820.)
    };
    assert!(ui.input("draft", Input::Edit("Keep this draft".into())));
    launch(&mut ui);
    finish(&mut ui);
    ui
}

fn launch(ui: &mut Session<Sidebar>) {
    press(ui, "apps");
    assert!(ui.input("apps-list", Input::Open(7)));
    assert_eq!(ui.take_focus(), Some("life-chat"));
}
fn finish(ui: &mut Session<Sidebar>) {
    let mut jobs = ui
        .take_requests()
        .into_iter()
        .filter(|j| j.delay().is_none());
    let result = jobs
        .next()
        .expect("expected background operation")
        .run()
        .unwrap();
    assert!(jobs.next().is_none());
    assert!(ui.complete(result));
}
fn press(ui: &mut Session<Sidebar>, key: &str) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn field(ui: &Session<Sidebar>, key: &str) -> String {
    match &ui.node(key).unwrap().control {
        Control::Editor { value, .. } | Control::Field { value, .. } => value.clone(),
        _ => panic!("missing text field"),
    }
}
fn enter(ui: &mut Session<Sidebar>, values: &[&str]) {
    for (i, value) in values.iter().enumerate() {
        assert!(ui.input(INPUTS[i], Input::Edit((*value).into())));
        press(ui, INPUTS[i]);
        if i + 1 < values.len() {
            assert_eq!(ui.take_focus(), Some(INPUTS[i + 1]));
        }
    }
    finish(ui);
}
fn first(ui: &mut Session<Sidebar>) {
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("expected life records")
    };
    assert!(ui.input(LIST, Input::Open(rows.items()[0].id)));
}
fn action_of(ui: &Session<Sidebar>, key: &str) -> Action {
    let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
        panic!("expected button")
    };
    action.clone()
}
#[test]
fn life_forms_keep_invalid_drafts_switch_domains_and_reopen_after_guarded_edits() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-account");
    enter(&mut ui, &["Checking", "invalid"]);
    assert!(ui.node("life-notice").is_some());
    assert_eq!(field(&ui, "life-second"), "invalid");
    assert!(!path.exists());
    press(&mut ui, "life-health");
    ui.resize(390., 620.);
    enter(&mut ui, &["Walk", "30"]);
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(field(&ui, FIRST), "");
    let restored = storage::read(&path).unwrap();
    assert_eq!(restored.health.workouts[0].duration_minutes, 30);
    press(&mut ui, "life-habit");
    enter(&mut ui, &["Stretch"]);
    first(&mut ui);
    press(&mut ui, "life-action");
    finish(&mut ui);
    assert_eq!(
        storage::read(&path).unwrap().health.habits[0]
            .completion_days
            .len(),
        1
    );
    press(&mut ui, "life-finance");
    press(&mut ui, "life-account");
    assert_eq!(field(&ui, FIRST), "Checking");
    assert_eq!(field(&ui, "life-second"), "invalid");
    assert!(ui.input("life-second", Input::Edit("12.45".into())));
    press(&mut ui, "life-save");
    assert!(!ui.input("life-save", Input::Activate));
    finish(&mut ui);
    assert_eq!(
        storage::read(&path).unwrap().finance.accounts[0].balance_minor,
        1245
    );
    first(&mut ui);
    let stale = action_of(&ui, "life-action");
    press(&mut ui, "life-csv");
    assert!(ui.input(FIRST, Input::Edit("Market, Fruit, -5.22".into())));
    press(&mut ui, "life-save");
    finish(&mut ui);
    press(&mut ui, "life-spend");
    first(&mut ui);
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "life-action");
    finish(&mut ui);
    let data = storage::read(&path).unwrap();
    assert!(data.finance.transactions.is_empty());
    assert_eq!(data.finance.accounts.len(), 1);
    assert_eq!(data.health.workouts.len(), 1);
    press(&mut ui, "life-chat");
    assert_eq!(field(&ui, "draft"), "Keep this draft");
    assert!(ui.model().dock.life.data.is_none());
}

#[test]
fn life_agent_access_is_explicit_redacted_and_revalidated_on_disk() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-account");
    enter(&mut ui, &["Private account", "78.25"]);
    press(&mut ui, "life-ask");
    finish(&mut ui);
    assert!(ui.node("life-notice").is_some());
    press(&mut ui, "life-privacy");
    assert!(!ui.input("life-amounts", Input::Activate));
    press(&mut ui, "life-access");
    finish(&mut ui);
    press(&mut ui, "life-ask");
    finish(&mut ui);
    let draft = field(&ui, "draft");
    assert!(draft.starts_with("Keep this draft\n\n"));
    assert!(draft.contains("[amount redacted]"));
    assert!(!draft.contains("78.25"));
    launch(&mut ui);
    finish(&mut ui);
    press(&mut ui, "life-amounts");
    finish(&mut ui);
    let old = storage::read(&path).unwrap();
    assert!(old.finance.privacy.reveal_exact_amounts_to_agent);
    press(&mut ui, "life-ask");
    let mut changed = old.clone();
    changed.finance.privacy = Default::default();
    storage::save(&path, &old, &changed).unwrap();
    finish(&mut ui);
    assert!(ui.node("life-notice").is_some());
    press(&mut ui, "life-chat");
    assert_eq!(field(&ui, "draft"), draft);
}

#[test]
fn life_stale_access_cannot_overwrite_external_data_and_readers_cannot_save() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    let mut other = open(&path, true);
    press(&mut ui, "life-privacy");
    for key in ["life-access", "life-amounts", "life-access"] {
        press(&mut ui, key);
        finish(&mut ui);
    }
    assert!(
        !storage::read(&path)
            .unwrap()
            .finance
            .privacy
            .reveal_exact_amounts_to_agent
    );
    press(&mut other, "life-health");
    enter(&mut other, &["Swim", "50"]);
    assert_eq!(field(&other, FIRST), "Swim");
    assert!(other.node("life-notice").is_some());
    press(&mut other, "life-refresh");
    finish(&mut other);
    assert_eq!(field(&other, FIRST), "Swim");
    press(&mut other, "life-save");
    finish(&mut other);
    let prior = fs::read(&path).unwrap();
    let mut reader = open(&path, false);
    press(&mut reader, "life-health");
    assert!(reader.node("life-save").is_none());
    assert!(reader.node(LIST).is_some());
    press(&mut reader, "life-privacy");
    assert!(reader.node("life-access").is_none());
    assert_eq!(fs::read(&path).unwrap(), prior);
}

#[test]
fn life_observations_can_be_dismissed_and_provider_details_are_read_only() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    enter(&mut ui, &["Cafe", "20", "Dining"]);
    press(&mut ui, "life-budget");
    enter(&mut ui, &["Dining", "10"]);
    press(&mut ui, "life-insights");
    first(&mut ui);
    assert!(ui.node("life-detail").is_some());
    press(&mut ui, "life-action");
    finish(&mut ui);
    press(&mut ui, "life-refresh");
    finish(&mut ui);
    assert!(ui.node("life-empty").is_some());
    let before = fs::read(&path).unwrap();
    for section in ["life-finance", "life-health"] {
        press(&mut ui, section);
        press(&mut ui, "life-providers");
        first(&mut ui);
        assert!(ui.node("life-detail").is_some());
        assert!(ui.node("life-action").is_none());
        assert!(ui.take_requests().is_empty());
    }
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn short_desktop_keeps_life_records_and_actions_reachable_during_resize() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = open(&root.path().join("workspace.json"), true);
    enter(&mut ui, &["Market", "12.45", "Fruit"]);
    first(&mut ui);
    for (width, height) in [(390., 520.), (540., 580.), (900., 420.), (1280., 820.)] {
        ui.resize(width, height);
        for key in [
            LIST,
            "life-action",
            "life-detail",
            "life-save",
            FIRST,
            "life-third",
        ] {
            let node = ui.node(key).unwrap();
            let rect = node.bounds;
            if let Some(area) = node.scroll {
                let scroll = ui.scroll_areas().iter().find(|s| s.key == area).unwrap();
                assert_eq!(area, "life-dashboard");
                assert!(scroll.viewport.y + scroll.viewport.height <= height + 0.1);
                assert!(rect.height <= scroll.viewport.height);
                assert!(rect.y >= 0. && rect.y + rect.height <= scroll.content_height + 0.1);
            }
            assert!(
                rect.height >= 24. && rect.y + rect.height <= height + 0.1,
                "{width}x{height} {key} {rect:?}"
            );
        }
    }
}

#[test]
fn life_csv_review_keeps_the_local_import_instructions_and_example_visible() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = open(&root.path().join("workspace.json"), true);
    press(&mut ui, "life-csv");
    for (width, height) in [(390., 520.), (540., 580.), (900., 420.), (1280., 820.)] {
        ui.resize(width, height);
        let help = ui.node("life-summary").unwrap();
        let summary = help.bounds;
        let minimum = if help.scroll == Some("life-dashboard") && summary.width >= 930. {
            36.
        } else {
            54.
        };
        assert!(
            summary.height >= minimum,
            "Local import instructions clipped at {width}x{height}: {summary:?}"
        );
        let editor = ui.node(FIRST).unwrap();
        assert_eq!(editor.control.name(), "Coffee, Food, -5.25, client meeting");
        assert_eq!(
            editor.control.accessibility_label(),
            Some("Finance CSV rows")
        );
        let save = ui.node("life-save").unwrap();
        let submit = save.bounds;
        let limit = if let Some(key) = save.scroll {
            assert_eq!(key, "life-dashboard");
            let area = ui.scroll_areas().iter().find(|s| s.key == key).unwrap();
            assert!(area.viewport.y + area.viewport.height <= height + 0.1);
            assert!(submit.y + submit.height - summary.y <= area.viewport.height);
            area.content_height
        } else {
            height
        };
        assert!(submit.height >= 30. && submit.y + submit.height <= limit + 0.1);
    }
}

#[test]
fn life_csv_review_exposes_imported_transactions_without_switching_sections() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-csv");
    let csv = "Coffee, Food, -5.25, client meeting\nRent, Home, -1200";
    assert!(ui.input(FIRST, Input::Edit(csv.into())));
    press(&mut ui, "life-save");
    finish(&mut ui);
    assert_eq!(field(&ui, FIRST), "");
    assert_eq!(ui.take_focus(), Some(FIRST));
    let records = &ui.model().dock.life.records;
    assert_eq!(
        records.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["Coffee", "Rent"],
        "The CSV import view hides the saved transactions"
    );
    first(&mut ui);
    assert!(ui.node("life-detail").is_some());
    let Control::Document { text, .. } = &ui.node("life-summary").unwrap().control else {
        panic!("missing import instructions");
    };
    assert!(text.text().ends_with("Nothing is uploaded."));
    let stale = action_of(&ui, "life-action");
    press(&mut ui, "life-health");
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "life-finance");
    press(&mut ui, "life-csv");
    first(&mut ui);
    press(&mut ui, "life-action");
    finish(&mut ui);
    let data = storage::read(&path).unwrap();
    assert_eq!(data.finance.transactions.len(), 1);
    assert_eq!(data.finance.transactions[0].merchant, "Rent");
}

#[test]
fn life_csv_review_announces_invalid_rows_and_result_once_without_draft_contents() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = open(&root.path().join("workspace.json"), true);
    press(&mut ui, "life-csv");
    ui.take_announcements();
    for (entry, message, retained) in [
        ("Personal", "No valid CSV rows found.", "Personal"),
        (
            "Coffee, Food, -5.25\nRent, Home, -1200",
            "Imported 2 transactions locally.",
            "",
        ),
    ] {
        assert!(ui.input(FIRST, Input::Edit(entry.into())));
        press(&mut ui, "life-save");
        finish(&mut ui);
        assert_eq!(field(&ui, FIRST), retained);
        assert_eq!(ui.take_focus(), Some(FIRST));
        assert_eq!(ui.take_announcements(), [message], "CSV result was silent");
        ui.resize(390., 520.);
        assert!(ui.take_announcements().is_empty());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn life_primary_entry_follows_the_domain_and_preserves_unsubmitted_forms() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    assert!(
        ui.node("life-primary-entry").is_some(),
        "Life lacks its primary entry action"
    );
    assert!(ui.input(FIRST, Input::Edit("Market".into())));
    press(&mut ui, "life-csv");
    assert!(ui.input(FIRST, Input::Edit("Coffee, Food, -5.25".into())));
    press(&mut ui, "life-privacy");
    let stale = action_of(&ui, "life-primary-entry");
    press(&mut ui, "life-primary-entry");
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(field(&ui, FIRST), "Market");
    press(&mut ui, "life-csv");
    assert_eq!(field(&ui, FIRST), "Coffee, Food, -5.25");
    press(&mut ui, "life-health");
    press(&mut ui, "life-sleep");
    assert!(ui.input(FIRST, Input::Edit("7".into())));
    ui.dispatch(stale);
    assert_eq!(field(&ui, FIRST), "7");
    assert_eq!(ui.node("life-title").unwrap().control.name(), "Health");
    assert_eq!(
        ui.node("life-primary-entry").unwrap().control.name(),
        "Log workout"
    );
    press(&mut ui, "life-providers");
    press(&mut ui, "life-primary-entry");
    assert_eq!(ui.model().dock.life.kind, Kind::Workout);
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(ui.take_requests().is_empty());
    assert!(open(&path, false).node("life-primary-entry").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn life_header_keeps_domain_switches_and_actions_reachable_beside_window_buttons() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut model = Sidebar::fixture();
    model.title_inset = 88;
    model.dock.library.source = Some(root.path().join("workspace.json"));
    model.dock.library.writable = true;
    let mut ui = Session::with_scroll_areas(model, 1280., 820.);
    launch(&mut ui);
    finish(&mut ui);
    for width in [320., 390., 478., 480., 540., 640., 760., 992., 1280.] {
        ui.resize(width, 640.);
        for key in [
            "life-title",
            "life-finance",
            "life-health",
            "life-primary-entry",
            "life-ask",
            "life-refresh",
            "life-chat",
        ] {
            let bounds = ui
                .node(key)
                .expect("missing Life navigation control")
                .bounds;
            // The title is text, not a target. It keeps its line's height.
            let height = if key == "life-title" { 20. } else { 24. };
            assert!(
                bounds.x >= 0.
                    && bounds.x + bounds.width <= width + 0.1
                    && bounds.width >= 28.
                    && bounds.height >= height,
                "Life navigation {key} inaccessible at {width}: {bounds:?}"
            );
        }
        let title = ui.node("life-title").unwrap();
        let minimum = if title.control.name() == "Life" {
            55.
        } else {
            90.
        };
        assert!(
            title.bounds.width >= minimum,
            "Life heading clipped at {width}: {:?}",
            title.bounds
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn life_transaction_row_actions_follow_the_target_and_reject_replaced_rows() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-csv");
    let csv = "Coffee, Food, -5.25\nCoffee, Travel, -12";
    assert!(ui.input(FIRST, Input::Edit(csv.into())));
    press(&mut ui, "life-save");
    finish(&mut ui);
    let ids = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
            panic!("expected imported transactions")
        };
        assert!(
            rows.items()[1].cell_commands.is_some(),
            "No accessible delete action on the transaction row"
        );
        assert!(rows.items()[1]
            .trailing
            .as_deref()
            .unwrap()
            .contains("12.00"));
        [rows.items()[0].id, rows.items()[1].id]
    };
    let old = ids(&ui);
    press(&mut ui, "life-refresh");
    finish(&mut ui);
    assert!(!ui.input(LIST, Input::ContextMenu(old[1], "life-delete-record")));
    assert!(ui.take_requests().is_empty());
    let current = ids(&ui);
    assert!(ui.input(LIST, Input::Open(current[0])));
    assert!(ui.input(LIST, Input::ContextMenu(current[1], "life-delete-record")));
    assert!(!ui.input(LIST, Input::ContextMenu(current[1], "life-delete-record")));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(ui.model().dock.life.selected, Some(0));
    assert!(ui.node("life-detail").is_some());
    let data = storage::read(&path).unwrap();
    assert_eq!(data.finance.transactions.len(), 1);
    assert_eq!(data.finance.transactions[0].category, "Food");
    assert_eq!(data.finance.transactions[0].amount_minor, -525);
    let mut reader = open(&path, false);
    let Control::List { rows, .. } = &reader.node(LIST).unwrap().control else {
        panic!("saved transactions")
    };
    let item = &rows.items()[0];
    assert!(item.cell_commands.is_none());
    assert!(!reader.input(LIST, Input::ContextMenu(item.id, "life-delete-record")));
    assert!(reader.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn life_overview_keeps_domain_totals_and_privacy_state_beside_the_form() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    assert!(
        ui.node("life-access").is_some(),
        "No visible privacy state beside the ledger"
    );
    press(&mut ui, "life-account");
    enter(&mut ui, &["Checking", "70.45"]);
    assert!(ui
        .node("life-value-1")
        .unwrap()
        .control
        .name()
        .contains("70.45"));
    let access = |ui: &Session<Sidebar>| ui.node("life-access").unwrap().control.toggled();
    assert_eq!(access(&ui), Some(false));
    assert!(!ui.input("life-amounts", Input::Activate));
    assert!(ui.input(FIRST, Input::Edit("Unsent".into())));
    press(&mut ui, "life-access");
    finish(&mut ui);
    assert_eq!(access(&ui), Some(true));
    assert_eq!(
        ui.node("life-amounts").unwrap().control.toggled(),
        Some(false)
    );
    assert_eq!(field(&ui, FIRST), "Unsent");
    let stale = action_of(&ui, "life-amounts");
    press(&mut ui, "life-health");
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert_eq!(access(&ui), Some(false));
    assert!(ui.node("life-amounts").is_none());
    enter(&mut ui, &["Walk", "30"]);
    assert_eq!(ui.node("life-value-1").unwrap().control.name(), "1");
    press(&mut ui, "life-finance");
    assert_eq!(access(&ui), Some(true));
    ui.resize(390., 520.);
    press(&mut ui, "life-privacy");
    assert_eq!(access(&ui), Some(true));
    press(&mut ui, "life-amounts");
    finish(&mut ui);
    assert_eq!(
        ui.node("life-amounts").unwrap().control.toggled(),
        Some(true)
    );
    press(&mut ui, "life-access");
    finish(&mut ui);
    ui.resize(1280., 820.);
    assert_eq!(access(&ui), Some(false));
    assert_eq!(
        ui.node("life-amounts").unwrap().control.toggled(),
        Some(false)
    );
    let data = storage::read(&path).unwrap();
    assert!(!data.finance.privacy.reveal_exact_amounts_to_agent);
    assert!(!data.health.privacy.allow_agent_context);
    assert!(open(&path, false).node("life-access").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn life_visible_privacy_toggles_save_from_insights_and_providers() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-insights");
    assert!(
        ui.node("life-access").is_some(),
        "No privacy switch alongside Life observations"
    );
    press(&mut ui, "life-access");
    assert!(
        ui.node("life-status").is_some(),
        "Visible privacy switch failed to start a save"
    );
    finish(&mut ui);
    assert!(
        storage::read(&path)
            .unwrap()
            .finance
            .privacy
            .allow_agent_context
    );
    assert_eq!(ui.take_focus(), Some("life-access"));
    let stale = action_of(&ui, "life-amounts");
    press(&mut ui, "life-providers");
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "life-amounts");
    finish(&mut ui);
    assert!(
        storage::read(&path)
            .unwrap()
            .finance
            .privacy
            .reveal_exact_amounts_to_agent
    );
    assert_eq!(ui.take_focus(), Some("life-amounts"));
    press(&mut ui, "life-health");
    press(&mut ui, "life-insights");
    press(&mut ui, "life-access");
    finish(&mut ui);
    let data = storage::read(&path).unwrap();
    assert!(data.health.privacy.allow_agent_context);
    assert!(data.finance.privacy.reveal_exact_amounts_to_agent);
    press(&mut ui, "life-providers");
    press(&mut ui, "life-access");
    finish(&mut ui);
    assert!(
        !storage::read(&path)
            .unwrap()
            .health
            .privacy
            .allow_agent_context
    );
}

#[cfg(target_os = "macos")]
#[test]
fn life_finance_cards_keep_both_drafts_and_target_the_right_ledger() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    let peer = "life-peer-first";
    assert!(
        ui.node(peer).is_some(),
        "Accounts are missing beside Transactions"
    );
    let left = ui.node(FIRST).unwrap().bounds;
    let right = ui.node(peer).unwrap().bounds;
    assert!(left.x + left.width < right.x && (left.y - right.y).abs() < 2.);
    assert!(ui.input(FIRST, Input::Edit("Grocer".into())));
    assert!(ui.input(peer, Input::Edit("Checking".into())));
    press(&mut ui, peer);
    assert_eq!(ui.take_focus(), Some("life-peer-second"));
    assert!(ui.input("life-peer-second", Input::Edit("125.45".into())));
    let stale = action_of(&ui, "life-peer-save");
    ui.resize(540., 580.);
    assert!(ui.node(peer).is_none());
    assert_eq!(field(&ui, FIRST), "Grocer");
    ui.resize(1280., 820.);
    assert_eq!(field(&ui, peer), "Checking");
    press(&mut ui, "life-peer-second");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(field(&ui, FIRST), "");
    assert_eq!(field(&ui, peer), "Grocer");
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("life-peer-second", Input::Edit("4.25".into())));
    assert!(ui.input("life-peer-third", Input::Edit("Food".into())));
    press(&mut ui, "life-peer-save");
    finish(&mut ui);
    let data = storage::read(&path).unwrap();
    assert_eq!(data.finance.accounts[0].balance_minor, 12545);
    assert_eq!(data.finance.transactions[0].merchant, "Grocer");
    let other = "life-peer-records";
    let id = |ui: &Session<Sidebar>, key| {
        let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
            panic!("expected ledger rows")
        };
        rows.items()[0].id
    };
    let account = id(&ui, other);
    assert_ne!(account, id(&ui, LIST));
    assert!(ui.input(other, Input::Open(account)));
    assert!(ui.node("life-detail").is_some());
    assert_eq!(id(&ui, LIST), ui.model().dock.life.first);
    let txn = id(&ui, other);
    assert!(!ui.input(other, Input::ContextMenu(account, "life-delete-record")));
    assert!(ui.input(other, Input::ContextMenu(txn, "life-delete-record")));
    finish(&mut ui);
    let data = storage::read(&path).unwrap();
    assert_eq!(data.finance.accounts[0].name, "Checking");
    assert!(data.finance.transactions.is_empty());
    assert!(ui.node("life-detail").is_some());
    assert!(open(&path, false).node(peer).is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn finance_dashboard_saves_independent_forms_and_keeps_the_transaction_draft() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.clone());
    model.dock.library.writable = true;
    let mut ui = Session::with_scroll_areas(model, 1280., 820.);
    launch(&mut ui);
    finish(&mut ui);
    assert!(
        ui.node("life-budget-category").is_some(),
        "Budget entry missing from the transaction dashboard"
    );
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == "life-dashboard")
        .expect("scrollable Finance overview");
    assert!(area.content_height > area.viewport.height);
    assert!(ui.input(FIRST, Input::Edit("Grocer".into())));
    assert!(ui.input("life-import-rows", Input::Edit("Coffee,Food,-5.25".into())));
    let stale = action_of(&ui, "life-import-save");
    for (name, amount, title, value) in [
        ("life-budget-category", "life-budget-limit", "Food", "400"),
        (
            "life-income-name",
            "life-income-amount",
            "Salary",
            "2500.50",
        ),
        ("life-holding-symbol", "life-holding-value", "ABC", "200.01"),
    ] {
        assert!(ui.input(name, Input::Edit(title.into())));
        press(&mut ui, name);
        assert_eq!(ui.take_focus(), Some(amount));
        assert!(ui.input(amount, Input::Edit("invalid".into())));
        press(&mut ui, amount);
        finish(&mut ui);
        assert!(ui.node("life-notice").is_some());
        assert_eq!(field(&ui, name), title);
        assert_eq!(field(&ui, amount), "invalid");
        assert!(ui.input(amount, Input::Edit(value.into())));
        press(&mut ui, amount);
        finish(&mut ui);
        assert_eq!(ui.take_focus(), Some(name));
        assert_eq!(field(&ui, name), "");
        assert_eq!(field(&ui, FIRST), "Grocer");
        assert_eq!(field(&ui, "life-import-rows"), "Coffee,Food,-5.25");
    }
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    ui.resize(520., 540.);
    assert!(ui.node("life-import-rows").is_none());
    press(&mut ui, "life-csv");
    assert_eq!(field(&ui, FIRST), "Coffee,Food,-5.25");
    press(&mut ui, "life-spend");
    ui.resize(1280., 820.);
    press(&mut ui, "life-import-save");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("life-import-rows"));
    assert_eq!(field(&ui, "life-import-rows"), "");
    assert_eq!(field(&ui, FIRST), "Grocer");
    let data = storage::read(&path).unwrap().finance;
    assert_eq!(data.budgets[0].monthly_limit_minor, 40000);
    assert_eq!(data.income_streams[0].expected_monthly_minor, 250050);
    assert_eq!(data.holdings[0].current_value_minor, 20001);
    assert_eq!(data.transactions.len(), 1);
    assert_eq!(data.transactions[0].amount_minor, -525);
    let saved = open(&path, false);
    for key in [
        "life-budget-category",
        "life-income-name",
        "life-holding-symbol",
        "life-import-save",
    ] {
        assert!(saved.node(key).is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn finance_dashboard_explains_local_import_and_disconnected_bank_access() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path);
    model.dock.library.writable = true;
    let mut ui = Session::with_scroll_areas(model, 1152., 780.);
    launch(&mut ui);
    finish(&mut ui);
    assert!(ui.node("life-import-rows").is_some());
    assert!(
        ui.node("life-source-title").is_some(),
        "Finance sources are missing below the CSV editor"
    );
    let caption = |key| {
        let Control::Label { text, .. } = &ui.node(key).unwrap().control else {
            panic!("expected visible source text")
        };
        text.to_string()
    };
    assert_eq!(caption("life-source-title"), "Finance sources");
    for (source, (name, state, privacy, status)) in
        bruhs_models::finance_provider_adapters().into_iter().zip([
            (
                "life-manual-name",
                "life-manual-status",
                "life-manual-privacy",
                "Local",
            ),
            (
                "life-import-name",
                "life-import-status",
                "life-import-privacy",
                "Available",
            ),
            (
                "life-bank-name",
                "life-bank-status",
                "life-bank-privacy",
                "Disconnected",
            ),
        ])
    {
        assert_eq!(caption(name), source.name);
        assert_eq!(caption(state), status);
        assert_eq!(caption(privacy), source.privacy_note);
    }
    press(&mut ui, "life-privacy");
    assert!(ui.node("life-source-title").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn finance_csv_tab_keeps_the_dashboard_during_import_and_transaction_review() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    assert!(ui.input(FIRST, Input::Edit("Orchard".into())));
    assert!(ui.input("life-peer-first", Input::Edit("Checking".into())));
    let csv = "Coffee, Food, -5.25, client meeting\nRent, Home, -1200";
    assert!(ui.input("life-import-rows", Input::Edit(csv.into())));
    let stale = action_of(&ui, "life-import-save");
    press(&mut ui, "life-csv");
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(field(&ui, FIRST), csv);
    assert_eq!(
        ui.node(FIRST).unwrap().scroll,
        Some("life-dashboard"),
        "CSV import detached the editor from the Finance dashboard"
    );
    let cards = |ui: &Session<Sidebar>| {
        for key in [
            "life-ledger-title",
            "life-peer-first",
            "life-budget-category",
            "life-income-name",
            "life-holding-symbol",
            "life-summary",
            FIRST,
            "life-save",
            "life-source-title",
        ] {
            assert_eq!(
                ui.node(key).unwrap().scroll,
                Some("life-dashboard"),
                "{key}"
            );
        }
        assert!(ui.node("life-import-rows").is_none());
        assert!(ui.node("life-import-save").is_none());
        assert_eq!(field(ui, "life-peer-first"), "Checking");
        assert_eq!(
            ui.node("life-access").unwrap().control.toggled(),
            Some(false)
        );
    };
    cards(&ui);
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input(FIRST, Input::Edit("Personal".into())));
    press(&mut ui, "life-save");
    finish(&mut ui);
    assert_eq!(field(&ui, FIRST), "Personal");
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(ui.take_announcements(), ["No valid CSV rows found."]);
    cards(&ui);
    assert!(!path.exists());
    ui.resize(540., 580.);
    assert!(ui.node("life-peer-first").is_none());
    assert_eq!(field(&ui, FIRST), "Personal");
    assert!(ui.input(FIRST, Input::Edit(csv.into())));
    ui.resize(1280., 900.);
    assert_eq!(field(&ui, FIRST), csv);
    press(&mut ui, "life-save");
    assert!(!ui.input("life-save", Input::Activate));
    finish(&mut ui);
    assert_eq!(
        ui.take_announcements(),
        ["Imported 2 transactions locally."]
    );
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(field(&ui, FIRST), "");
    first(&mut ui);
    cards(&ui);
    for key in [LIST, "life-action", "life-detail"] {
        assert_eq!(ui.node(key).unwrap().scroll, Some("life-dashboard"));
    }
    let area = ui
        .scroll_areas()
        .iter()
        .find(|a| a.key == "life-dashboard")
        .unwrap();
    let sources = ui.node("life-source-title").unwrap().bounds;
    assert!(sources.y > area.viewport.height);
    assert!(sources.y + sources.height <= area.content_height);
    assert_eq!(storage::read(&path).unwrap().finance.transactions.len(), 2);
    press(&mut ui, "life-spend");
    assert_eq!(field(&ui, FIRST), "Orchard");
    assert_eq!(field(&ui, "life-import-rows"), "");
}

#[cfg(target_os = "macos")]
#[test]
fn finance_csv_tab_disambiguates_manual_entries_from_unsubmitted_imports() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-csv");
    assert!(ui.input(FIRST, Input::Edit("Coffee, Food, -5.25".into())));
    assert!(
        ui.node("life-spend-merchant").is_some(),
        "Manual transaction fields disappeared during CSV review"
    );
    for (key, text, next) in [
        ("life-spend-merchant", "Orchard", "life-spend-amount"),
        ("life-spend-amount", "8.95", "life-spend-category"),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
        press(&mut ui, key);
        assert_eq!(ui.take_focus(), Some(next));
    }
    assert!(ui.input("life-spend-category", Input::Edit("Fruit".into())));
    let stale = action_of(&ui, "life-spend-save");
    press(&mut ui, "life-spend-category");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("life-spend-merchant"));
    assert_eq!(field(&ui, "life-spend-merchant"), "");
    assert_eq!(field(&ui, FIRST), "Coffee, Food, -5.25");
    let data = storage::read(&path).unwrap().finance;
    assert_eq!(data.transactions.len(), 1);
    assert_eq!(data.transactions[0].merchant, "Orchard");
    assert_eq!(data.transactions[0].amount_minor, -895);
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    let before = fs::read(&path).unwrap();
    let mut reader = open(&path, false);
    press(&mut reader, "life-csv");
    assert!(reader.node("life-summary").is_some());
    assert!(reader.node(LIST).is_some());
    for key in [
        FIRST,
        "life-save",
        "life-spend-save",
        "life-peer-save",
        "life-import-save",
    ] {
        assert!(reader.node(key).is_none());
    }
    assert!(reader.take_requests().is_empty());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[cfg(target_os = "macos")]
#[test]
fn finance_sources_reserve_three_lines_for_bank_privacy_at_the_dashboard_breakpoint() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = open(&root.path().join("workspace.json"), true);
    for width in [1140., 1152., 1280.] {
        ui.resize(width, 780.);
        let privacy = ui.node("life-bank-privacy").expect("bank privacy").bounds;
        let status = ui.node("life-bank-status").unwrap().bounds;
        assert!(status.y + status.height <= privacy.y);
        assert!(
            privacy.height >= 3. * 18.,
            "Bank privacy can lose its last line at {width}: {privacy:?}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn finance_review_viewport_shows_import_and_source_statuses_from_the_transaction_card() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = open(&root.path().join("workspace.json"), true);
    ui.resize(1280., 900.);
    press(&mut ui, "life-csv");
    let csv = "Coffee, Food, -5.25, client meeting\nRent, Home, -1200";
    assert!(ui.input(FIRST, Input::Edit(csv.into())));
    press(&mut ui, "life-save");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(
        ui.take_announcements(),
        ["Imported 2 transactions locally."]
    );
    let area = ui
        .scroll_areas()
        .iter()
        .find(|a| a.key == "life-dashboard")
        .unwrap();
    let top = ui.node("life-ledger-title").unwrap().bounds.y - 13.;
    for key in [
        "life-save",
        "life-manual-status",
        "life-import-status",
        "life-bank-status",
    ] {
        let node = ui.node(key).unwrap();
        let rect = node.bounds;
        assert_eq!(node.scroll, Some(area.key));
        assert!(
            rect.y >= top && rect.y + rect.height <= top + area.viewport.height + 0.1,
            "Finance review clips {key} when aligned to Transactions: {rect:?} top={top} viewport={:?}",
            area.viewport
        );
    }
    let notice = ui.node("life-notice").unwrap();
    assert!(notice.scroll.is_none());
    assert!(notice.bounds.height >= 28.);
    for width in [1140., 1152., 1280.] {
        ui.resize(width, 900.);
        let area = ui
            .scroll_areas()
            .iter()
            .find(|a| a.key == "life-dashboard")
            .unwrap();
        for key in [
            "life-refresh",
            "life-chat",
            "life-ask",
            "life-primary-entry",
            "life-entries",
            "life-privacy",
            "life-insights",
            "life-providers",
            "life-spend",
            "life-account",
            "life-budget",
            "life-income",
            "life-holding",
            "life-csv",
        ] {
            let node = ui.node(key).unwrap();
            let rect = node.bounds;
            let visible = if node.scroll.is_some() {
                area.viewport
            } else {
                ui.bounds()
            };
            assert!(
                rect.width >= 24.
                    && rect.height >= 24.
                    && rect.x >= 0.
                    && rect.x + rect.width <= visible.width + 0.1
                    && rect.y >= 0.
                    && rect.y + rect.height <= visible.height + 0.1,
                "{key} at {width}: {rect:?}"
            );
        }
        assert!(ui.node("life-title").unwrap().bounds.width >= 90.);
    }
    ui.resize(540., 580.);
    assert!(ui.scroll_areas().iter().all(|a| a.key != "life-dashboard"));
    assert!(ui.node("life-summary").unwrap().bounds.height >= 54.);
    assert!(ui.node("life-notice").unwrap().bounds.height >= 46.);
    ui.resize(1280., 900.);
    press(&mut ui, "life-account");
    assert_eq!(ui.take_focus(), Some(FIRST));
    press(&mut ui, "life-privacy");
    assert!(ui.node("life-privacy-text").is_some());
    press(&mut ui, "life-chat");
    assert_eq!(field(&ui, "draft"), "Keep this draft");
}

#[cfg(target_os = "macos")]
#[test]
fn finance_feedback_dismissal_only_clears_the_current_result_and_returns_to_the_editor() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    assert!(ui.node("life-notice-dismiss").is_none());
    press(&mut ui, "life-csv");
    assert!(ui.input(FIRST, Input::Edit("Personal".into())));
    press(&mut ui, "life-save");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(
        ui.node("life-notice-dismiss").is_some(),
        "No Dismiss action for the current CSV result"
    );
    let stale = action_of(&ui, "life-notice-dismiss");
    ui.resize(540., 580.);
    let button = ui.node("life-notice-dismiss").unwrap();
    assert!(button.bounds.height >= 24. && button.bounds.width >= 64.);
    assert_eq!(button.control.name(), "Dismiss");
    press(&mut ui, "life-notice-dismiss");
    assert!(ui.node("life-notice").is_none());
    assert!(ui.node("life-notice-dismiss").is_none());
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert_eq!(field(&ui, FIRST), "Personal");
    assert!(ui.take_requests().is_empty() && !path.exists());
    ui.resize(1280., 900.);
    press(&mut ui, "life-save");
    finish(&mut ui);
    ui.dispatch(stale);
    assert!(ui.node("life-notice").is_some());
    press(&mut ui, "life-notice-dismiss");
    assert_eq!(ui.take_focus(), Some(FIRST));
    press(&mut ui, "life-spend");
    assert!(ui.input(FIRST, Input::Edit("Retain transaction".into())));
    assert!(ui.input("life-import-rows", Input::Edit("Cafe, Food, -1".into())));
    press(&mut ui, "life-import-save");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("life-import-rows"));
    let before = fs::read(&path).unwrap();
    press(&mut ui, "life-notice-dismiss");
    assert_eq!(ui.take_focus(), Some("life-import-rows"));
    assert_eq!(field(&ui, FIRST), "Retain transaction");
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[cfg(target_os = "macos")]
#[test]
fn finance_feedback_inline_observations_dismiss_only_the_reviewed_item_and_keep_ledger_state() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    assert!(
        ui.node("life-observation-empty").is_some(),
        "Missing observations card after Finance sources"
    );
    enter(&mut ui, &["Cafe", "20", "Dining"]);
    press(&mut ui, "life-budget");
    enter(&mut ui, &["Dining", "10"]);
    press(&mut ui, "life-spend");
    first(&mut ui);
    assert!(ui.input(FIRST, Input::Edit("Keep my draft".into())));
    let list = "life-observations";
    let dismiss = "life-observation-dismiss";
    let current = |ui: &Session<Sidebar>| {
        let node = ui.node(list).unwrap();
        assert_eq!(node.scroll, Some("life-dashboard"));
        assert!(node.bounds.y > ui.node("life-bank-privacy").unwrap().bounds.y);
        let Control::List { rows, .. } = &node.control else {
            panic!("observations")
        };
        assert_eq!(rows.items().len(), 1);
        let item = &rows.items()[0];
        assert!(item.label.contains("Dining") && item.label.contains("200%"));
        assert!(item
            .detail
            .as_ref()
            .unwrap()
            .contains("Review the recent entries"));
        item.id
    };
    let before = storage::read(&path).unwrap();
    let old = current(&ui);
    ui.resize(540., 580.);
    assert!(ui.node(list).is_none() && ui.node("life-insights").is_some());
    ui.resize(1280., 900.);
    assert_eq!(field(&ui, FIRST), "Keep my draft");
    press(&mut ui, "life-spend");
    first(&mut ui);
    assert!(!ui.input(list, Input::ContextMenu(old, dismiss)));
    let id = current(&ui);
    assert!(ui.input(list, Input::ContextMenu(id, dismiss)));
    assert!(!ui.input(list, Input::ContextMenu(id, dismiss)));
    finish(&mut ui);
    assert!(ui.node(list).is_none());
    assert!(ui.node("life-observation-empty").is_some());
    assert_eq!(field(&ui, FIRST), "Keep my draft");
    assert!(ui.node("life-detail").is_some());
    let mut expected = before;
    let id = expected.insights(&[], EpochMs::now().as_millis())[0]
        .id
        .clone();
    expected.dismiss_insight(id);
    assert_eq!(storage::read(&path).unwrap(), expected);
    press(&mut ui, "life-refresh");
    finish(&mut ui);
    assert!(ui.node("life-observation-empty").is_some());
    assert!(ui.node(list).is_none());
    assert!(ui.take_requests().is_empty());
}
#[cfg(target_os = "macos")]
#[test]
fn finance_observation_commands_respect_refresh_compact_and_external_edits() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = open(&path, true);
    press(&mut ui, "life-csv");
    assert!(ui.input(
        FIRST,
        Input::Edit("Cafe, Food, -5\nRent, Home, -900".into())
    ));
    press(&mut ui, "life-save");
    finish(&mut ui);
    press(&mut ui, "life-budget");
    enter(&mut ui, &["Food", "5"]);
    enter(&mut ui, &["Home", "1000"]);
    press(&mut ui, "life-spend");
    let list = "life-observations";
    let dismiss = "life-observation-dismiss";
    let rent = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node(list).unwrap().control else {
            panic!("observations")
        };
        assert_eq!(rows.items().len(), 2);
        rows.items()
            .iter()
            .find(|item| item.label.contains("Home"))
            .unwrap()
            .id
    };
    let id = rent(&ui);
    let hidden = edit(Command::Row(
        ui.model().dock.life.binding.clone(),
        id,
        dismiss,
    ));
    ui.resize(540., 580.);
    ui.dispatch(hidden);
    assert!(ui.take_requests().is_empty());
    ui.resize(1280., 900.);
    assert!(ui.input(list, Input::Open(id)));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert!(ui.node("life-detail").is_some() && ui.node("life-action").is_some());
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "life-entries");
    let current = rent(&ui);
    assert_ne!(id, current);
    let before = storage::read(&path).unwrap();
    let mut external = before.clone();
    external.finance.budgets.clear();
    storage::save(&path, &before, &external).unwrap();
    assert!(ui.input(list, Input::ContextMenu(current, dismiss)));
    finish(&mut ui);
    assert_eq!(storage::read(&path).unwrap(), external);
    assert_eq!(ui.take_focus(), Some("life-notice-dismiss"));
    ui.resize(390., 520.);
    assert!(matches!(
        ui.node("life-notice").unwrap().control,
        Control::Document { .. }
    ));
    press(&mut ui, "life-notice-dismiss");
    assert!(ui.take_requests().is_empty());
    ui.resize(1280., 900.);
    press(&mut ui, "life-refresh");
    finish(&mut ui);
    assert!(ui.node("life-observation-empty").is_some());
    assert!(ui.node(list).is_none());
    storage::save(&path, &external, &before).unwrap();
    let mut reader = open(&path, false);
    assert!(reader.node(list).is_none());
    press(&mut reader, "life-insights");
    first(&mut reader);
    assert!(reader.node("life-detail").is_some());
    assert!(reader.node("life-action").is_none());
    assert!(reader.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn finance_fields_keep_the_app_font_and_a_full_border() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let ui = open(&root.path().join("workspace.json"), true);
    let body = appearance::theme().body;
    for (key, name) in [
        ("life-first", "Merchant"),
        ("life-second", "Spend amount"),
        ("life-peer-first", "Name"),
        ("life-budget-category", "Category"),
        ("life-holding-symbol", "Symbol"),
    ] {
        let Some(node) = ui.node(key) else {
            panic!("missing Finance field {key}")
        };
        let Control::Field {
            style: Some(style), ..
        } = &node.control
        else {
            panic!("{key} has no field style")
        };
        assert!(
            style.text.font == body.font,
            "{key} fell back to the system font"
        );
        assert!(style.fill.is_some() && style.border.is_some() && style.radius > 0);
        assert!(
            (node.bounds.height - 36.).abs() < 0.01,
            "{key} is {} points high",
            node.bounds.height
        );
        assert!(
            style.accessibility_label.is_some(),
            "{key} lost its {name} label"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn life_sidebar_rows_match_the_inbox_and_the_title_is_centered() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let ui = open(&root.path().join("workspace.json"), true);
    let rows = ["life-finance", "life-health"].map(|key| ui.node(key).unwrap().bounds);
    assert!(
        rows.iter().all(|r| (r.x, r.height) == (8., 30.)),
        "sidebar rows: {rows:?}"
    );
    assert_eq!(rows[1].y - rows[0].y, 34.);
    crate::appearance::tests::check_page_title(&ui.node("life-title").unwrap().control);
    let title = ui.node("life-title").unwrap().bounds;
    let chat = ui.node("life-chat").unwrap().bounds;
    assert!(title.height <= 20., "title fills the bar: {title:?}");
    assert_eq!(title.y * 2. + title.height, chat.y * 2. + chat.height);
}
