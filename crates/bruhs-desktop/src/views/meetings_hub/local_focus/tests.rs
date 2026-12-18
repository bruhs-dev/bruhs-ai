use super::*;
use gpui::AppContext;

#[gpui::test]
fn local_focus_consent_is_session_bound_and_end_drops_the_task(cx: &mut gpui::TestAppContext) {
    let runtime = Arc::new(Runtime::new().unwrap());
    let hub = cx.new(|cx| {
        let mut hub = MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            MeetingPrefs::default(),
            cx,
        );
        let meeting = Meeting::new("Synthetic consent only", 1.0);
        hub.live_meeting_id = Some(meeting.id.clone());
        hub.meetings.push(meeting);
        hub
    });
    hub.update(cx, |hub, cx| {
        let id = hub.live_meeting_id.clone().unwrap();
        hub.toggle_local_focus(cx);
        assert!(
            !hub.local_focus.enabled_for(&id),
            "unconfirmed capture must not authorize focus"
        );
        hub.mark_capture_recording(&id, EpochMs::now().as_f64());
        hub.toggle_local_focus(cx);
        if cfg!(target_os = "macos") {
            assert!(hub.local_focus.enabled_for(&id));
            assert!(hub.local_focus.task.is_some());
        }
        // Revoke before any timer can run: no app reads or network requests.
        hub.apply_meeting_event(
            MeetingEvent::Ended {
                meeting_id: id.clone(),
                ended_at_ms: 2.0,
                status: MeetingStatus::Ended,
            },
            cx,
        );
        assert!(!hub.local_focus.enabled_for(&id));
        assert!(hub.local_focus.task.is_none());
        assert!(hub.local_focus.rows.is_empty());
        hub.live_meeting_id = Some("new-session".into());
        assert!(!hub.local_focus.enabled_for("new-session"));
    });
    cx.run_until_parked();
}

fn enabled(now: Instant) -> FocusState {
    FocusState {
        session: Some(Session {
            meeting_id: "meeting".into(),
            last_tick: now,
            last_wall_ms: 1,
            last: None,
            pending: false,
        }),
        ..Default::default()
    }
}
#[test]
fn disabled_changed_session_or_sleep_never_probe() {
    let now = Instant::now();
    let forbidden = || panic!("must not inspect the desktop");
    assert!(FocusState::default()
        .sample(Some("meeting"), now, 1, forbidden)
        .is_none());
    assert!(enabled(now)
        .sample(Some("new-meeting"), now, 1, forbidden)
        .is_none());
    let mut state = enabled(now);
    assert!(state
        .sample(Some("meeting"), now + MAX_GAP + POLL, 1, forbidden)
        .is_none());
    assert!(!state.enabled_for("meeting"));
    assert!(enabled(now)
        .sample(Some("meeting"), now, 20_000, forbidden)
        .is_none());
    assert!(enabled(now)
        .sample(Some("meeting"), now, -1, forbidden)
        .is_none());
}
#[test]
fn bounded_writer_and_change_only_history_do_not_reuse_previous_app() {
    let now = Instant::now();
    let mut state = enabled(now);
    let chrome = || LocalFocus::Available {
        app_name: "Chrome".into(),
        bundle_id: Some("com.google.Chrome".into()),
    };
    assert!(state.sample(Some("meeting"), now, 1, chrome).is_some());
    assert!(state
        .sample(Some("meeting"), now, 2, || panic!("one pending write only"))
        .is_none());
    state.session.as_mut().unwrap().pending = false;
    assert!(state.sample(Some("meeting"), now, 3, chrome).is_none());
    assert!(state
        .sample(Some("meeting"), now, 4, || LocalFocus::Unavailable {})
        .is_some());
    assert_eq!(state.current_label("meeting"), "Local focus: unavailable");
}
