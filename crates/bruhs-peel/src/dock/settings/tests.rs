use super::*;
use peel::{Input, Session, Shortcut};

fn open(width: f64) -> Session<Sidebar> {
    let mut ui = Session::new(Sidebar::fixture(), width, 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.node("width-comfortable").is_some());
    ui
}

#[test]
fn settings_sidebar_roles_follow_the_active_section_across_layouts() {
    use peel::{Control, Rgb};

    let workspace = serde_json::json!({
        "threads":[{"id":"a","title":"One","project_name":"","messages":[]}],
        "appearance":{"scheme":"dark"},
        "custom_themes":{"dark":"lake","themes":[{
            "bruhs-theme":1, "name":"Lake", "modes":{"dark":{
                "sidebar":"#112233", "sidebar-selection":"#274465", "sidebar-label":"#bde2ff",
                "text":"#ffffff", "text-secondary":"#accadd"
            }}
        }]}
    });
    let model = crate::snapshot::decode(
        &serde_json::to_vec(&workspace).unwrap(),
        bruhs_models::EpochMs::now(),
    )
    .unwrap();
    let mut ui = Session::new(model, 1100., 720.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    let check = |ui: &Session<Sidebar>, active, headings| {
        let dialog = ui.dialog_bounds().unwrap();
        assert!(
            ui.backgrounds().iter().any(|fill| {
                fill.bounds.x == dialog.x + 1.
                    && fill.bounds.height == dialog.height - 2.
                    && fill.color == Rgb::from_hex(0x112233)
            }),
            "Settings ignored the custom sidebar background"
        );
        let selected = ui.node(active).unwrap().bounds;
        let mut fills = ui
            .backgrounds()
            .iter()
            .filter(|fill| fill.color == Rgb::from_hex(0x274465));
        assert_eq!(fills.next().map(|fill| fill.bounds), Some(selected));
        assert!(fills.next().is_none());
        for key in ["settings-appearance", keyboard::LINK] {
            let Control::Button {
                style: Some(style), ..
            } = &ui.node(key).unwrap().control
            else {
                panic!("expected a styled settings action")
            };
            let ink = if key == active { 0xffffff } else { 0xaccadd };
            assert_eq!(style.text.foreground, Some(Rgb::from_hex(ink)));
        }
        for key in ["settings-connections", "settings-application"] {
            if headings {
                let Control::Label {
                    style: Some(style), ..
                } = &ui.node(key).unwrap().control
                else {
                    panic!("expected a styled section heading")
                };
                assert_eq!(style.text.foreground, Some(Rgb::from_hex(0xbde2ff)));
            } else {
                assert!(ui.node(key).is_none());
            }
        }
    };
    check(&ui, "settings-appearance", true);
    assert!(ui.input(keyboard::LINK, Input::Activate));
    check(&ui, keyboard::LINK, true);
    ui.resize(650., 720.);
    check(&ui, keyboard::LINK, false);
    assert!(ui.input(SHOW, Input::Activate));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    check(&ui, keyboard::LINK, true);
    assert!(ui.input(SEARCH, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(SHOW));
    check(&ui, keyboard::LINK, false);
}

#[test]
fn settings_diagnostics_search_reaches_resources_and_restores_focus() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        assert!(ui
            .take_requests()
            .iter()
            .all(|request| request.delay().is_some()));
        assert!(ui.shortcut(
            Shortcut::character('f', false, false),
            Some("width-comfortable")
        ));
        assert!(ui.input("settings-search", Input::Edit("resource usage".into())));
        assert!(
            ui.input("settings-search", Input::Activate),
            "Missing resource usage settings"
        );
        assert_eq!(ui.node("dock-title").unwrap().control.name(), "Diagnostics");
        assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
        assert!(ui.node("width-wide").is_none());
        assert!(ui.input("settings-diagnostics", Input::Home));
        assert_eq!(ui.take_focus(), Some(notifications::LINK));
        assert!(ui.input(notifications::LINK, Input::End));
        assert_eq!(ui.take_focus(), Some(archive::LINK));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn settings_switching_sections_preserves_the_invoker_and_width() {
    let mut ui = open(1280.);
    assert!(ui.input("width-wide", Input::Activate));
    assert!(ui.input("settings-inbox", Input::Activate));
    assert!(ui.node("inbox-unavailable").is_some());
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.node("width-wide").unwrap().control.name().contains('✓'));
    assert!(ui.input("settings-inbox", Input::Activate));
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn settings_search_prioritizes_section_titles_and_normalizes_accents() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input("settings-search", Input::Edit("appearance".into())));
        assert_eq!(
            ui.node(RESULTS).unwrap().selected,
            Some(APPEARANCE),
            "exact section title should beat a row keyword"
        );
        assert!(ui.input("settings-search", Input::Edit("  Appeárance  ".into())));
        assert_eq!(ui.node(RESULTS).unwrap().selected, Some(APPEARANCE));
        assert!(ui.input("settings-search", Input::Activate));
        assert_eq!(ui.take_focus(), Some("settings-appearance"));
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input("settings-search", Input::Edit("  ＷＩＤＴＨ  chat ".into())));
        assert_eq!(ui.node(RESULTS).unwrap().selected, Some(CHAT_WIDTH));
        assert!(ui.input("settings-search", Input::Activate));
        assert_eq!(ui.take_focus(), Some("width-comfortable"));
    }
}

