use super::*;

#[test]
fn person_profile_new_defaults() {
    let p = PersonProfile::new("Alice");
    assert_eq!(p.display_name, "Alice");
    assert!(p.aliases.is_empty());
    assert!(p.voice_embedding.is_none());
    assert!(p.observations.is_empty());
}

#[test]
fn person_profile_serde_with_observations() {
    let mut p = PersonProfile::new("Alice");
    p.observations.push(PersonObservation {
        at_meeting_id: "m-1".into(),
        kind: ObservationKind::ActionItemOwner,
        text: "Owns the launch checklist".into(),
        created_at: 100,
    });
    let json = serde_json::to_string(&p).unwrap();
    let back: PersonProfile = serde_json::from_str(&json).unwrap();
    assert_eq!(back.observations.len(), 1);
    assert_eq!(back.observations[0].kind, ObservationKind::ActionItemOwner);
}

#[test]
fn person_profile_tracked_defaults_true_on_legacy_json() {
    // Legacy JSON without the `tracked` field — back-compat check.
    let json = r#"{"id":"abc","display_name":"Alice","aliases":[],"voice_embedding":null,"observations":[],"created_at":0,"updated_at":0}"#;
    let p: PersonProfile = serde_json::from_str(json).unwrap();
    assert!(p.tracked, "tracked should default to true when absent");
}

#[test]
fn person_profile_tracked_false_roundtrips() {
    let mut p = PersonProfile::new("Bob");
    p.tracked = false;
    let json = serde_json::to_string(&p).unwrap();
    let back: PersonProfile = serde_json::from_str(&json).unwrap();
    assert!(!back.tracked);
}

#[test]
fn person_name_key_folds_unicode_case_so_opt_outs_match() {
    assert_eq!(person_name_key("ZOË"), person_name_key("Zoë"));
    assert_eq!(person_name_key("Ünal Alias"), person_name_key("ünal alias"));
    assert_eq!(person_name_key("ALICE"), "alice");
    assert!(person_names_match("ÉMILE", "émile"));
    assert!(!person_names_match("Zoe", "Zoë"));
    // Idempotent, so legacy ASCII-lowercased index rows rekey in place.
    for name in ["ZOË", "Straße", "İstanbul", "ΣΊΣΥΦΟΣ"] {
        let key = person_name_key(name);
        assert_eq!(person_name_key(&key), key, "{name}");
        assert_eq!(person_name_key(&name.to_ascii_lowercase()), key, "{name}");
    }
}

#[test]
fn observation_kind_serializes_snake_case() {
    let o = PersonObservation {
        at_meeting_id: "m".into(),
        kind: ObservationKind::ActionItemOwner,
        text: "x".into(),
        created_at: 0,
    };
    let json = serde_json::to_string(&o).unwrap();
    assert!(json.contains("\"kind\":\"action_item_owner\""));
}
