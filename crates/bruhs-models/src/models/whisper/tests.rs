use super::*;

#[test]
fn default_is_base_en() {
    assert_eq!(WhisperModel::default(), WhisperModel::BaseEn);
}

#[test]
fn descriptors_have_nonempty_fields() {
    for m in WhisperModel::all() {
        let d = m.descriptor();
        assert!(!d.filename.is_empty());
        assert_eq!(d.sha256.len(), 64);
        assert!(d
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert!(d.size_bytes > 0);
        assert!(d.url.starts_with("https://"));
        assert!(d.size_mb > 0);
    }
}

#[test]
fn serde_roundtrip_snake_case() {
    let m = WhisperModel::LargeV3Turbo;
    let json = serde_json::to_string(&m).unwrap();
    assert_eq!(json, "\"large_v3_turbo\"");
    let back: WhisperModel = serde_json::from_str(&json).unwrap();
    assert_eq!(back, m);
}

#[test]
fn keys_are_unique() {
    let mut seen = std::collections::HashSet::new();
    for m in WhisperModel::all() {
        assert!(seen.insert(m.key()), "duplicate key: {}", m.key());
    }
}
