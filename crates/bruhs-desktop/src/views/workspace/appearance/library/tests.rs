use super::{
    parse_jsonc, FileExt as _, InstalledTheme, Role, ThemeFamily, ThemeFile, ThemeLibrary,
    ThemeMode,
};

#[test]
fn theme_input_edits_leave_hover_colors_alone() {
    let hover = |fill: &str| {
        let json = serde_json::json!({
            "bruhs-theme": 1, "name": "Sea",
            "modes": {"dark": {"field": fill, "surface-strong": "#357084"}}
        });
        let theme = InstalledTheme::parse(&json.to_string()).unwrap();
        let restored = InstalledTheme::parse(&theme.json()).unwrap();
        assert_eq!(
            restored.file.colors_for(ThemeMode::Dark).unwrap()[&Role::Field],
            fill
        );
        restored.palette(ThemeMode::Dark).unwrap().surface[4]
    };
    assert_eq!(
        hover("#aaffaa"),
        hover("#111111"),
        "changing the input fill changed hover colors"
    );
    assert_eq!(hover("#aaffaa"), 0x357084);
}

#[test]
fn theme_css_roles_survive_export_without_replacing_saved_swatches() {
    let light = ThemeFamily::Grove.palette(ThemeMode::Light);
    let dark = ThemeFamily::Grove.palette(ThemeMode::Dark);
    let mut file = ThemeFile::seed("Orchard", light, dark);
    let css = r#"
            :root {
                --bruhs-palette: roles;
                --role-canvas: #fafafa;
                --role-surface: #ebebeb;
                --role-surface-card: #ffffff;
                --role-text: #121212;
                --role-text-secondary: #404040;
                --role-text-tertiary: #525252;
                --role-accent: #015947;
                --role-accent-fill: #003a33;
                --role-accent-soft-text: var(--role-text);
            }
            :root.dark {
                --role-canvas: #101010;
                --role-surface: #181818;
                --role-surface-card: #282828;
                --role-text: #ededed;
                --role-text-secondary: #cfcfcf;
                --role-text-tertiary: #ababab;
                --role-accent: #7cfacd;
                --role-accent-fill: #37c99b;
            }
        "#;
    file.set_css(css);
    let theme = InstalledTheme::try_from(file).unwrap();
    let restored = InstalledTheme::parse(&theme.json()).unwrap();
    assert_eq!(restored.file.css(), css);
    for (mode, surfaces, text, focus, fill) in [
        (
            ThemeMode::Light,
            [0xfafafa, 0xebebeb, 0xffffff],
            [0x121212, 0x404040, 0x525252],
            0x015947,
            0x003a33,
        ),
        (
            ThemeMode::Dark,
            [0x101010, 0x181818, 0x282828],
            [0xededed, 0xcfcfcf, 0xababab],
            0x7cfacd,
            0x37c99b,
        ),
    ] {
        let p = restored.palette(mode).unwrap();
        assert_eq!(p.surface[..3], surfaces);
        assert_eq!([p.text[0], p.text[3], p.text[4]], text);
        assert_eq!(p.accent[1], text[0]);
        assert_eq!([p.accent[3], p.accent[4]], [focus, fill]);
    }
    let mut original = restored.file;
    original.set_css("");
    let reset = InstalledTheme::try_from(original).unwrap();
    assert_eq!(reset.palette(ThemeMode::Light), Some(light));
    assert_eq!(reset.palette(ThemeMode::Dark), Some(dark));
}

#[test]
fn theme_file_round_trips_both_builtin_palettes() {
    for &family in ThemeFamily::ALL.iter() {
        let light = family.palette(ThemeMode::Light);
        let dark = family.palette(ThemeMode::Dark);
        let theme = InstalledTheme::try_from(ThemeFile::seed("Example", light, dark)).unwrap();
        let restored = InstalledTheme::parse(&theme.json()).unwrap();
        assert_eq!(restored.palette(ThemeMode::Light), Some(light));
        assert_eq!(restored.palette(ThemeMode::Dark), Some(dark));
    }
}

#[test]
fn damaged_theme_leaves_other_saved_themes_usable() {
    let saved = serde_json::json!({"themes":[null, {"bruhs-theme":1, "name":"Aurora",
            "modes":{"dark":{"canvas":"red"}}}], "light":"aurora", "dark":"aurora"});
    let library: ThemeLibrary = serde_json::from_value(saved).unwrap();
    assert_eq!(library.themes.len(), 1);
    assert_eq!(library.selection(ThemeMode::Dark), Some("aurora"));
    assert_eq!(library.selection(ThemeMode::Light), None);
}
#[test]
fn community_collection_refresh_preserves_local_edits_and_unrelated_selections() {
    use std::sync::Arc;
    let theme = |name: &str, mode: ThemeMode, color: &str| {
        let mut file = ThemeFile::single(
            name.into(),
            name.into(),
            mode,
            [(Role::Canvas, String::from(color))].into(),
        );
        file.set_collection("open-vsx:studio.harbor", "Harbor");
        Arc::new(InstalledTheme::try_from(file).unwrap())
    };
    let collection = "open-vsx:studio.harbor";
    let dark = theme("night", ThemeMode::Dark, "#122331");
    let light = theme("day", ThemeMode::Light, "#fdfbf8");
    let mut lib = ThemeLibrary::default();
    lib.replace_collection(collection, &[], vec![dark, light.clone()])
        .unwrap();
    lib.select(ThemeMode::Dark, Some("night".into()));
    lib.select(ThemeMode::Light, Some("day".into()));
    let initial = lib.collection(collection);
    let edited = theme("night", ThemeMode::Dark, "#161410");
    lib.themes[0] = edited;
    let before = lib.clone();
    assert!(lib
        .replace_collection(collection, &initial, vec![light.clone()])
        .is_err());
    assert_eq!(lib, before);
    let current = lib.collection(collection);
    lib.replace_collection(collection, &current, vec![light])
        .unwrap();
    assert_eq!(lib.selection(ThemeMode::Light), Some("day"));
    assert_eq!(lib.selection(ThemeMode::Dark), None);
}

#[test]
fn jsonc_strips_comments_trailing_commas_and_bom_without_touching_strings() {
    let input = "\u{feff}{\n  // line comment\n  \"url\": \"https://example.com/*not*/\",\n  /* block\n     comment */\n  \"list\": [1, 2,],\n}\n";
    let value: serde_json::Value = parse_jsonc(input).unwrap();
    assert_eq!(value["url"], "https://example.com/*not*/");
    assert_eq!(value["list"], serde_json::json!([1, 2]));
}
