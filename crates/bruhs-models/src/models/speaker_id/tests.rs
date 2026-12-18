use super::*;

fn sp(id: &str, label: &str) -> Speaker {
    Speaker {
        id: id.into(),
        label: label.into(),
        person_id: None,
        color: None,
    }
}

#[test]
fn parse_me_them() {
    assert_eq!(SpeakerId::parse("me"), Some(SpeakerId::Me));
    assert_eq!(SpeakerId::parse("them"), Some(SpeakerId::Them));
}

#[test]
fn parse_cluster() {
    assert_eq!(SpeakerId::parse("them_1"), Some(SpeakerId::Cluster(1)));
    assert_eq!(SpeakerId::parse("them_99"), Some(SpeakerId::Cluster(99)));
}

#[test]
fn parse_named() {
    assert_eq!(
        SpeakerId::parse("name:Alice"),
        Some(SpeakerId::Named("Alice".into()))
    );
    // trimmed
    assert_eq!(
        SpeakerId::parse("name:  Bob  "),
        Some(SpeakerId::Named("Bob".into()))
    );
}

#[test]
fn parse_rejects_unknown() {
    assert_eq!(SpeakerId::parse(""), None);
    assert_eq!(SpeakerId::parse("them_abc"), None);
    assert_eq!(SpeakerId::parse("name:"), None);
    assert_eq!(SpeakerId::parse("name:   "), None);
    assert_eq!(SpeakerId::parse("random_thing"), None);
}

#[test]
fn roundtrip() {
    for raw in ["me", "them", "them_0", "them_42", "name:Alice"] {
        let parsed = SpeakerId::parse(raw).expect("parses");
        assert_eq!(parsed.to_raw(), raw);
    }
}

#[test]
fn resolve_user_rename_wins() {
    let speakers = vec![sp("them_1", "Alice")];
    let id = SpeakerIdentity::resolve(Some("them_1"), &speakers);
    assert_eq!(id.display, "Alice");
    assert_eq!(id.color_index, ColorIndex::Cluster(1));
}

#[test]
fn resolve_falls_back_to_default_label() {
    let speakers: Vec<Speaker> = vec![];
    assert_eq!(
        SpeakerIdentity::resolve(Some("me"), &speakers).display,
        "Me"
    );
    assert_eq!(
        SpeakerIdentity::resolve(Some("them"), &speakers).display,
        "Them"
    );
    assert_eq!(
        SpeakerIdentity::resolve(Some("them_3"), &speakers).display,
        "Speaker 3"
    );
    assert_eq!(
        SpeakerIdentity::resolve(Some("name:Carol"), &speakers).display,
        "Carol"
    );
}

#[test]
fn resolve_unknown() {
    assert_eq!(SpeakerIdentity::resolve(None, &[]).display, "Unknown");
    assert_eq!(
        SpeakerIdentity::resolve(Some("garbage"), &[]).display,
        "Unknown"
    );
    assert_eq!(
        SpeakerIdentity::resolve(Some("them_xyz"), &[]).color_index,
        ColorIndex::Unknown
    );
}
