use super::*;

// No test in this module opens a device.
#[test]
fn error_display() {
    let e = AudioError::NoDefaultInput;
    assert!(format!("{e}").contains("no default input"));
}

fn synthetic_writer() -> Mutex<Option<MicrophoneWriter<std::io::Cursor<Vec<u8>>>>> {
    let wav = bruhs_models::logic::wav::WavWriter::new(
        std::io::Cursor::new(Vec::new()),
        bruhs_models::logic::wav::WavSpec {
            channels: 1,
            sample_rate: 8,
            bits_per_sample: 16,
            sample_format: bruhs_models::logic::wav::SampleFormat::Int,
        },
    )
    .unwrap();
    Mutex::new(Some(
        MicrophoneWriter::new(wav, MicrophoneGate::ordinary()).unwrap(),
    ))
}

#[test]
fn callback_failure_warns_once_without_claiming_capture_stopped() {
    let writer = synthetic_writer();
    let (tx, mut events) = broadcast::channel(8);
    process_microphone(&writer, Some(&tx), Some("synthetic"), |writer| {
        writer.write_i16(&[123, 456], None)
    });
    assert!(matches!(
        events.try_recv().unwrap(),
        MeetingEvent::AudioLevel { .. }
    ));
    for _ in 0..3 {
        process_microphone(&writer, Some(&tx), Some("synthetic"), |writer| {
            writer.fail_stream("device disconnected".into());
            None
        });
        process_microphone(&writer, Some(&tx), Some("synthetic"), |writer| {
            writer.write_f32(&[1.0; 8], None)
        });
    }
    match events.try_recv().unwrap() {
        MeetingEvent::CaptureWarning {
            meeting_id,
            message,
        } => {
            assert_eq!(meeting_id, "synthetic");
            assert!(message.contains("device disconnected"));
            assert!(message.contains("stop and restart"));
        }
        event => panic!("expected nonterminal warning, got {event:?}"),
    }
    assert!(
        events.try_recv().is_err(),
        "must not repeat warnings, meters or terminal events"
    );
    let writer = writer.into_inner().unwrap().unwrap();
    let (stop_tx, stop_rx) = mpsc::channel();
    let join = std::thread::spawn(move || {
        stop_rx.recv().unwrap();
        writer.finalize().map_err(AudioError::from)
    });
    let recorder = MicRecorder {
        stop_tx,
        join: Some(join),
    };
    assert!(recorder
        .stop()
        .unwrap_err()
        .to_string()
        .contains("device disconnected"));
}

#[test]
fn poisoned_callback_fails_closed_and_preserves_stop_error() {
    let writer = synthetic_writer();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = writer.lock().unwrap();
        panic!("synthetic callback panic");
    }));
    let (tx, mut events) = broadcast::channel(4);
    process_microphone(&writer, Some(&tx), Some("synthetic"), |writer| {
        writer.write_i16(&[123; 8], None)
    });
    assert!(matches!(
        events.try_recv().unwrap(),
        MeetingEvent::CaptureWarning { .. }
    ));
    assert!(events.try_recv().is_err());
    let writer = writer
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .unwrap();
    assert!(writer
        .finalize()
        .unwrap_err()
        .to_string()
        .contains("audio callback failed"));
}

#[test]
fn absent_subscriber_or_finalized_writer_does_not_panic() {
    let writer = synthetic_writer();
    process_microphone(&writer, None, None, |writer| {
        writer.fail_stream("disconnected".into());
        None
    });
    assert!(writer.lock().unwrap().take().unwrap().finalize().is_err());
    process_microphone(&writer, None, None, |_| {
        panic!("finalized writer must not be used")
    });
}
