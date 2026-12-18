use super::super::library::{FileExt as _, InstalledTheme};
use super::super::roles;
use bruhs_models::theme::{vscode::PAIRINGS, Role};
use bruhs_ui::theme::ThemeMode;
use serde_json::{json, Value};

fn import(source: Value) -> InstalledTheme {
    let theme = InstalledTheme::parse(&source.to_string()).unwrap();
    let recovered = InstalledTheme::parse(&theme.json()).unwrap();
    assert_eq!(recovered, theme, "an imported theme survives export");
    theme
}

fn mode(theme: &InstalledTheme) -> ThemeMode {
    theme.file.modes_present()[0]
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

fn contrast(a: [u8; 4], b: [u8; 4]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn vscode_theme_resolves_transparency_on_the_owning_surface() {
    let theme = import(json!({
        "name": "Signal Study",
        "colors": {
            "editor.background": "#000",
            "sideBar.background": "#fff5",
            "list.activeSelectionBackground": "#f009",
            "terminal.background": "#036",
            "terminal.selectionBackground": "#ffffff55",
            "textCodeBlock.background": "#123456ff"
        }
    }));
    let colors = theme.file.colors_for(ThemeMode::Dark).unwrap();
    assert_eq!(colors[&Role::Sidebar], "#555555");
    assert_eq!(
        colors[&Role::SidebarSelection],
        "#bb2222",
        "a selected row is drawn on the sidebar, not on the canvas"
    );
    assert_eq!(colors[&Role::Terminal], "#003366");
    assert_eq!(colors[&Role::Code], "#123456");
    let palette = theme.palette(ThemeMode::Dark).unwrap();
    assert_eq!(palette.surface[0], 0);
}

#[test]
fn vscode_theme_reads_workbench_colors_and_ignores_syntax() {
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
    assert_eq!(mode(&theme), ThemeMode::Light);
    let palette = theme.palette(ThemeMode::Light).unwrap();
    assert_eq!(palette.surface[0], 0xf2f4eb);
    assert_eq!(palette.text[0], 0x173401);
    let colors = theme.file.colors_for(ThemeMode::Light).unwrap();
    assert_eq!(colors[&Role::Accent], "#501070");
    assert_eq!(colors[&Role::AccentFill], "#105070");
    assert_eq!(colors[&Role::TerminalText], "#301040");

    let mut syntax = source;
    syntax["tokenColors"] = json!([{"scope": "keyword", "settings": {"foreground":"#ff0000"}}]);
    syntax["colors"]["exampleExtension.badge"] = json!("#ff0000");
    assert_eq!(import(syntax), theme);
}

#[test]
fn vscode_theme_supplies_readable_ink_even_for_invisible_source_ink() {
    for background in ["#080510", "#fff", "#767676", "#757575", "#cde", "#173901"] {
        let theme = import(json!({"colors": {
            "editor.background": background,
            "editor.foreground": background,
            "descriptionForeground": background,
            "sideBar.background": "#fee",
            "sideBarSectionHeader.foreground": "#fff",
            "input.background": "#204",
            "input.placeholderForeground": "#204",
            "terminal.background": "#030",
            "terminal.foreground": "#fff0",
            "textCodeBlock.background": "#ccc",
            "scrollbarSlider.background": "#030"
        }}));
        let roles = &theme.installed_palette(mode(&theme)).unwrap().roles;
        let pairs = [
            (Role::Text, Role::Canvas, 4.5),
            (Role::TextSecondary, Role::Canvas, 4.5),
            (Role::SidebarLabel, Role::Sidebar, 4.5),
            (Role::FieldPlaceholder, Role::Field, 4.5),
            (Role::TerminalText, Role::Terminal, 4.5),
            (Role::CodeText, Role::Code, 4.5),
            (Role::TerminalScrollbar, Role::Terminal, 3.0),
        ];
        for (ink, surface, floor) in pairs {
            let ratio = contrast(roles[ink.id()], roles[surface.id()]);
            assert!(
                ratio >= floor,
                "{background}: {} on {} has contrast {ratio}",
                ink.id(),
                surface.id()
            );
        }
    }
}

#[test]
fn vscode_theme_keeps_a_legible_gray_and_replaces_the_next_lighter_step() {
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const GRAY_118: [u8; 4] = [118, 118, 118, 255];
    const GRAY_119: [u8; 4] = [119, 119, 119, 255];
    let text_on_white = |gray: &str| {
        let theme = import(json!({
            "colors": {"editor.background": "#fff", "editor.foreground": gray}
        }));
        theme.installed_palette(ThemeMode::Light).unwrap().roles[Role::Text.id()]
    };
    let legible = contrast(GRAY_118, WHITE);
    let illegible = contrast(GRAY_119, WHITE);
    assert!(
        (legible - 4.542).abs() < 0.001,
        "#767676 on white: {legible}"
    );
    assert!(
        (illegible - 4.478).abs() < 0.001,
        "#777777 on white: {illegible}"
    );
    assert_eq!(text_on_white("#767676"), GRAY_118);
    let replaced = text_on_white("#777777");
    assert_ne!(replaced, GRAY_119);
    assert!(
        contrast(replaced, WHITE) >= 4.5,
        "{replaced:?} on white: {}",
        contrast(replaced, WHITE)
    );
}

#[test]
fn vscode_theme_fills_every_role_without_taking_a_builtin_name() {
    let theme = import(
        json!({"name": "Bruhs", "type": "dark", "colors": {"editor.background": "#101820"}}),
    );
    assert_eq!(theme.file.id, "bruhs-vscode");
    let colors = theme.file.colors_for(ThemeMode::Dark).unwrap();
    for role in Role::ALL {
        assert!(colors.contains_key(&role), "{} derived", role.id());
    }
}

#[test]
fn vscode_theme_requires_a_canvas_and_skips_invalid_optional_colors() {
    let error =
        InstalledTheme::parse(&json!({"colors": {"editor.foreground": "#fff"}}).to_string())
            .unwrap_err();
    assert!(error.contains("editor.background"), "{error}");
    let theme = import(json!({"colors": {
        "editor.background": "#202020",
        "button.background": "not a color",
        "focusBorder": 7
    }}));
    let colors = theme.file.colors_for(ThemeMode::Dark).unwrap();
    assert_eq!(colors[&Role::Canvas], "#202020");
    assert_ne!(colors[&Role::AccentFill], "not a color");
}

#[test]
fn vscode_accepts_comments_and_trailing_commas() {
    let theme = InstalledTheme::parse(
        "{\n  // A VS Code theme\n  \"type\": \"light\",\n  \"colors\": {\n    \"editor.background\": \"#fafafa\", /* paper */\n  },\n}",
    )
    .unwrap();
    assert_eq!(mode(&theme), ThemeMode::Light);
    assert_eq!(
        theme.file.colors_for(ThemeMode::Light).unwrap()[&Role::Canvas],
        "#fafafa"
    );
}

#[test]
fn vscode_field_fill_is_independent_of_buttons() {
    let field = |button: &str| {
        let theme = import(json!({"type": "dark", "colors": {
            "editor.background": "#1b1f27",
            "input.background": "#0d1117",
            "button.background": button
        }}));
        theme.file.colors_for(ThemeMode::Dark).unwrap()[&Role::Field].clone()
    };
    assert_eq!(field("#2f6feb"), field("#eb2f6f"));
    assert_eq!(field("#2f6feb"), "#0d1117");
}

#[test]
fn a_vscode_theme_naming_only_background_and_button_derives_like_a_guided_theme_of_those_colors() {
    let theme = import(json!({"type": "dark", "colors": {
        "editor.background": "#14181c",
        "button.background": "#c04a1a"
    }}));
    let imported = theme.file.colors_for(ThemeMode::Dark).unwrap();
    let guided = roles::guided(
        &[
            (Role::Canvas, "#14181c".to_owned()),
            (Role::AccentFill, "#c04a1a".to_owned()),
        ]
        .into(),
        ThemeMode::Dark,
    );
    for role in Role::ALL {
        let named = PAIRINGS.iter().filter(|p| p.role == role).any(|p| {
            p.keys
                .iter()
                .any(|k| ["editor.background", "button.background"].contains(k))
        });
        if !named {
            assert_eq!(imported.get(&role), guided.get(&role), "{}", role.id());
        }
    }
}
