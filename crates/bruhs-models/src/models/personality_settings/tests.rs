use super::*;
#[test]
fn default_is_on() {
    assert!(PersonalitySettings::default().extract_observations);
}
#[test]
fn legacy_deserialize_without_field() {
    let s: PersonalitySettings = serde_json::from_str("{}").unwrap();
    assert!(s.extract_observations);
}
