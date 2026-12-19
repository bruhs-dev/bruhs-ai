use super::*;
use std::time::Duration;

fn observation(text: &str, timestamp_ms: u32) -> OcrObservation {
    OcrObservation {
        text: text.into(),
        bbox: bruhs_models::OcrBoundingBox {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        },
        confidence: 1.0,
        timestamp_ms,
    }
}

/// Run `stop` on another thread so a regression fails instead of hanging.
fn stop_within(worker: OcrWorker, limit: Duration) -> Result<Vec<OcrObservation>, OcrError> {
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || done_tx.send(worker.stop()).unwrap());
    done_rx
        .recv_timeout(limit)
        .expect("OcrWorker::stop must not wait for a video frame")
}

/// H9: on a static screen SCK sends no frames. The worker used to block in
/// `recv()` until the next frame and only then look for a stop signal, so
/// `/capture/stop` hung while it still held the frame sender alive.
#[test]
fn stop_never_waits_for_a_frame() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let output = dir.path().join("m.ocr.json");
    // The fake SCK delegate stays alive and never sends.
    let (_delegate, channel) = frame_channel::<u32>(1);
    let worker =
        OcrWorker::spawn(channel, output.clone(), Instant::now(), |_, _| Vec::new()).unwrap();
    let observations = stop_within(worker, Duration::from_secs(10)).unwrap();
    assert!(observations.is_empty());
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "[]");
}

#[test]
fn frames_before_stop_are_recognized_and_persisted_privately() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let output = dir.path().join("m.ocr.json");
    let (delegate, channel) = frame_channel::<&'static str>(4);
    let worker = OcrWorker::spawn(channel, output.clone(), Instant::now(), |name, _| {
        vec![observation(name, 7)]
    })
    .unwrap();
    delegate.send(OcrMsg::Frame("Alice")).unwrap();
    delegate.send(OcrMsg::Frame("Bob")).unwrap();
    let observations = stop_within(worker, Duration::from_secs(10)).unwrap();
    let names: Vec<_> = observations.iter().map(|o| o.text.as_str()).collect();
    assert_eq!(names, ["Alice", "Bob"]);
    let saved: Vec<OcrObservation> =
        serde_json::from_str(&std::fs::read_to_string(&output).unwrap()).unwrap();
    assert_eq!(saved, observations);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&output).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn worker_ends_when_the_frame_source_goes_away() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (delegate, channel) = frame_channel::<u32>(1);
    let worker = OcrWorker::spawn(
        channel,
        dir.path().join("m.ocr.json"),
        Instant::now(),
        |_, _| Vec::new(),
    )
    .unwrap();
    drop(delegate);
    assert!(stop_within(worker, Duration::from_secs(10)).is_ok());
}

#[test]
fn accepts_simple_names() {
    assert!(is_candidate_name("Alice"));
    assert!(is_candidate_name("Bob Smith"));
    assert!(is_candidate_name("Jean-Luc"));
    assert!(is_candidate_name("O'Brien"));
}

#[test]
fn rejects_ui_strings() {
    assert!(!is_candidate_name("Mute"));
    assert!(!is_candidate_name("Leave"));
    assert!(!is_candidate_name("Participants"));
    assert!(!is_candidate_name("Settings"));
    assert!(!is_candidate_name("Chat"));
    assert!(!is_candidate_name("Record"));
}

#[test]
fn rejects_too_short_or_too_long() {
    assert!(!is_candidate_name("A"));
    let long: String = "A".repeat(31);
    assert!(!is_candidate_name(&long));
}

#[test]
fn rejects_non_ascii_start() {
    assert!(!is_candidate_name("1Alice"));
    assert!(!is_candidate_name(" Alice"));
}

#[test]
fn rejects_digits_in_name() {
    assert!(!is_candidate_name("Alice123"));
    assert!(!is_candidate_name("Room 42"));
}

#[test]
fn accepts_two_char_names() {
    assert!(is_candidate_name("Li"));
    assert!(is_candidate_name("Bo"));
}
