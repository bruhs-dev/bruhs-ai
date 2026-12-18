use super::*;
use gpui::{AppContext, TestAppContext};

#[gpui::test]
fn persisted_audio_preference_is_not_microphone_consent(cx: &mut TestAppContext) {
    let runtime = Arc::new(Runtime::new().unwrap());
    let mut prefs = MeetingPrefs::default();
    prefs.auto_record.enabled = true;
    prefs.auto_record.audio_driven_enabled = true;
    let hub = cx.new(|cx| {
        MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            prefs,
            cx,
        )
    });
    hub.update(cx, |hub, _| {
        assert!(hub.prefs.auto_record.enabled);
        assert!(!hub.prefs.auto_record.audio_driven_enabled);
        assert!(hub.monitor_session.is_none());
    });
}

#[gpui::test]
fn master_off_cancels_pending_permission_and_reenable_does_not_regrant(cx: &mut TestAppContext) {
    let runtime = Arc::new(Runtime::new().unwrap());
    let hub = cx.new(|cx| {
        MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            MeetingPrefs::default(),
            cx,
        )
    });
    hub.update(cx, |hub, cx| {
        hub.update_prefs(
            |p| {
                p.auto_record.enabled = true;
                p.auto_record.audio_driven_enabled = true;
            },
            cx,
        );
        let pending = hub.monitor_session.clone().unwrap();
        hub.update_prefs(|p| p.auto_record.enabled = false, cx);
        assert!(pending.cancelled());
        assert!(hub.monitor_session.is_none());
        assert!(!hub.prefs.auto_record.audio_driven_enabled);
        hub.update_prefs(|p| p.auto_record.enabled = true, cx);
        assert!(hub.monitor_session.is_none());
    });
}
