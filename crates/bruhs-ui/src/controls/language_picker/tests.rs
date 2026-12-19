use super::*;

#[test]
fn language_picker_opens_on_the_current_language_and_displays_aliases() {
    for (tag, label, value) in [
        ("", "Plain text", ""),
        ("txt", "Plain text", ""),
        ("RS", "Rust", "rust"),
        ("Pyi", "Python (Pyi)", "python"),
        ("custom語", "custom語", "custom語"),
    ] {
        let picker = LanguagePicker::new(tag);
        assert_eq!(LanguagePicker::label(tag), label);
        assert_eq!(picker.choice(picker.selected.unwrap()), Some(value));
    }
}

#[test]
fn language_picker_prioritizes_exact_aliases_and_matches_every_word() {
    let mut picker = LanguagePicker::new("rust");
    for (query, expected) in [
        ("  r  ", "r"),
        ("S", "asm"),
        ("  jSoNC ", "json"),
        ("c++", "cpp"),
        ("  plain TEXT ", ""),
        ("sharp C#", "csharp"),
        ("pwsh", "powershell"),
    ] {
        picker.filter(query.into());
        assert_eq!(picker.choice(picker.rows.items()[0].id), Some(expected));
    }
    picker.filter(String::new());
    assert_eq!(picker.choice(picker.selected.unwrap()), Some("rust"));
}

#[test]
fn language_picker_rejects_old_rows_across_searches_and_reopens() {
    let mut picker = LanguagePicker::new("custom語");
    let original = picker.selected.unwrap();
    picker.filter("CUSTOM語".into());
    assert_eq!(picker.choice(original), None);
    let custom = picker.rows.items()[0].id;
    assert_eq!(picker.choice(custom), Some("custom語"));
    assert_eq!(LanguagePicker::new("other").choice(custom), None);
    picker.filter("no matches".into());
    assert!(picker.rows.items().is_empty());
    assert_eq!(picker.choice(custom), None);
    assert_eq!(picker.choice(u64::MAX), None);
}
