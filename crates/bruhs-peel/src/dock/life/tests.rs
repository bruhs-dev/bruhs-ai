use super::*;
use peel::{Control, Input, Session};
use std::fs;

fn open(path: &Path, writable: bool) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.to_owned());
    model.dock.library.writable = writable;
    let mut ui = Session::new(model, 1280., 820.);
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
            let rect = ui.node(key).unwrap().bounds;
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
        let summary = ui.node("life-summary").unwrap().bounds;
        assert!(
            summary.height >= 54.,
            "Local import instructions clipped at {width}x{height}: {summary:?}"
        );
        let editor = ui.node(FIRST).unwrap();
        assert_eq!(editor.control.name(), "Coffee, Food, -5.25, client meeting");
        assert_eq!(
            editor.control.accessibility_label(),
            Some("Finance CSV rows")
        );
        let submit = ui.node("life-save").unwrap().bounds;
        assert!(submit.height >= 30. && submit.y + submit.height <= height + 0.1);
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
