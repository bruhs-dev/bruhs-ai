use super::*;

fn env_from(active: Vec<bool>) -> Envelope {
    Envelope {
        window_ms: WINDOW_MS,
        active,
    }
}

fn make_segment(id: &str, start_ms: u32, end_ms: u32, text: &str) -> TranscriptSegment {
    TranscriptSegment {
        id: id.into(),
        meeting_id: "m-1".into(),
        start_ms,
        end_ms,
        text: text.into(),
        speaker_id: None,
        confidence: 1.0,
        partial: false,
        speaker_confidence: None,
    }
}

#[test]
fn active_fraction_full_window() {
    let env = env_from(vec![true; 10]);
    // 10 windows of 25ms = 250ms total.
    assert!((env.active_fraction(0, 250) - 1.0).abs() < 1e-3);
}

#[test]
fn active_fraction_half_active() {
    let env = env_from(vec![true, false, true, false]);
    // 4 windows, 2 active = 0.5.
    assert!((env.active_fraction(0, 100) - 0.5).abs() < 1e-3);
}

#[test]
fn assign_speaker_prefers_me_when_mic_dominates() {
    assert_eq!(assign_speaker(0.9, 0.1), SPEAKER_ID_ME);
}

#[test]
fn assign_speaker_picks_them_when_sys_clearly_dominates() {
    assert_eq!(assign_speaker(0.05, 0.85), SPEAKER_ID_THEM);
}

#[test]
fn assign_speaker_defaults_to_me_when_close() {
    // 0.4 vs 0.5 — both active, no clear winner — default Me.
    assert_eq!(assign_speaker(0.4, 0.5), SPEAKER_ID_ME);
}

#[test]
fn assign_speaker_defaults_to_me_when_sys_weak() {
    // Sys passes the +0.15 gap but its absolute activity is too low.
    assert_eq!(assign_speaker(0.0, 0.18), SPEAKER_ID_ME);
}

#[test]
fn assign_speakers_writes_speaker_id_per_segment() {
    let mut segments = vec![
        make_segment("s-1", 0, 100, "hi"),      // 4 windows (0-99ms)
        make_segment("s-2", 100, 200, "hello"), // 4 windows (100-199ms)
    ];
    let mic = env_from(vec![true, true, true, true, false, false, false, false]);
    let sys = env_from(vec![false, false, false, false, true, true, true, true]);
    assign_speakers(&mut segments, &mic, Some(&sys));
    assert_eq!(segments[0].speaker_id.as_deref(), Some(SPEAKER_ID_ME));
    assert_eq!(segments[1].speaker_id.as_deref(), Some(SPEAKER_ID_THEM));
}

#[test]
fn assign_speakers_handles_missing_sys() {
    let mut segments = vec![make_segment("s-1", 0, 100, "solo")];
    let mic = env_from(vec![true; 4]);
    assign_speakers(&mut segments, &mic, None);
    assert_eq!(segments[0].speaker_id.as_deref(), Some(SPEAKER_ID_ME));
}
