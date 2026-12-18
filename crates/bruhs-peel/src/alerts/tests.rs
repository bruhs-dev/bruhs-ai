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
