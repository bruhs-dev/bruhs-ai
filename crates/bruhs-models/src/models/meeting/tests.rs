use super::*;

#[test]
fn transcript_excerpt_links_require_one_finished_verbatim_match() {
    let mut segment = TranscriptSegment {
        id: "segment-1".into(),
        meeting_id: "meeting".into(),
        speaker_id: None,
        start_ms: 67_000,
        end_ms: 75_000,
        text: "Yes, ship the launch brief on Friday.".into(),
        confidence: 0.9,
        partial: false,
        speaker_confidence: None,
    };
    let quote = "Ship the launch brief on Friday";
    assert_eq!(segment.time_label(), "1:07");
    assert!(TranscriptSegment::find_excerpt(std::slice::from_ref(&segment), quote).is_some());
    assert!(TranscriptSegment::find_excerpt(&[segment.clone(), segment.clone()], quote).is_none());
    assert!(TranscriptSegment::find_excerpt(
        std::slice::from_ref(&segment),
        "Send the report on Friday"
    )
    .is_none());
    segment.partial = true;
    assert!(TranscriptSegment::find_excerpt(&[segment], quote).is_none());
}

#[test]
fn meeting_skip_observations_defaults_false_on_legacy_json() {
    // Legacy JSON without the `skip_observations` field.
    let m = Meeting::new("Test", 1_000.0);
    let mut json: serde_json::Value = serde_json::to_value(&m).unwrap();
    json.as_object_mut().unwrap().remove("skip_observations");
    let back: Meeting = serde_json::from_value(json).unwrap();
    assert!(
        !back.skip_observations,
        "skip_observations should default false"
    );
}

#[test]
fn meeting_skip_observations_roundtrips() {
    let mut m = Meeting::new("Test", 1_000.0);
    m.skip_observations = true;
    let json = serde_json::to_string(&m).unwrap();
    let back: Meeting = serde_json::from_str(&json).unwrap();
    assert!(back.skip_observations);
}

#[test]
fn meeting_new_starts_in_live_status() {
    let m = Meeting::new("Sync", 1_700_000_000_000.0);
    assert_eq!(m.title, "Sync");
    assert_eq!(m.status, MeetingStatus::Live);
    assert_eq!(m.started_at_ms, 1_700_000_000_000.0);
    assert!(m.ended_at_ms.is_none());
    assert_eq!(m.speakers.len(), 2);
    assert_eq!(m.speakers[0].id, "me");
    assert_eq!(m.speakers[1].id, "them");
    assert!(m.audio_path.is_none());
}

#[test]
fn meeting_status_default_is_ended() {
    assert_eq!(MeetingStatus::default(), MeetingStatus::Ended);
}

#[test]
fn meeting_roundtrip_with_speakers_and_summary() {
    let mut m = Meeting::new("Design review", 1_700_000_000_000.0);
    m.speakers.push(Speaker::new("Me"));
    m.summary = Some(MeetingSummary {
        tldr: "Discussed roadmap".into(),
        action_items: vec![ActionItem {
            text: "File ticket".into(),
            assignee_person_id: None,
            due_hint: Some("by Friday".into()),
        }],
        decisions: vec!["Ship behind a flag".into()],
        topics: vec![Topic {
            title: "Roadmap".into(),
            bullets: vec!["Q3 focus".into()],
        }],
        generated_by: "claude-opus-4-7".into(),
        generated_at: 1,
    });
    let json = serde_json::to_string(&m).unwrap();
    let _back: Meeting = serde_json::from_str(&json).unwrap();
}

#[test]
fn transcript_segment_roundtrip() {
    let s = TranscriptSegment {
        id: "seg-1".into(),
        meeting_id: "m-1".into(),
        speaker_id: Some("sp-1".into()),
        start_ms: 0,
        end_ms: 4_200,
        text: "Hello world".into(),
        confidence: 0.93,
        partial: false,
        speaker_confidence: Some(0.91),
    };
    let json = serde_json::to_string(&s).unwrap();
    let back: TranscriptSegment = serde_json::from_str(&json).unwrap();
    assert_eq!(s, back);
}

