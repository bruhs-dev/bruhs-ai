use super::*;

fn fixture(id: &str) -> TranscriptSegment {
    TranscriptSegment {
        id: id.into(),
        meeting_id: "m-1".into(),
        speaker_id: None,
        start_ms: 0,
        end_ms: 1_000,
        text: "hello".into(),
        confidence: 1.0,
        partial: false,
        speaker_confidence: None,
    }
}

#[test]
fn append_then_load_roundtrip() {
    let path = std::env::temp_dir().join(format!(
        "bruhs-jsonl-rt-{}.jsonl",
        bruhs_models::Uuid::new_v4()
    ));
    append_segment(&path, &fixture("s-1")).unwrap();
    append_segment(&path, &fixture("s-2")).unwrap();
    let loaded = load_segments(&path).unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0].id, "s-1");
    assert_eq!(loaded[1].id, "s-2");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn unknown_confidence_round_trips_through_the_capture_log_as_null() {
    let file = bruhs_os::temp::NamedTempFile::new().unwrap();
    let mut segment = fixture("unknown");
    segment.confidence = TranscriptSegment::UNKNOWN_CONFIDENCE;
    append_segment(file.path(), &segment).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file.path()).unwrap()).unwrap();
    assert!(value["confidence"].is_null());
    assert_eq!(load_snapshot(file.path()).unwrap(), vec![segment]);
}

#[test]
fn load_returns_empty_when_missing() {
    let path = std::env::temp_dir().join(format!(
        "bruhs-jsonl-missing-{}.jsonl",
        bruhs_models::Uuid::new_v4()
    ));
    let loaded = load_segments(&path).unwrap();
    assert!(loaded.is_empty());
}

#[test]
fn write_all_replaces_file() {
    let tmp = bruhs_os::temp::NamedTempFile::new().unwrap();
    let path = tmp.path();
    append_segment(path, &fixture("a")).unwrap();
    append_segment(path, &fixture("b")).unwrap();
    let mut seg = fixture("a");
    seg.speaker_id = Some("me".into());
    write_all(path, &[seg]).unwrap();
    let loaded = load_segments(path).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].speaker_id.as_deref(), Some("me"));
}

#[test]
fn load_skips_malformed_lines() {
    let path = std::env::temp_dir().join(format!(
        "bruhs-jsonl-bad-{}.jsonl",
        bruhs_models::Uuid::new_v4()
    ));
    std::fs::write(&path, b"not json\n{\"id\":\"s-1\",\"meeting_id\":\"m\",\"speaker_id\":null,\"start_ms\":0,\"end_ms\":1,\"text\":\"x\",\"confidence\":1.0,\"partial\":false}\n").unwrap();
    let loaded = load_segments(&path).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, "s-1");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn synchronization_does_not_treat_a_damaged_line_as_a_smaller_transcript() {
    let mut file = bruhs_os::temp::NamedTempFile::new().unwrap();
    append_segment(file.path(), &fixture("original")).unwrap();
    file.write_all(b"{incomplete\n").unwrap();
    let original = std::fs::read(file.path()).unwrap();
    assert!(load_snapshot(file.path()).is_err());
    assert_eq!(std::fs::read(file.path()).unwrap(), original);
}

#[test]
fn failed_diarization_write_preserves_the_complete_original() {
    let file = bruhs_os::temp::NamedTempFile::new().unwrap();
    append_segment(file.path(), &fixture("original")).unwrap();
    let original = std::fs::read(file.path()).unwrap();
    let mut invalid = fixture("bad");
    invalid.confidence = f32::NAN;
    assert!(write_all(file.path(), &[fixture("would-have-replaced"), invalid]).is_err());
    assert_eq!(std::fs::read(file.path()).unwrap(), original);
}
