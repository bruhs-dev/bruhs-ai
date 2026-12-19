use super::*;
#[test]
#[ignore = "requires a working host audio output"]
fn microphone_sample_plays_synthetic_silence_from_a_seek_position() {
    let bytes = encode_wav_16bit_mono(&vec![0.; 32_000], 16_000).unwrap();
    let clip = Clip::from_capture(&bytes).unwrap();
    let cursor = Arc::new(Cursor::default());
    cursor.seek(1500);
    let (_keep, stop) = mpsc::channel();
    play(clip, cursor.clone(), stop).unwrap();
    assert_eq!(cursor.ms.load(Ordering::Relaxed), 2000);
}

#[test]
fn microphone_clip_retains_pcm_and_bounds_duration() {
    let bytes = encode_wav_16bit_mono(&vec![0.5; 176_000], 16_000).unwrap();
    let clip = Clip::from_capture(&bytes).unwrap();
    assert_eq!(clip.duration_ms(), 10_000);
    assert!(clip.samples.iter().all(|v| *v > 16_000));
}
