use super::notifications::{CANCEL, CONFIRM, IN_APP, LINK, MODE, MODES, RESTORE};
use super::*;
use crate::alerts::{Mode, Preferences};
use peel::{Control, Input, Session, Shortcut};

fn page() -> Session<Sidebar> {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    assert_eq!(ui.take_focus(), Some(LINK));
    ui
}

fn enabled(ui: &Session<Sidebar>, key: &str) -> bool {
    matches!(
        ui.node(key).unwrap().control,
        Control::Button { enabled: true, .. }
    )
}

fn spoken(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key)
        .unwrap()
        .control
        .accessibility_label()
        .unwrap()
        .to_owned()
}

#[test]
fn notifications_lead_the_settings_sidebar_and_search_finds_them() {
    let mut ui = page();
    assert_eq!(
        ui.node("dock-title").unwrap().control.name(),
        "Notifications"
    );
    let link = ui.node(LINK).unwrap().bounds;
    let appearance = ui.node("settings-appearance").unwrap().bounds;
    assert!(link.y < appearance.y);
    assert!(ui.input(LINK, Input::Down));
    assert_eq!(ui.take_focus(), Some("settings-appearance"));
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.node(MODE).is_none());
    assert!(ui.shortcut(
        Shortcut::character('f', false, false),
        Some("width-comfortable")
    ));
    assert!(ui.input("settings-search", Input::Edit("desktop alerts".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some(LINK));
    assert!(ui.node(MODE).is_some());
}

#[test]
fn desktop_alerts_choose_from_a_keyboard_list_that_escape_closes() {
    let mut ui = page();
    assert_eq!(spoken(&ui, MODE), "Desktop alerts, Off");
    assert!(ui.input(MODE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(MODES));
    assert_eq!(ui.node(MODES).unwrap().selected, Some(0));
    assert!(ui.dismiss_dialog(), "Escape closes the list, not Settings");
    assert_eq!(ui.take_focus(), Some(MODE));
    assert!(ui.node(MODES).is_none());
    assert!(ui.node(LINK).is_some());
    assert!(ui.input(MODE, Input::Activate));
    assert!(ui.input(MODES, Input::Open(2)));
    assert_eq!(ui.take_focus(), Some(MODE));
    assert_eq!(ui.model().alerts.prefs.mode, Mode::Sound);
    assert_eq!(ui.node(MODE).unwrap().control.name(), "Sound");
    assert_eq!(spoken(&ui, MODE), "Desktop alerts, Sound");
}

#[test]
fn in_app_alerts_switch_reports_its_state() {
    let mut ui = page();
    assert_eq!(spoken(&ui, IN_APP), "In-app alerts, off");
    assert!(ui.input(IN_APP, Input::Activate));
    assert!(ui.model().alerts.prefs.in_app);
    assert!(ui.model().alerts.saved);
    assert_eq!(spoken(&ui, IN_APP), "In-app alerts, on");
    assert_eq!(ui.take_focus(), Some(IN_APP));
    let switch = ui.node(IN_APP).unwrap().bounds;
    assert_eq!((switch.width, switch.height), (36., 36.));
}

#[test]
fn restore_device_defaults_confirms_and_resets_alerts_and_chat_width() {
    let mut ui = page();
    assert!(!enabled(&ui, RESTORE), "nothing to restore yet");
    assert!(!ui.input(RESTORE, Input::Activate));
    assert!(ui.input(IN_APP, Input::Activate));
    assert!(ui.input(MODE, Input::Activate));
    assert!(ui.input(MODES, Input::Open(1)));
    assert!(enabled(&ui, RESTORE));
    assert!(ui.input(RESTORE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(CANCEL));
    let Control::Label { text, .. } = &ui.node("settings-restore-device-text").unwrap().control
    else {
        panic!("restore detail")
    };
    assert!(text
        .as_str()
        .ends_with("Thread notifications, In-app notifications"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(RESTORE));
    assert!(ui.model().alerts.prefs.in_app);
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.input("width-wide", Input::Activate));
    assert!(ui.input(LINK, Input::Activate));
    assert!(ui.input(RESTORE, Input::Activate));
    assert!(ui.input(CONFIRM, Input::Activate));
    assert_eq!(ui.model().alerts.prefs, Preferences::default());
    assert!(ui.model().alerts.saved);
    assert_eq!(
        ui.model().layout.width,
        crate::details::ChatWidth::default()
    );
    assert!(!enabled(&ui, RESTORE));
    assert_eq!(ui.take_focus(), Some(LINK));
}

#[cfg(target_os = "macos")]
#[test]
fn notifications_search_finds_quiet_hours_and_keeps_thread_alerts_available_offline() {
    let mut ui = page();
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.shortcut(
        Shortcut::character('f', false, false),
        Some("width-comfortable")
    ));
    assert!(ui.input("settings-search", Input::Edit("Quiet hours".into())));
    assert!(
        ui.node("settings-results").is_some(),
        "Quiet hours are missing from Notifications search"
    );
    assert!(ui.input("settings-search", Input::Activate));
    assert!(
        ui.node("settings-agent-notifications-status").is_some(),
        "Agent notifications are missing from Settings"
    );
    assert!(ui.node("settings-agent-notifications-save").is_none());
    assert!(ui.input(IN_APP, Input::Activate));
    assert!(ui.model().alerts.prefs.in_app);
    assert!(ui.take_alerts().is_empty());
}
