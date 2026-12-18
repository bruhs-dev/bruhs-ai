use super::*;

#[test]
fn live_rate_uses_the_file_header_and_falls_back_during_warmup() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("audio.wav");
    assert_eq!(source_sample_rate(&path), 16_000);
    let wav = bruhs_models::logic::wav::encode_wav_16bit_mono(&[0.25], 48_000).unwrap();
    std::fs::write(&path, wav).unwrap();
    assert_eq!(source_sample_rate(&path), 48_000);
}

/// A local, synthetic 48 kHz fixture with speech in its final ten seconds.
/// Exercise the worker thread, real resampling and inference without a microphone.
#[tokio::test]
#[ignore = "requires BRUHS_TEST_WHISPER_BASE_EN and BRUHS_TEST_SPEECH_WAV"]
async fn live_worker_emits_a_partial_from_the_tail_of_a_real_wav() {
    let model = PathBuf::from(std::env::var_os("BRUHS_TEST_WHISPER_BASE_EN").unwrap());
    let path = PathBuf::from(std::env::var_os("BRUHS_TEST_SPEECH_WAV").unwrap());
    let reader = crate::wav_file::open(&path).unwrap();
    assert_eq!(reader.spec().sample_rate, 48_000);
    let duration_ms = u64::from(reader.duration()) / 48;
    assert!(duration_ms > 12_000);
    let (_root, state) = crate::state::isolated_state();
    let mut events = state.subscribe();
    let worker = LiveTranscriber::start(
        path,
        model,
        bruhs_models::WhisperModel::BaseEn,
        "me",
        Arc::new(state),
        "fixture".into(),
    )
    .unwrap();
    let event = tokio::time::timeout(Duration::from_secs(60), events.recv()).await;
    worker.stop().unwrap();
    let MeetingEvent::Segment {
        meeting_id,
        segment,
    } = event.unwrap().unwrap()
    else {
        panic!("expected a live segment");
    };
    assert_eq!(meeting_id, "fixture");
    assert_eq!(segment.speaker_id.as_deref(), Some("me"));
    assert!(segment.partial && !segment.text.trim().is_empty());
    assert!(u64::from(segment.start_ms) >= duration_ms - 10_001);
    assert!(segment.end_ms > segment.start_ms);
}

#[test]
fn decoding_overlap_does_not_repeat_prior_captions() {
    for end in [4000, 4100, 4999, 5000] {
        assert!(!advances_transcript(end, 5000));
    }
    assert!(advances_transcript(5001, 5000));
    assert!(advances_transcript(u32::MAX, u32::MAX - 1));
}

#[test]
fn has_speech_silence_is_false() {
    let samples = vec![0.0f32; 16_000];
    assert!(!has_speech(&samples));
}

#[test]
fn has_speech_loud_is_true() {
    let samples: Vec<f32> = (0..16_000)
        .map(|i| if i % 2 == 0 { 0.1 } else { -0.1 })
        .collect();
    assert!(has_speech(&samples));
}

#[test]
fn has_speech_empty_is_false() {
    assert!(!has_speech(&[]));
}

/// H14: the offset used to add 48 kHz source samples to 16 kHz decoded
/// samples and divide the sum by 16 000, so live timestamps on system
/// audio ran about 3x too fast.
#[test]
fn tail_offset_converts_each_unit_separately_for_a_48k_source() {
    let seek = SourceSamples {
        count: 10 * 48_000,
        rate: 48_000,
    };
    // The tail starts 1 s into the decoded (16 kHz) audio.
    assert_eq!(tail_offset_ms(seek, Samples16k(16_000)), 11_000);
    assert_eq!(tail_offset_ms(seek, Samples16k(0)), 10_000);
}

#[test]
fn tail_offset_for_a_16k_source_matches_the_old_formula() {
    let seek = SourceSamples {
        count: 80_000,
        rate: 16_000,
    };
    assert_eq!(
        tail_offset_ms(seek, Samples16k(8_000)),
        ((80_000 + 8_000) * 1000 / 16_000) as u32
    );
}

#[test]
fn backlap_is_one_second_at_the_source_rate() {
    let at = |count| SourceSamples {
        count,
        rate: 48_000,
    };
    assert_eq!(at(96_000).back_one_second(), at(48_000));
    assert_eq!(at(10).back_one_second(), at(0));
}
