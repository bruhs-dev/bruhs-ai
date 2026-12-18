use super::{DeviceAppearance, ThemeFamily};

#[test]
fn theme_preset_preferences_preserve_light_and_dark_choices() {
    let presets = [
        ("bruhs", ThemeFamily::Bruhs),
        ("grove", ThemeFamily::Grove),
        ("ocean", ThemeFamily::Ocean),
        ("ember", ThemeFamily::Ember),
        ("iris", ThemeFamily::Iris),
    ];
    for (light, day) in presets {
        for (dark, night) in presets {
            let saved = serde_json::json!({
                "light_theme": light, "dark_theme": dark, "contrast": 112
            });
            let restored: DeviceAppearance = serde_json::from_value(saved).unwrap();
            assert_eq!((restored.light_theme, restored.dark_theme), (day, night));
            let exported = serde_json::to_value(restored).unwrap();
            assert_eq!(exported["light_theme"], light);
            assert_eq!(exported["dark_theme"], dark);
            assert_eq!(exported["contrast"], 112);
        }
    }
    let unknown: DeviceAppearance = serde_json::from_str(r#"{"dark_theme":"retired"}"#).unwrap();
    assert_eq!(unknown, DeviceAppearance::default());
}
