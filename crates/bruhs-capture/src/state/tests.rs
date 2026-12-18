use super::*;

#[tokio::test]
async fn subscribe_then_emit_receives() {
    let (_dir, state) = isolated_state();
    let mut rx = state.subscribe();
    state.emit(MeetingEvent::Started {
        meeting_id: "m-1".into(),
        started_at_ms: 1.0,
    });
    let got = rx.recv().await.unwrap();
    assert!(matches!(got, MeetingEvent::Started { .. }));
}

#[test]
fn start_options_are_bounded() {
    assert_eq!(MaxSpeakers::new(2).unwrap().get(), 2);
    assert_eq!(MaxSpeakers::new(20).unwrap().get(), 20);
    for bad in [0, 1, 21, u32::MAX] {
        assert_eq!(MaxSpeakers::new(bad), Err(StartOptionError::MaxSpeakers));
    }
    for good in [0.5, 0.75, 0.95] {
        assert_eq!(LinkingThreshold::new(good).unwrap().get(), good);
    }
    for bad in [
        0.49,
        0.951,
        -0.75,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        assert_eq!(
            LinkingThreshold::new(bad),
            Err(StartOptionError::LinkingThreshold),
            "{bad}"
        );
    }
}

#[test]
fn current_starts_empty() {
    let (_dir, state) = isolated_state();
    assert!(state
        .current
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
}

#[test]
fn mic_recorder_slot_starts_empty() {
    let (_dir, state) = isolated_state();
    assert!(state
        .mic_recorder
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
}

#[test]
fn sys_recorder_slot_starts_empty() {
    let (_dir, state) = isolated_state();
    assert!(state
        .sys_recorder
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
}

#[test]
fn live_transcriber_slot_starts_empty() {
    let (_dir, state) = isolated_state();
    assert!(state
        .live_transcriber
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
}

#[test]
fn sys_live_transcriber_slot_starts_empty() {
    let (_dir, state) = isolated_state();
    assert!(state
        .sys_live_transcriber
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
}
