use super::*;

#[test]
fn google_colors_map_to_the_nearest_token() {
    // Google's event-color palette, by name.
    for (hex, token) in [
        ("#d50000", Some("lychee")),     // Tomato
        ("#e67c73", Some("lychee")),     // Flamingo
        ("#f4511e", Some("persimmon")),  // Tangerine
        ("#f6bf26", Some("durian")),     // Banana
        ("#33b679", Some("pandan")),     // Sage
        ("#0b8043", Some("pandan")),     // Basil
        ("#039be5", Some("blueberry")),  // Peacock
        ("#3f51b5", Some("blueberry")),  // Blueberry
        ("#7986cb", Some("blueberry")),  // Lavender
        ("#8e24aa", Some("mangosteen")), // Grape
        ("#f691b2", Some("dragonfruit")),
        ("#616161", None), // Graphite
        ("#c2c2c2", None),
        ("9fe1e7", Some("blueberry")),
        ("#12345", None),
        ("#zzzzzz", None),
    ] {
        assert_eq!(calendar_color_token(hex), token, "{hex}");
    }
}

#[test]
fn new_google_sets_sensible_defaults() {
    let c = Calendar::new_google("primary", "Bryant", true);
    assert_eq!(c.source, EventSource::Google);
    assert_eq!(c.provider_id.as_deref(), Some("primary"));
    assert_eq!(c.name, "Bryant");
    assert!(c.primary);
    assert!(c.sync_enabled, "primary calendar defaults to sync_enabled");
    assert!(c.last_synced_at.is_none());
}

#[test]
fn new_google_non_primary_is_opt_in() {
    let c = Calendar::new_google("xyz@group.calendar.google.com", "Team", false);
    assert!(!c.primary);
    assert!(!c.sync_enabled);
}

#[test]
fn calendar_serde_roundtrip() {
    let c = Calendar {
        id: "cal-1".into(),
        source: EventSource::Google,
        provider_id: Some("primary".into()),
        name: "Bryant".into(),
        color: Some("persimmon".into()),
        sync_enabled: true,
        primary: true,
        last_synced_at: Some(1_700_000_000_000),
        account: Some("0123456789abcdef".into()),
    };
    let json = serde_json::to_string(&c).unwrap();
    let back: Calendar = serde_json::from_str(&json).unwrap();
    assert_eq!(c, back);
}

/// A calendar saved by an older build has no account: it reads as the
/// legacy account's, and writes back without the field.
#[test]
fn a_calendar_without_an_account_is_the_legacy_accounts() {
    let old = r#"{"id":"cal-1","source":"google","provider_id":"primary","name":"Me","color":null,"sync_enabled":true,"primary":true,"last_synced_at":null}"#;
    let c: Calendar = serde_json::from_str(old).unwrap();
    assert_eq!(c.account, None);
    assert_eq!(
        crate::google_account(c.account.as_deref()),
        crate::LEGACY_GOOGLE_ACCOUNT
    );
    assert!(!serde_json::to_string(&c).unwrap().contains("account"));
}
