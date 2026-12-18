use super::{language, syntax, LANGUAGES};

#[test]
fn fence_language_menu_has_distinct_typeable_tags_and_native_grammars() {
    let (plain, grammars) = LANGUAGES.split_first().unwrap();
    assert!(plain.id.is_empty());
    for pair in grammars.windows(2) {
        assert!(pair[0].label.to_ascii_lowercase() < pair[1].label.to_ascii_lowercase());
    }
    let mut ids = std::collections::BTreeSet::new();
    for item in LANGUAGES {
        assert!(ids.insert(item.id), "duplicate {}", item.id);
        assert_eq!(language(item.tag).unwrap().id, item.id, "{}", item.tag);
        if !item.id.is_empty() {
            assert_eq!(syntax::canonical_language(item.id), Some(item.id));
            assert!(syntax::supports(item.id));
        }
    }
}

#[test]
fn fence_language_uses_native_aliases_without_guessing_unknown_tags() {
    for tag in [
        "Pyi", "C++", "jsonc", "patch", "s", "hPP", "js", "rs", "golang", "Plist", "pwsh", "yml",
    ] {
        let expected = syntax::canonical_language(tag).unwrap();
        assert_eq!(language(tag).unwrap().id, expected);
    }
    for tag in ["", "TXT", "Text", "plaintext"] {
        assert_eq!(language(tag).unwrap().id, "");
    }
    for tag in [" ", "ts-extra", "custom語"] {
        assert!(language(tag).is_none());
    }
}
