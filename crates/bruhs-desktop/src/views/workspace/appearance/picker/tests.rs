use super::super::library::ThemeLibrary;
use super::{distinguish_preset, ThemeChoice, ThemeFamily, ThemeMode};

#[test]
fn theme_preset_names_keep_picker_keys_and_custom_choices_separate() {
    for (family, key, label) in [
        (ThemeFamily::Bruhs, "Bruhs", "Bruhs"),
        (ThemeFamily::Grove, "Grove", "Pandan"),
        (ThemeFamily::Ocean, "Ocean", "Blueberry"),
        (ThemeFamily::Ember, "Ember", "Persimmon"),
        (ThemeFamily::Iris, "Iris", "Mangosteen"),
    ] {
        let preset = ThemeChoice::BuiltIn(family);
        assert_eq!(preset.key(), key);
        assert_eq!(preset.label(), label);
        assert_eq!(preset.duplicate().name, format!("{label} copy"));
        let id = label.to_ascii_lowercase();
        let custom_id = if family == ThemeFamily::Bruhs {
            "handmade"
        } else {
            id.as_str()
        };
        let saved = serde_json::json!({
            "themes": [{"bruhs-theme":1, "id":custom_id, "name":label,
                "modes":{"dark":{"canvas":"#151921"}}}],
            "dark":custom_id
        });
        let library: ThemeLibrary = serde_json::from_value(saved).unwrap();
        assert_eq!(library.selection(ThemeMode::Dark), Some(custom_id));
        let installed = library.find(custom_id).unwrap().clone();
        let custom = ThemeChoice::Custom(installed.clone());
        assert_eq!(custom.label(), format!("Custom {label}"));
        assert_eq!(custom.key(), format!("custom-{custom_id}"));
        assert_eq!(custom.duplicate().name, format!("{label} copy"));
        assert_eq!(installed.file.name, label);
        assert_eq!(
            distinguish_preset(&id, "Collection"),
            format!("Collection {id}")
        );
    }
    assert_eq!(distinguish_preset("Nightfall", "Custom"), "Nightfall");
}
