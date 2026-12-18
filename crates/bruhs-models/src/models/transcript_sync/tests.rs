use super::*;

#[test]
fn record_and_snapshot_validation_check_corruption_beyond_the_first_page() {
    let records = (0..123)
        .map(|index| segment(&format!("s{index}"), "Saved words ΟΣ", index == 122))
        .collect::<Vec<_>>();
    let before = records.clone();
    assert_eq!(validate_transcript_records("m", &records), Ok(()));
    assert_eq!(records, before);
    let corruptions: [fn(&mut TranscriptSegment); 12] = [
        |record| record.id.clear(),
        |record| record.id = "bad\nid".into(),
        |record| record.id = "x".repeat(1025),
        |record| record.id = "s0".into(),
        |record| record.meeting_id = "foreign".into(),
        |record| record.speaker_id = Some(" ".into()),
        |record| record.speaker_id = Some("x".repeat(1025)),
        |record| {
            record.start_ms = 11;
            record.end_ms = 10;
        },
        |record| record.confidence = f32::NAN,
        |record| record.speaker_confidence = Some(f32::INFINITY),
        |record| record.text = "x".repeat(64 * 1024 + 1),
        |record| record.id = "\n\t".into(),
    ];
    for corrupt in corruptions {
        let mut records = records.clone();
        corrupt(&mut records[122]);
        // Debug preserves NaN for the immutability check; float equality does not.
        let before = format!("{records:?}");
        assert_eq!(
            validate_transcript_records("m", &records),
            Err(TranscriptValidationError::InvalidSegments)
        );
        assert_eq!(
            validate_transcript_snapshot("m", &[], &mut records),
            Err(TranscriptValidationError::InvalidSegments)
        );
        assert_eq!(format!("{records:?}"), before);
    }
    let mut too_many = vec![segment("s", "saved", true); MAX_TRANSCRIPT_SEGMENTS + 1];
    assert_eq!(
        validate_transcript_records("m", &too_many),
        Err(TranscriptValidationError::TooLarge)
    );
    assert_eq!(
        validate_transcript_snapshot("m", &[], &mut too_many),
        Err(TranscriptValidationError::TooLarge)
    );
}

fn segment(id: &str, text: &str, partial: bool) -> TranscriptSegment {
    TranscriptSegment {
        id: id.into(),
        meeting_id: "m".into(),
        speaker_id: Some("me".into()),
        start_ms: 0,
        end_ms: 10,
        text: text.into(),
        confidence: 0.9,
        partial,
        speaker_confidence: None,
    }
}

#[test]
fn each_refusal_has_its_own_variant_and_unchanged_text() {
    assert_eq!(
        validate_transcript_records("", &[]),
        Err(TranscriptValidationError::TooLarge)
    );
    let mut foreign = segment("s", "hi", false);
    foreign.meeting_id = "other".into();
    assert_eq!(
        validate_transcript_records("m", &[foreign]),
        Err(TranscriptValidationError::InvalidSegments)
    );
    let saved = [segment("s", "hello", false)];
    assert_eq!(
        validate_transcript_snapshot("m", &saved, &mut [segment("s", "edited", false)]),
        Err(TranscriptValidationError::RewritesFinalizedSpeech)
    );
    assert_eq!(
        validate_transcript_snapshot("m", &saved, &mut []),
        Err(TranscriptValidationError::RemovesSavedSegment)
    );
    assert_eq!(
        validate_transcript_snapshot("m", &[segment("p", "draft", true)], &mut []),
        Ok(())
    );
    assert_eq!(
        TranscriptValidationError::RewritesFinalizedSpeech.to_string(),
        "A capture replay cannot rewrite finalized speech."
    );
}
