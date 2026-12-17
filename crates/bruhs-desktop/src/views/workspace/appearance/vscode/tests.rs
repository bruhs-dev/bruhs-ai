use super::super::color_families;
use super::super::library::{reserved, InstalledTheme};
use bruhs_ui::theme::ThemeMode;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn import(source: Value) -> InstalledTheme {
    let theme = InstalledTheme::parse(&source.to_string()).unwrap();
    let recovered = InstalledTheme::parse(&theme.json()).unwrap();
    assert_eq!(recovered, theme);
    theme
}

#[test]
fn vscode_theme_resolves_transparency_on_the_owning_surface() {
    let theme = import(json!({
        "name": "Signal Study",
        "colors": {
            "editor.background": "#000",
            "sideBar.background": "#fff5",
            "list.hoverBackground": "#f009",
            "terminal.background": "#036",
            "terminal.selectionBackground": "#ffffff55",
            "terminalCursor.foreground": "#ff000000",
            "textCodeBlock.background": "#123456ff"
        }
    }));
    let colors = &theme.file.colors;
    assert_eq!(colors["sidebar"], "#555555");
    assert_eq!(colors["sidebarRowHover"], "#bb2222");
    assert_eq!(colors["terminalBackground"], "#003366");
    assert_eq!(colors["terminalSelection"], "#557799");
    assert_eq!(colors["terminalCursor"], colors["terminalBackground"]);
    assert_eq!(colors["codeBackground"], "#123456");
    let palette = theme.palette(ThemeMode::Dark).unwrap();
    assert_eq!(palette.surface[0], 0);
    assert_eq!(palette.surface[1], 0x555555);
}

#[test]
fn vscode_theme_keeps_named_workbench_colors_separate_from_syntax() {
    let source = json!({
        "displayName": "Map Room",
        "name": "internal",
        "colors": {
            "editor.background": "#F2F4EB",
            "editor.foreground": "#173401",
            "focusBorder": "#501070",
            "button.background": "#105070",
            "terminal.foreground": "#301040",
            "terminal.background": "#fff"
        }
    });
    let theme = import(source.clone());
    assert_eq!(theme.file.name, "Map Room");
    assert_eq!(theme.file.id, "map-room");
    assert_eq!(theme.file.appearance, ThemeMode::Light);
    let palette = theme.palette(ThemeMode::Light).unwrap();
    assert_eq!(palette.surface[0], 0xf2f4eb);
    assert_eq!(palette.text[0], 0x173401);
    assert_eq!(theme.file.colors["focus"], "#501070");
    assert_eq!(theme.file.colors["messageAction"], "#105070");
    assert_eq!(theme.file.colors["terminalForeground"], "#301040");

    let mut syntax = source;
    syntax["tokenColors"] = json!([{"scope": "keyword", "settings": {"foreground":"#ff0000"}}]);
    syntax["colors"]["exampleExtension.badge"] = json!("#ff0000");
    assert_eq!(import(syntax), theme);
}

