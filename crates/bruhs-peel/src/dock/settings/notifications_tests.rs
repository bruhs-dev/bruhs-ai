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

#[test]
#[cfg(target_os = "macos")]
fn narrow_notifications_keep_full_controls_below_their_text() {
    let mut ui = page();
    let wide = ui.node(MODE).unwrap().bounds.width;
    ui.resize(800., 700.);
    let select = ui.node(MODE).unwrap().bounds;
    assert!((select.width - wide).abs() < 0.01, "{select:?}");
    let switch = ui.node(IN_APP).unwrap().bounds;
    assert_eq!((switch.width, switch.height), (36., 36.));
    for (text, control) in [
        ("settings-desktop-alerts", MODE),
        ("settings-in-app-alerts-detail", IN_APP),
    ] {
        let text = ui.node(text).unwrap().bounds;
        let control = ui.node(control).unwrap().bounds;
        assert!(control.y >= text.y + text.height, "{text:?} {control:?}");
        assert!((control.x - text.x).abs() <= 3., "{text:?} {control:?}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn notification_headings_keep_their_half_point_lines_above_the_cards() {
    let ui = page();
    let bounds = |key| ui.node(key).unwrap().bounds;
    let title = bounds("settings-thread-notifications-title");
    let detail = bounds("settings-thread-notifications-detail");
    let row = bounds("settings-desktop-alerts");
    assert_eq!(title.height, 19.5);
    assert_eq!((detail.y, detail.height), (title.y + 21.5, 20.));
    assert_eq!(row.y, detail.y + 20. + 8. + 1. + 18.);
    assert_eq!(bounds("agent-notifications-title").height, 19.5);
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_notifications_keep_the_title_and_controls_inside_the_page() {
    let mut ui = page();
    let close = |ui: &Session<Sidebar>| ui.node("settings-close").unwrap().bounds;
    let wide = ui.node(RESTORE).unwrap().bounds.width;
    ui.resize(480., 700.);
    let title = ui.node("dock-title").unwrap().bounds;
    assert!(
        title.width >= 13. * 8.06,
        "the page title is cut to {} points",
        title.width
    );
    let restore = ui.node(RESTORE).unwrap().bounds;
    assert!(restore.width >= 28. && restore.width < wide);
    assert!(restore.x >= title.x + title.width && restore.x + restore.width <= close(&ui).x);
    assert_eq!(
        spoken(&ui, RESTORE),
        "Restore device defaults",
        "the icon keeps its name"
    );
    let edge = close(&ui).x + close(&ui).width;
    for key in [MODE, "settings-in-app-alerts-detail"] {
        let bounds = ui.node(key).unwrap().bounds;
        assert!(
            bounds.x + bounds.width <= edge - 16.,
            "{key} runs past its card: {bounds:?}"
        );
    }
    let detail = ui.node("settings-in-app-alerts-detail").unwrap().bounds;
    assert!(detail.height >= 40., "the detail is cut to one line");
    let heading = "settings-thread-notifications-detail";
    for (width, lines) in [(1280., 1.), (920., 2.), (700., 2.)] {
        ui.resize(width, 700.);
        let detail = ui.node(heading).unwrap().bounds;
        assert_eq!(detail.height, 20. * lines, "the heading at {width}");
    }
    for (width, button) in [(640., restore.width), (767., restore.width), (800., wide)] {
        ui.resize(width, 700.);
        let shown = ui.node(RESTORE).unwrap().bounds.width;
        assert_eq!(shown, button, "the restore button at {width}");
        assert_eq!(ui.node(MODE).unwrap().bounds.width, 320.);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn restore_device_defaults_is_dimmed_once_while_there_is_nothing_to_restore() {
    let mut ui = page();
    let ink = |ui: &Session<Sidebar>| {
        let Control::Button {
            style: Some(style), ..
        } = &ui.node(RESTORE).unwrap().control
        else {
            panic!("restore is a styled button")
        };
        style.text.foreground
    };
    assert!(!enabled(&ui, RESTORE));
    let unavailable = ink(&ui);
    assert!(ui.input(IN_APP, Input::Activate));
    assert!(enabled(&ui, RESTORE));
    assert_eq!(unavailable, ink(&ui), "AppKit dims a disabled title itself");
}
