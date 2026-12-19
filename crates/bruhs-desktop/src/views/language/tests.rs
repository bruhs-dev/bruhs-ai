use super::*;
#[test]
fn system_language_uses_the_first_supported_device_preference() {
    assert_eq!(Language::negotiate(["zh-Hant-TW", "de-CH"]), Language::De);
    assert_eq!(Language::negotiate(["pt_BR", "en-US"]), Language::PtBr);
    assert_eq!(Language::negotiate(["zh-Hans-CN"]), Language::Zh);
    assert_eq!(Language::negotiate(["it", "nl"]), Language::En);
}
#[test]
fn saved_language_tags_match_the_picker_and_legacy_devices_start_in_english() {
    assert_eq!(Language::default(), Language::En);
    for &(language, tag, _) in LANGUAGES {
        assert_eq!(serde_json::to_value(language).unwrap(), tag);
        assert_eq!(
            serde_json::from_value::<Language>(tag.into()).unwrap(),
            language
        );
    }
    assert_eq!(Language::Zh.text("Language"), "语言");
    assert_eq!(Language::Ja.text("Language"), "言語");
}

#[test]
fn language_catalog_covers_each_locale_without_duplicate_sources() {
    let rows = include_str!("../language/settings.tsv").lines().count();
    assert_eq!(rows, MESSAGES.len());
    for (source, cells) in MESSAGES.iter() {
        assert!(!source.is_empty() && cells.iter().all(|c| !c.trim().is_empty()));
    }
}