fn luminance([r, g, b, alpha]: [u8; 4]) -> f64 {
    assert_eq!(alpha, 255);
    let channel = |byte: u8| {
        let value = f64::from(byte) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

#[test]
fn vscode_theme_supplies_readable_text_even_for_invisible_source_ink() {
    for background in ["#080510", "#fff", "#767676", "#757575", "#cde", "#173901"] {
        let theme = import(json!({"colors": {
            "editor.background": background,
            "editor.foreground": background,
            "sideBar.background": "#fee",
            "sideBar.foreground": "#fff",
            "terminal.background": "#030",
            "terminal.foreground": "#fff0",
            "button.background": "#080838",
            "button.foreground": "#000",
            "editor.findMatchBackground": "#ffa",
            "editor.findMatchForeground": "#fff"
        }}));
        let colors = &theme
            .installed_palette(theme.file.appearance)
            .unwrap()
            .roles;
        for (text, surface) in [
            ("text", "canvas"),
            ("textMuted", "canvas"),
            ("placeholder", "input"),
            ("sidebarForeground", "sidebar"),
            ("terminalForeground", "terminalBackground"),
            ("messageActionForeground", "messageAction"),
            ("searchMatchActiveForeground", "searchMatchActiveBackground"),
        ] {
            let a = luminance(colors[text]);
            let b = luminance(colors[surface]);
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(
                ratio >= 4.5,
                "{background}: {text} on {surface} has contrast {ratio}"
            );
        }
    }
}

#[test]
fn vscode_theme_preserves_legible_gray_and_replaces_the_next_lighter_step() {
    let on_white = |gray: &str| {
        let theme = import(json!({
            "colors": {"editor.background": "#fff", "editor.foreground": gray}
        }));
        theme.installed_palette(ThemeMode::Light).unwrap().roles["text"]
    };
    assert_eq!(on_white("#767676"), [118, 118, 118, 255]);
    let corrected = on_white("#777777");
    assert!(1.05 / (luminance(corrected) + 0.05) >= 4.5);
}

#[test]
fn vscode_theme_fills_the_native_schema_without_overwriting_a_builtin() {
    let required: BTreeSet<_> = color_families::roles().collect();
    assert_eq!(required.len(), 61);
    assert_eq!(required.len(), color_families::roles().count());
    for (kind, color, mode) in [
        ("hc-light", "#223", ThemeMode::Light),
        ("hc-black", "#fed", ThemeMode::Dark),
        ("light", "#eee", ThemeMode::Light),
        ("dark", "#111", ThemeMode::Dark),
    ] {
        let theme = import(json!({
            "type": kind, "name": "Bruhs",
            "colors": {"editor.background": color}
        }));
        assert_eq!(theme.file.appearance, mode);
        assert!(!theme.file.id.is_empty());
        assert!(!reserved(&theme.file.id));
        let installed = theme.installed_palette(mode).unwrap();
        let actual: BTreeSet<_> = installed.roles.keys().map(String::as_str).collect();
        assert_eq!(actual, required);
        assert!(installed.roles.values().all(|rgba| rgba[3] == 255));
    }
}

#[test]
fn vscode_theme_requires_a_canvas_and_recovers_from_invalid_optional_colors() {
    for invalid in [
        json!(null),
        json!("#12"),
        json!("var(--paint)"),
        json!([123]),
    ] {
        let mut source = json!({"colors":{"editor.background": invalid}});
        assert!(InstalledTheme::parse(&source.to_string()).is_err());
        source["colors"] = json!({
            "editor.background": "#fff",
            "editor.foreground": invalid,
            "foreground": "#142331"
        });
        assert_eq!(import(source).file.colors["text"], "#142331");
    }
}

#[test]
fn vscode_accepts_comments_and_trailing_commas() {
    let jsonc = r##"{ // VS Code accepts comments in a color theme.
        "displayName":"Lake", "colors":{"editor.background":"#cde",}, /* toolbar inherits */
    }"##;
    let theme = InstalledTheme::parse(jsonc).unwrap();
    assert_eq!(theme.file.colors["canvas"], "#ccddee");
    let exported = theme.json();
    assert_eq!(InstalledTheme::parse(&exported).unwrap(), theme);
    assert!(InstalledTheme::parse(&format!("/* invalid JSON */ {exported}")).is_err());
    assert!(InstalledTheme::parse(r#"{"tokenColors":[]}"#)
        .unwrap_err()
        .contains("editor.background"));
    assert!(InstalledTheme::parse("{\"colors\":{}, /* unterminated }").is_err());
}

#[test]
fn theme_input_fill_is_independent_of_buttons_and_outlines() {
    let mut source = json!({"colors": {
        "editor.background": "#000",
        "input.background": "#fff",
        "input.placeholderForeground": "#222",
        "button.background": "#fff",
        "input.border": "#c30"
    }});
    let theme = import(source.clone());
    assert_eq!(
        theme.file.colors["input"], "#ffffff",
        "button color displaced the input fill"
    );
    assert_eq!(theme.file.colors["placeholder"], "#222222");
    source["colors"]["input.background"] = json!("#fff0");
    let transparent = import(source.clone());
    assert_eq!(transparent.file.colors["input"], "#000000");
    assert_ne!(transparent.file.colors["placeholder"], "#222222");
    assert_eq!(
        theme.palette(ThemeMode::Dark).unwrap().text,
        transparent.palette(ThemeMode::Dark).unwrap().text
    );
    source["colors"]
        .as_object_mut()
        .unwrap()
        .remove("input.background");
    let absent = import(source.clone());
    source["colors"]
        .as_object_mut()
        .unwrap()
        .remove("input.border");
    assert_eq!(absent, import(source));
}

#[test]
fn theme_generated_labels_follow_their_imported_surfaces() {
    for (canvas, panel) in [
        ("#fff", "#000"),
        ("#000", "#fff"),
        ("#fff", "#333"),
        ("#000", "#ccc"),
    ] {
        let theme = import(json!({"colors": {
            "editor.background": canvas,
            "textCodeBlock.background": panel,
            "sideBar.background": panel,
            "list.activeSelectionBackground": panel
        }}));
        let colors = &theme
            .installed_palette(theme.file.appearance)
            .unwrap()
            .roles;
        for (label, background) in [
            ("codeForeground", "codeBackground"),
            ("sidebarMutedForeground", "sidebar"),
            ("accentSurfaceForeground", "accentSurface"),
        ] {
            let a = luminance(colors[label]);
            let b = luminance(colors[background]);
            assert!(
                (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                "generated label lost contrast on imported surface {background} for {canvas}"
            );
        }
        let palette = theme.palette(theme.file.appearance).unwrap();
        let surface = luminance(colors["canvas"]);
        for color in [palette.text[1], palette.text[2], palette.accent[1]] {
            let [_, r, g, b] = color.to_be_bytes();
            let ink = luminance([r, g, b, 255]);
            assert!(
                (ink.max(surface) + 0.05) / (ink.min(surface) + 0.05) >= 4.5,
                "panel ink leaked onto the workspace for {canvas}"
            );
        }
    }
}

#[test]
fn theme_generated_palette_meets_contrast_after_export() {
    for background in [
        "#000", "#fff", "#757575", "#767676", "#777777", "#f00", "#0f0", "#00f",
    ] {
        for accent in [background, "#fff", "#000", "#c9f", "#fb2"] {
            let theme = import(json!({"colors": {
                "editor.background": background,
                "textLink.foreground": accent
            }}));
            let colors = &theme
                .installed_palette(theme.file.appearance)
                .unwrap()
                .roles;
            let ratio = |a: &str, b: &str| {
                let a = luminance(colors[a]);
                let b = luminance(colors[b]);
                (a.max(b) + 0.05) / (a.min(b) + 0.05)
            };
            for (ink, surface) in [
                ("text", "canvas"),
                ("secondaryLabel", "canvas"),
                ("iconMuted", "canvas"),
                ("textMuted", "canvas"),
                ("mutedForeground", "muted"),
                ("placeholder", "input"),
                ("toolbarForeground", "toolbar"),
                ("toolbarControlForeground", "toolbarControl"),
                ("sidebarForeground", "sidebar"),
                ("sidebarMutedForeground", "sidebar"),
                ("terminalForeground", "terminalBackground"),
                ("codeForeground", "codeBackground"),
                ("messageForeground", "messageSurface"),
                ("messageActionForeground", "messageAction"),
                ("messageActionForeground", "messageActionHover"),
                ("secondaryForeground", "secondary"),
                ("accentForeground", "accent"),
                ("accentSurfaceForeground", "accentSurface"),
                ("searchMatchForeground", "searchMatchBackground"),
                ("searchMatchActiveForeground", "searchMatchActiveBackground"),
                ("error", "canvas"),
                ("warning", "canvas"),
                ("update", "canvas"),
                ("errorForeground", "errorSurface"),
                ("warningForeground", "warningSurface"),
                ("updateForeground", "updateSurface"),
            ] {
                assert!(
                    ratio(ink, surface) >= 4.5,
                    "{ink} on {surface} for {background} and {accent}"
                );
            }
            assert!(ratio("focus", "canvas") >= 3.0);
        }
    }
}

#[test]
fn theme_guided_and_imported_colors_share_the_same_defaults() {
    use super::super::color_families::guided;
    for (mode, canvas, accent) in [
        (ThemeMode::Light, "#f8fcff", "#5d1162"),
        (ThemeMode::Dark, "#191018", "#ffdd55"),
        (ThemeMode::Dark, "#777777", "#777777"),
    ] {
        let source = [
            ("canvas".into(), canvas.into()),
            ("accent".into(), accent.into()),
        ]
        .into();
        let generated = guided(&source, mode);
        let theme = import(json!({"colors": {
            "editor.background": canvas,
            "textLink.foreground": accent
        }}));
        assert_eq!(generated["canvas"], canvas);
        assert_eq!(generated["accent"], accent);
        assert_eq!(generated, theme.file.colors);
    }
}

#[test]
fn theme_workbench_colors_are_composited_before_choosing_labels() {
    let theme = import(json!({"colors":{
        "editor.background": "#000",
        "sideBar.background": "#fff",
        "sideBar.foreground": "#000c",
        "list.activeSelectionBackground": "#fff",
        "list.activeSelectionForeground": "#134",
        "button.background": "#fff",
        "button.foreground": "#246",
        "focusBorder": "#def",
        "textLink.foreground": "#abf"
    }}));
    let colors = &theme.file.colors;
    assert_eq!(colors["sidebarForeground"], "#333333");
    assert_eq!(colors["accentSurfaceForeground"], "#113344");
    assert_eq!(colors["messageActionForeground"], "#224466");
    assert_eq!(colors["focus"], "#ddeeff");
    assert_eq!(colors["accent"], "#aabbff");
}

#[test]
fn theme_accent_edits_keep_quiet_surfaces_neutral() {
    let with_accent = |accent: &str| {
        import(json!({"colors": {
            "editor.background": "#222",
            "textLink.foreground": accent
        }}))
    };
    let blue = with_accent("#80eeff");
    let pink = with_accent("#ff80ee");
    for role in [
        "sidebar",
        "surface",
        "surfaceRaised",
        "surfaceOverlay",
        "input",
        "codeBackground",
        "toolbarControl",
    ] {
        let [r, g, b, _] = blue.installed_palette(ThemeMode::Dark).unwrap().roles[role];
        assert_eq!([r, g], [g, b], "{role}");
        assert_eq!(blue.file.colors[role], pink.file.colors[role], "{role}");
    }
    assert_ne!(
        blue.file.colors["messageAction"],
        pink.file.colors["messageAction"]
    );
    assert_ne!(
        blue.file.colors["sidebarRowSelected"],
        pink.file.colors["sidebarRowSelected"]
    );
}

#[test]
fn theme_guided_accent_uses_the_same_opacity_as_import() {
    use super::super::color_families::guided;
    for (accent, expected) in [("#ffffff55", "#555555"), ("#ffff0000", "#000000")] {
        let input = [
            ("canvas".into(), "#000000".into()),
            ("accent".into(), accent.into()),
        ]
        .into();
        let generated = guided(&input, ThemeMode::Dark);
        assert_eq!(
            generated["accent"], expected,
            "guided accent ignored opacity"
        );
        let theme = import(json!({"colors": {
            "editor.background": "#000",
            "textLink.foreground": accent
        }}));
        assert_eq!(generated, theme.file.colors);
    }
}

#[test]
fn theme_decoration_colors_do_not_override_actions_or_labels() {
    let plain = import(json!({"colors": {"editor.background": "#16171a"}}));
    let decorated = import(json!({"colors": {
        "editor.background": "#16171a",
        "badge.background": "#ff0000",
        "activityBarBadge.background": "#00ff00",
        "progressBar.background": "#0000ff",
        "disabledForeground": "#fff"
    }}));
    assert_eq!(plain.file.colors, decorated.file.colors);
    let button = |hover: &str| {
        import(json!({"colors":{
            "editor.background": "#16171a",
            "button.background": "#fff",
            "button.foreground": "#000",
            "button.hoverBackground": hover,
            "scrollbarSlider.hoverBackground": "#70bcff"
        }}))
    };
    let theme = button("#aaeeff");
    assert_eq!(theme.file.colors["terminalScrollbarHover"], "#70bcff");
    assert_eq!(theme.file.colors["messageActionHover"], "#aaeeff");
    assert_ne!(button("#000").file.colors["messageActionHover"], "#000000");
}
