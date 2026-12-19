use super::*;

#[test]
fn every_generated_format_is_accepted() {
    for raw in [
        "0b6f2c1e-8f3a-4c5e-9d2b-7a1f0e3c4d5b",
        "audio-1700000000000",
        "p-001",
        "p001",
        "local-abc123",
        "me",
        "them",
        "them_12",
        "name:Alice Smith",
        "name:  Zoë 李  ",
        "cal-test-roundtrip-0b6f2c1e",
    ] {
        assert_eq!(validate_id(raw), Ok(()), "{raw}");
        assert_eq!(
            MeetingId::try_from(raw).map(|id| id.to_string()),
            Ok(raw.to_string())
        );
    }
    assert!(validate_id(&ThreadId::new_v4().into_inner()).is_ok());
    assert!(validate_id(&"a".repeat(MAX_ID_LEN)).is_ok());
}

#[test]
fn url_structure_and_garbage_are_rejected() {
    for (raw, err) in [
        ("", IdError::Empty),
        (".", IdError::DotSegment),
        ("..", IdError::DotSegment),
        ("../capture/stop", IdError::ReservedCharacter('/')),
        ("a\\b", IdError::ReservedCharacter('\\')),
        ("a?x=1", IdError::ReservedCharacter('?')),
        ("a#frag", IdError::ReservedCharacter('#')),
        ("%2e%2e", IdError::ReservedCharacter('%')),
        ("a\nb", IdError::ControlCharacter),
        ("a\u{7f}", IdError::ControlCharacter),
    ] {
        assert_eq!(validate_id(raw), Err(err), "{raw:?}");
    }
    assert_eq!(
        validate_id(&"a".repeat(MAX_ID_LEN + 1)),
        Err(IdError::TooLong)
    );
}

#[test]
fn serde_is_a_bare_validated_string() {
    let id = PersonId::try_from("p-001").unwrap();
    assert_eq!(serde_json::to_string(&id).unwrap(), "\"p-001\"");
    assert_eq!(serde_json::from_str::<PersonId>("\"p-001\"").unwrap(), id);
    assert!(serde_json::from_str::<PersonId>("\"../x\"").is_err());
    assert!(serde_json::from_str::<PersonId>("\"\"").is_err());
    assert_eq!(id.as_str(), "p-001");
    assert_eq!("p-001".parse::<PersonId>(), Ok(id));
}
