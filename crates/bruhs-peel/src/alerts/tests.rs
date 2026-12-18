use super::*;

#[test]
fn desktop_thread_notifications_import_with_the_same_meaning() {
    let read = |value| Preferences::from_saved(&value);
    assert_eq!(read(serde_json::json!({})), Preferences::default());
    assert_eq!(
        read(serde_json::json!({"mode": "notifications-and-sound", "in_app": true})),
        Preferences {
            mode: Mode::NotificationsAndSound,
            in_app: true,
        }
    );
    assert_eq!(
        read(serde_json::json!({"mode": "sound"})),
        Preferences {
            mode: Mode::Sound,
            in_app: false,
        }
    );
    assert_eq!(
        read(serde_json::json!({"mode": "loud"})),
        Preferences::default()
    );
    assert_eq!(read(serde_json::json!("invalid")), Preferences::default());
    for (mode, _) in Mode::ALL {
        let prefs = Preferences { mode, in_app: true };
        let text = serde_json::to_value(prefs).unwrap();
        assert_eq!(Preferences::from_saved(&text), prefs);
    }
}

#[test]
fn desktop_preferences_apply_only_until_peel_saves_its_own() {
    use crate::chat::{desktop_with_files, DesktopServices, FileStore};
    use peel::{App, Input, Session};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let desktop = serde_json::json!({"mode": "sound", "in_app": false});
    let launch = || {
        let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
        let services = DesktopServices::from(files).with_thread_notifications(Some(&desktop));
        let app = desktop_with_files(
            Some(dir.path()),
            Some(dir.path()),
            "codex/fixture".into(),
            |_| panic!("unexpected catalog request"),
            None,
            services,
            |_| panic!("unexpected turn"),
        )
        .unwrap();
        let mut ui = Session::new(app, 1280., 740.);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-notifications", Input::Activate));
        ui
    };
    fn shown(ui: &Session<impl App>) -> [String; 2] {
        [
            "settings-thread-notifications",
            "settings-in-app-notifications",
        ]
        .map(|key| {
            ui.node(key)
                .unwrap()
                .control
                .accessibility_label()
                .unwrap()
                .to_owned()
        })
    }
    let imported = ["Desktop alerts, Sound", "In-app alerts, off"].map(String::from);
    let ui = launch();
    assert_eq!(shown(&ui), imported);
    drop(ui);
    let mut ui = launch();
    assert_eq!(shown(&ui), imported);
    assert!(ui.input("settings-in-app-notifications", Input::Activate));
    assert!(ui.input("settings-close", Input::Activate));
    drop(ui);
    let ui = launch();
    assert_eq!(
        shown(&ui),
        ["Desktop alerts, Sound", "In-app alerts, on"].map(String::from)
    );
}