#[test]
fn transcript_confidence_can_be_explicitly_unknown() {
    let json = r#"{"id":"s","meeting_id":"m","speaker_id":null,"start_ms":0,"end_ms":1000,"text":"hello","confidence":null,"partial":false}"#;
    let decoded = serde_json::from_str::<TranscriptSegment>(json);
    assert!(
        decoded.is_ok(),
        "unknown confidence must decode: {decoded:?}"
    );
    let encoded = serde_json::to_value(decoded.unwrap()).unwrap();
    assert!(encoded["confidence"].is_null());
}

#[test]
fn transcript_segment_speaker_confidence_defaults_none_on_legacy_json() {
    // Legacy JSON without speaker_confidence — back-compat.
    let s = TranscriptSegment {
        id: "seg-2".into(),
        meeting_id: "m-1".into(),
        speaker_id: None,
        start_ms: 0,
        end_ms: 1_000,
        text: "hi".into(),
        confidence: 0.8,
        partial: false,
        speaker_confidence: None,
    };
    let mut json: serde_json::Value = serde_json::to_value(&s).unwrap();
    json.as_object_mut().unwrap().remove("speaker_confidence");
    let back: TranscriptSegment = serde_json::from_value(json).unwrap();
    assert!(
        back.speaker_confidence.is_none(),
        "speaker_confidence must default to None"
    );
}

#[test]
fn meeting_event_variants_tagged_with_kind() {
    let e = MeetingEvent::Started {
        meeting_id: "m-1".into(),
        started_at_ms: 1.0,
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"started\""));

    let e = MeetingEvent::Ended {
        meeting_id: "m-1".into(),
        ended_at_ms: 2.0,
        status: MeetingStatus::Ended,
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"ended\""));
    assert!(json.contains("\"status\":\"ended\""));
}

#[test]
fn segment_removed_serializes_with_kind() {
    let event = MeetingEvent::SegmentRemoved {
        meeting_id: "m-1".into(),
        segment_id: "chunk-1".into(),
    };
    let json = serde_json::to_string(&event).unwrap();
    assert!(json.contains("\"kind\":\"segment_removed\""));
    assert!(json.contains("\"segment_id\":\"chunk-1\""));
    let back: MeetingEvent = serde_json::from_str(&json).unwrap();
    assert!(matches!(
        back,
        MeetingEvent::SegmentRemoved { segment_id, .. } if segment_id == "chunk-1"
    ));
}

#[test]
fn transcription_completed_serializes_with_kind() {
    let e = MeetingEvent::TranscriptionCompleted {
        meeting_id: "m-1".into(),
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"transcription_completed\""));
    assert!(json.contains("\"meeting_id\":\"m-1\""));
    let back: MeetingEvent = serde_json::from_str(&json).unwrap();
    assert!(matches!(back, MeetingEvent::TranscriptionCompleted { .. }));
}

#[test]
fn speakers_linked_serializes_with_kind() {
    let e = MeetingEvent::SpeakersLinked {
        meeting_id: "m-2".into(),
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"speakers_linked\""));
    assert!(json.contains("\"meeting_id\":\"m-2\""));
    let back: MeetingEvent = serde_json::from_str(&json).unwrap();
    assert!(matches!(back, MeetingEvent::SpeakersLinked { meeting_id } if meeting_id == "m-2"));
}

#[test]
fn audio_level_serializes_with_kind() {
    let e = MeetingEvent::AudioLevel {
        meeting_id: "m-1".into(),
        mic_rms: 0.42,
        sys_rms: Some(0.21),
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"audio_level\""));
    assert!(json.contains("\"meeting_id\":\"m-1\""));
    assert!(json.contains("\"mic_rms\""));
    let back: MeetingEvent = serde_json::from_str(&json).unwrap();
    assert!(
        matches!(back, MeetingEvent::AudioLevel { meeting_id, mic_rms, sys_rms }
            if meeting_id == "m-1" && (mic_rms - 0.42).abs() < 1e-6 && sys_rms.is_some())
    );
}

#[test]
fn audio_activity_detected_serializes_with_kind() {
    let e = MeetingEvent::AudioActivityDetected {
        started_at_ms: 1_700_000_060_000.0,
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"audio_activity_detected\""));
    assert!(json.contains("\"started_at_ms\""));
    // No meeting_id — event fires before any meeting is created.
    assert!(!json.contains("\"meeting_id\""));
    let back: MeetingEvent = serde_json::from_str(&json).unwrap();
    assert!(
        matches!(back, MeetingEvent::AudioActivityDetected { started_at_ms } if started_at_ms == 1_700_000_060_000.0)
    );
}