#[test]
fn settings_search_wraps_clears_and_opens_the_selected_section() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        assert!(ui.shortcut(
            Shortcut::character('f', false, false),
            Some("width-comfortable")
        ));
        assert_eq!(ui.take_focus(), Some("settings-search"));
        assert_eq!(ui.node("width-wide").is_none(), width < 768.);
        assert!(ui.input("settings-search", Input::Edit("a".into())));
        let first = ui.node("settings-results").unwrap().selected.unwrap();
        assert!(ui.input("settings-search", Input::Up));
        assert_ne!(ui.node("settings-results").unwrap().selected, Some(first));
        assert!(ui.input("settings-search", Input::Down));
        assert_eq!(ui.node("settings-results").unwrap().selected, Some(first));
        assert!(ui.input("settings-search", Input::Cancel));
        assert!(ui.node("settings-results").is_none());
        assert!(ui.node("settings-search").is_some());
        assert!(ui.input("settings-search", Input::Edit("nonexistent setting".into())));
        assert!(ui.node("settings-empty").is_some());
        assert!(!ui.input("settings-search", Input::Activate));
        assert!(ui.input("settings-clear-search", Input::Activate));
        assert_eq!(ui.take_focus(), Some("settings-search"));
        assert!(ui.input(
            "settings-search",
            Input::Edit("  GoOgLe    Calendar  ".into())
        ));
        assert!(ui.input("settings-search", Input::Activate));
        assert_eq!(ui.node("dock-title").unwrap().control.name(), "Inbox");
        assert!(ui.node("settings-results").is_none());
        assert!(ui.node("inbox-unavailable").is_some());
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[test]
fn settings_dialog_search_keeps_text_input_and_compact_navigation_separate() {
    let mut ui = open(1280.);
    assert!(ui.character('/', Some("width-comfortable")));
    assert_eq!(ui.take_focus(), Some("settings-search"));
    assert!(!ui.character('/', Some("settings-search")));
    assert!(ui.input("settings-search", Input::Edit("chat width".into())));
    ui.resize(650., 700.);
    assert!(ui.node("settings-search").is_some());
    assert!(ui.node("width-wide").is_none());
    assert!(ui.input("settings-search", Input::Activate));
    assert!(ui.node("width-wide").is_some());
    assert!(ui.input("settings-show-search", Input::Activate));
    assert!(ui.input("settings-search", Input::Cancel));
    assert!(ui.node("settings-show-search").is_some());
    assert_eq!(ui.take_focus(), Some("settings-show-search"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn settings_arrow_navigation_moves_focus_without_activating_an_account() {
    let mut ui = open(1100.);
    assert!(ui.input("settings-appearance", Input::Activate));
    assert_eq!(ui.take_focus(), Some("settings-appearance"));
    let version = ui.revision();
    assert!(ui.input("settings-appearance", Input::Down));
    assert_eq!(ui.take_focus(), Some(keyboard::LINK));
    assert!(ui.input(keyboard::LINK, Input::Down));
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some(browser::LINK));
        assert!(ui.input(browser::LINK, Input::Down));
    }
    assert_eq!(ui.take_focus(), Some(code::PROJECTS_LINK));
    assert!(ui.input(code::PROJECTS_LINK, Input::Down));
    assert_eq!(ui.take_focus(), Some("settings-inbox"));
    assert!(ui.input("settings-inbox", Input::Down));
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some("settings-environments"));
        assert!(ui.input("settings-environments", Input::Down));
        assert_eq!(ui.take_focus(), Some("settings-vault"));
        assert!(ui.input("settings-vault", Input::Down));
        assert_eq!(ui.take_focus(), Some("settings-backup"));
        assert!(ui.input("settings-backup", Input::Down));
    }
    assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
    assert!(ui.input("settings-diagnostics", Input::Down));
    assert_eq!(ui.take_focus(), Some(archive::LINK));
    assert!(ui.input(archive::LINK, Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
    assert!(ui.input("settings-diagnostics", Input::Up));
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some("settings-backup"));
        assert!(ui.input("settings-backup", Input::Up));
        assert_eq!(ui.take_focus(), Some("settings-vault"));
        assert!(ui.input("settings-vault", Input::Up));
        assert_eq!(ui.take_focus(), Some("settings-environments"));
        assert!(ui.input("settings-environments", Input::Up));
    }
    assert_eq!(ui.take_focus(), Some("settings-inbox"));
    assert!(ui.input("settings-inbox", Input::Up));
    assert_eq!(ui.take_focus(), Some(code::PROJECTS_LINK));
    assert!(ui.input(code::PROJECTS_LINK, Input::Up));
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some(browser::LINK));
        assert!(ui.input(browser::LINK, Input::Up));
    }
    assert_eq!(ui.take_focus(), Some(keyboard::LINK));
    assert!(ui.input(keyboard::LINK, Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-appearance"));
    assert_eq!(ui.revision(), version);
    assert!(ui.node("width-wide").is_some());
    assert!(ui.node("inbox-unavailable").is_none());
    assert!(!ui.input("settings-close", Input::Up));
    assert!(ui.input("settings-inbox", Input::Activate));
    assert_eq!(ui.take_focus(), Some("settings-inbox"));
    assert!(ui.node("inbox-unavailable").is_some());
}

#[test]
fn settings_dialog_matches_the_reference_breakpoints() {
    let mut ui = open(1280.);
    let compact = if cfg!(target_os = "macos") { 56. } else { 128. };
    for (width, inset, nav_width) in [
        (650., 24., compact),
        (767., 24., compact),
        (768., 40., 240.),
        (1280., 40., 240.),
        (1600., 160., 240.),
    ] {
        ui.resize(width, 900.);
        let dialog = ui.dialog_bounds().unwrap();
        assert_eq!(dialog.x, inset);
        let nav = ui.node("settings-inbox").unwrap().bounds;
        let title = ui.node("dock-title").unwrap().bounds;
        assert!(nav.x >= dialog.x && nav.x + nav.width <= dialog.x + nav_width + 1.);
        assert!(title.x >= dialog.x + nav_width);
        assert!(ui.node("width-wide").unwrap().bounds.width <= 704.);
        assert_eq!(ui.node("settings-show-search").is_some(), width < 768.);
        assert_eq!(ui.node("settings-search").is_some(), width >= 768.);
    }
}

#[test]
fn connected_inbox_opens_account_settings_and_returns_to_the_draft() {
    use crate::chat::{InboxData, InboxService};
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(InboxService::new(|_| async { InboxData::default() }));
    let mut ui = Session::new(model, 1280., 800.);
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    assert!(ui.input("apps", Input::Activate));
    let peel::Control::List { rows, .. } = &ui.node("apps-list").unwrap().control else {
        panic!("Expected the app picker")
    };
    let inbox = rows
        .items()
        .iter()
        .find(|row| &*row.label == "Inbox")
        .expect("Connected Inbox missing from Apps")
        .id;
    assert!(ui.input("apps-list", Input::Open(inbox)));
    assert!(ui.input("mail-settings", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("inbox-google").is_some());
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("mail-settings"));
    assert!(ui.input("mail-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "unsent");
}

#[test]
fn settings_word_wrap_search_and_choices_keep_code_and_diff_defaults_distinct() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input("settings-search", Input::Edit("Word wrap".into())));
        assert!(ui.input("settings-search", Input::Activate));
        let menu = "settings-word-wrap";
        assert_eq!(
            ui.take_focus(),
            Some(menu),
            "Word wrap is missing from Settings"
        );
        assert!(ui.input(menu, Input::Activate));
        assert_eq!(ui.take_focus(), Some("wrap-choices"));
        assert!(ui.dismiss_dialog());
        assert!(ui.node("wrap-choices").is_none());
        assert_eq!(ui.take_focus(), Some(menu));
        for (choice, name, wrap) in [
            (2, "Off", false),
            (1, "Code, diffs, and previews", true),
            (0, "Diffs and previews (default)", false),
        ] {
            assert!(ui.input(menu, Input::Activate));
            assert!(ui.input("wrap-choices", Input::Open(choice)));
            let _theme = ui.model().appearance.enter();
            assert_eq!(appearance::transcript().layout.unwrap().code.wrap, wrap);
            let control = &ui.node(menu).unwrap().control;
            assert_eq!(control.name(), name);
            assert_eq!(
                control.accessibility_label(),
                Some(format!("Word wrap, {name}").as_str())
            );
            assert!(ui.node("wrap-choices").is_none());
            assert_eq!(ui.take_focus(), Some(menu));
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_backup_search_opens_without_exposing_passwords_or_writing_offline() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input(SEARCH, Input::Edit("bruhsbak".into())));
        assert!(
            ui.node(RESULTS).is_some(),
            "Backup is missing from Settings search"
        );
        assert!(ui.input(SEARCH, Input::Activate));
        assert!(
            ui.node("backup-unavailable").is_some(),
            "Backup is missing from Settings search"
        );
        assert!(ui.node("backup-password").is_none());
        assert!(ui.node("backup-make").is_none());
        assert!(ui
            .take_requests()
            .iter()
            .all(|r| r.key() != Some("backup-request")));
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_restore_search_preserves_archived_threads_before_backup() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input(SEARCH, Input::Edit("restore".into())));
        assert_eq!(
            ui.node(RESULTS).unwrap().selected,
            Some(ARCHIVED),
            "Backup displaced the archive restore action"
        );
        assert!(ui.input(SEARCH, Input::Edit("backup".into())));
        assert_eq!(ui.node(RESULTS).unwrap().selected, Some(BACKUP));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_vault_search_never_offers_secret_actions_without_an_owner_service() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input(SEARCH, Input::Edit("Vault".into())));
        assert!(
            ui.node(RESULTS).is_some(),
            "Vault is missing from Settings search"
        );
        assert!(ui.input(SEARCH, Input::Activate));
        assert!(
            ui.node("vault-unavailable").is_some(),
            "Vault is missing from Settings search"
        );
        assert!(ui.node("vault-new").is_none());
        assert!(ui.node("vault-check").is_none());
        assert!(ui.node("vault-password").is_none());
        assert!(ui
            .take_requests()
            .iter()
            .all(|r| r.key() != Some("vault-request")));
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_environments_search_recovers_without_an_owner_and_restores_focus() {
    for width in [1100., 650.] {
        let mut ui = open(width);
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input(SEARCH, Input::Edit("SSH alias".into())));
        assert!(
            ui.node(RESULTS).is_some(),
            "Environments missing from Settings search"
        );
        assert!(ui.input(SEARCH, Input::Activate));
        assert!(ui.node("environment-unavailable").is_some());
        assert!(ui.node("environment-add").is_none());
        assert!(ui
            .take_requests()
            .iter()
            .all(|r| r.key() != Some("environment-load")));
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_plugins_settings_explain_an_unavailable_owner_without_loading_credentials() {
    let model = crate::chat::build(
        "Orchard".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    let mut ui = Session::new(model, 1250., 810.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(
        ui.input("settings-plugins", Input::Activate),
        "missing Plugins settings"
    );
    assert!(ui.node("plugins-unavailable").is_some());
    assert!(ui.node("plugin-token").is_none());
    assert!(ui
        .take_requests()
        .iter()
        .all(|r| r.key() != Some("plugins-load")));
    assert!(ui.input("settings-inbox", Input::Activate));
    assert!(ui.node("plugins-unavailable").is_none());
    assert!(ui.input("settings-search", Input::Edit("plugins".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert!(ui.node("plugins-unavailable").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_environments_follow_inbox_without_activating_the_service() {
    let mut ui = open(1100.);
    ui.take_requests();
    assert!(ui.input("settings-inbox", Input::Down));
    assert_eq!(
        ui.take_focus(),
        Some("settings-environments"),
        "Environments belongs in Connections after Inbox"
    );
    assert!(ui.input("settings-environments", Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-inbox"));
    assert!(!ui
        .take_requests()
        .iter()
        .any(|r| r.key() == Some("environment-load")));
    assert!(ui.node("width-wide").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_diagnostics_search_finds_opentelemetry_receiver_urls() {
    for query in ["OpenTelemetry", "receiver", "OTLP"] {
        let mut ui = open(650.);
        assert!(ui.shortcut(
            Shortcut::character('f', false, false),
            Some("width-comfortable")
        ));
        assert!(ui.input("settings-search", Input::Edit(query.into())));
        assert!(
            ui.input("settings-search", Input::Activate),
            "Diagnostics cannot be found by receiver settings"
        );
        assert_eq!(
            ui.node("dock-title").unwrap().control.name(),
            "Diagnostics",
            "Diagnostics cannot be found by receiver settings"
        );
        assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn short_windows_scroll_the_settings_links_at_their_full_height() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 560.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    for key in [
        "settings-appearance",
        "settings-inbox",
        "settings-diagnostics",
    ] {
        let height = ui.node(key).unwrap().bounds.height;
        assert!((height - 36.).abs() < 0.01, "{key} is {height} points tall");
    }
    let heading = ui.node("settings-code").unwrap().bounds.height;
    assert!(
        (heading - 16.).abs() < 0.01,
        "heading is {heading} points tall"
    );
    let area = |ui: &Session<Sidebar>| {
        ui.scroll_areas()
            .iter()
            .any(|area| area.key == "settings-links-scroll")
    };
    assert!(area(&ui));
    assert!(ui.input("settings-search", Input::Edit("inbox".into())));
    assert!(!area(&ui), "search results scroll themselves");
}

#[test]
#[cfg(target_os = "macos")]
fn the_settings_links_keep_the_open_page_in_sight_with_a_quiet_scrollbar() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 560.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    let links = |ui: &Session<Sidebar>| {
        *ui.scroll_areas()
            .iter()
            .find(|area| area.key == "settings-links-scroll")
            .unwrap()
    };
    for (query, key) in [
        ("diagnostics", "settings-diagnostics"),
        ("keyboard", "settings-keyboard"),
    ] {
        assert!(ui.input("settings-search", Input::Edit(query.into())));
        assert!(ui.input("settings-search", Input::Activate));
        assert!(ui.node(key).is_some());
        assert_eq!(links(&ui).reveal, Some(key));
        assert!(links(&ui).quiet);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn settings_section_headings_are_lighter_than_the_rows_they_introduce() {
    use peel::Control;

    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-notifications", Input::Activate));
    let font = |key: &str| match &ui.node(key).unwrap().control {
        Control::Label {
            style: Some(style), ..
        } => style.text.font,
        _ => panic!("{key} is no styled label"),
    };
    let row = font("settings-desktop-alerts");
    assert!(font("settings-thread-notifications-title") != row);
    assert!(font("agent-notifications-title") != row);
}

#[test]
#[cfg(target_os = "macos")]
fn settings_group_labels_are_centered_in_their_line() {
    use peel::Control;

    for width in [1280., 800.] {
        let mut ui = Session::with_scroll_areas(Sidebar::fixture(), width, 900.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        let Control::Label {
            style: Some(style), ..
        } = &ui.node("settings-connections").unwrap().control
        else {
            panic!("the group has no styled label")
        };
        assert_eq!(style.line_height, Some(14.), "the label hugs the top");
    }
}

#[test]
#[cfg(target_os = "macos")]
fn the_settings_icon_rail_separates_its_groups_like_the_wide_list() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 640., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    let bounds = |key: &str| ui.node(key).unwrap().bounds;
    let step = |from: &str, to: &str| (bounds(to).y - bounds(from).y).round();
    assert_eq!(step("settings-notifications", "settings-appearance"), 38.);
    assert_eq!(
        step("settings-inbox", "settings-diagnostics") % 38.,
        19.,
        "a rule separates Connections from Application"
    );
    let link = bounds("settings-inbox");
    assert_eq!((link.width.round(), link.height.round()), (39., 36.));
}
