use super::color::{over, parse, Rgb};
use super::*;
use serde_json::json;
use std::collections::BTreeMap;

fn bruhs_family_ramps_as_bruhs_ui_defines_them(mode: Mode) -> Ramps {
    match mode {
        Mode::Light => Ramps {
            surface: [0xfaf6f1, 0xfffcf9, 0xe8dfd5, 0xdbcebf, 0xc7b6a5],
            text: [0x211b16, 0x302720, 0x44382e, 0x594a3e, 0x69594b, 0x806f60],
            accent: [0x5e2606, 0x773107, 0x893904, 0xa84209, 0xb94a0e, 0x83350b],
        },
        Mode::Dark => Ramps {
            surface: [0x141210, 0x1d1916, 0x2f2922, 0x443a2c, 0x594a36],
            text: [0xf5ede7, 0xede1d8, 0xdfcfc3, 0xc3afa1, 0xab998f, 0x8b7c74],
            accent: [0xfbe1cc, 0xf7c194, 0xf29e58, 0xec7f2c, 0xdf6815, 0xbd5310],
        },
    }
}

fn rgb(literal: &str) -> Rgb {
    parse(literal).unwrap().0
}

#[test]
fn theme_roles_have_unique_kebab_ids_and_one_group_each() {
    let mut seen = std::collections::BTreeSet::new();
    for role in Role::ALL {
        let id = role.id();
        assert!(seen.insert(id), "{id} repeats");
        assert!(
            id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
            "{id}"
        );
        assert_eq!(Role::from_id(id), Some(role));
        assert_eq!(role.css_variable(), format!("--bruhs-{id}"));
        assert_eq!(
            Group::ALL
                .iter()
                .filter(|g| g.roles().any(|r| r == role))
                .count(),
            1
        );
        if let Some(design) = role.design_variable() {
            assert!(design.starts_with("--role-"), "{design}");
        }
    }
    assert_eq!(
        Role::ALL.iter().filter_map(|r| r.slot()).count(),
        5 + 6 + 6,
        "every native palette step has one role"
    );
}

#[test]
fn theme_document_round_trips_both_modes_and_metadata() {
    let mut theme = Theme::new(
        "  Harbor  ",
        BTreeMap::from([
            (
                Mode::Dark,
                Tokens::from([
                    (Role::Canvas, "#141210".into()),
                    (Role::AccentFill, "oklch(62% 0.2 280)".into()),
                    (Role::SidebarSelection, "#ff660040".into()),
                ]),
            ),
            (
                Mode::Light,
                Tokens::from([(Role::Canvas, "#faf6f1".into())]),
            ),
        ]),
    );
    theme.css = ":root { --bruhs-sidebar: #1d1916; }".into();
    theme.collection = Some(Collection {
        id: "open-vsx:studio.harbor".into(),
        label: "Harbor".into(),
    });
    theme.managed = true;
    theme.validate().unwrap();
    assert_eq!(
        (theme.name.as_str(), theme.id.as_str()),
        ("Harbor", "harbor")
    );

    let json = theme.json();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value[FORMAT_KEY], 1);
    assert_eq!(value["modes"]["dark"]["accent-fill"], "oklch(62% 0.2 280)");
    assert!(value.get("version").is_none() && value.get("colors").is_none());

    let loaded = Theme::read(&json, bruhs_family_ramps_as_bruhs_ui_defines_them).unwrap();
    assert!(!loaded.migrated);
    assert_eq!(loaded.theme, theme);
}

#[test]
fn theme_document_rejects_unknown_roles_formats_and_bad_colors() {
    let read = |value: serde_json::Value| {
        Theme::read_value(value, bruhs_family_ramps_as_bruhs_ui_defines_them).map(|l| l.theme)
    };
    let base = json!({"bruhs-theme": 1, "name": "Sea", "modes": {"dark": {"canvas": "#000"}}});
    assert!(read(base.clone()).is_ok());
    let mut unknown = base.clone();
    unknown["modes"]["dark"]["toolbarControlHover"] = json!("#111");
    assert!(read(unknown).unwrap_err().contains("toolbarControlHover"));
    let mut future = base.clone();
    future["bruhs-theme"] = json!(2);
    assert!(read(future).is_err());
    let mut invalid = base.clone();
    invalid["modes"]["dark"]["text"] = json!("not a color");
    assert!(read(invalid).unwrap_err().contains("text"));
    let mut reserved = base;
    reserved["name"] = json!("Grove");
    assert!(read(reserved).is_err());
    assert!(read(json!({"name": "Sea"})).is_err());
}

#[test]
fn theme_document_keeps_the_earlier_formats_name_css_collection_and_id_rules() {
    let read = |value: serde_json::Value| {
        Theme::read_value(value, bruhs_family_ramps_as_bruhs_ui_defines_them).map(|l| l.theme)
    };
    let with = |key: &str, value: serde_json::Value| {
        let mut theme =
            json!({"bruhs-theme": 1, "name": "Sea", "modes": {"dark": {"canvas": "#000"}}});
        theme[key] = value;
        read(theme)
    };
    assert!(with("name", json!("n".repeat(document::MAX_NAME))).is_ok());
    assert!(with("name", json!("n".repeat(document::MAX_NAME + 1))).is_err());
    assert!(with("id", json!("i".repeat(document::MAX_NAME))).is_ok());
    assert!(with("id", json!("i".repeat(document::MAX_NAME + 1))).is_err());
    assert!(with("css", json!("a".repeat(document::MAX_CSS))).is_ok());
    assert!(with("css", json!("a".repeat(document::MAX_CSS + 1))).is_err());
    let open_vsx = format!("open-vsx:{}", "p".repeat(119));
    assert!(with("collection", json!({"id": open_vsx, "label": "Pack"})).is_ok());
    assert!(with(
        "collection",
        json!({"id": format!("{open_vsx}p"), "label": "Pack"})
    )
    .is_err());
    assert!(with("collection", json!({"id": "-pack", "label": "Pack"})).is_err());
    for id in [
        "bruhs", "grove", "ocean", "ember", "iris", "system", "light", "dark",
    ] {
        assert!(reserved(id), "{id}");
        assert!(with("id", json!(id)).is_err(), "{id}");
    }
    assert_eq!(identifier("  Harbor Night! "), "harbor-night");
    assert_eq!(identifier("夜"), "theme-70lml7");
    assert_eq!(identifier("Ночь"), "theme-1pgokcp");
}

#[test]
fn theme_legacy_file_migrates_to_current_roles() {
    let earlier = json!({
        "version": 1, "id": "", "name": "Handmade", "appearance": "dark",
        "colors": {
            "canvas": "#101820", "chrome": "#202830", "border": "#304050",
            "surfaceOverlay": "#405060", "text": "#eeeeee", "focus": "#33ccff",
            "accent": "#ff660080", "textMuted": "#99aabb", "mutedForeground": "#8899aa",
            "sidebar": "#141c24", "input": "#ffffff10", "messageSurface": "#1c2630",
            "terminalSelection": "#ffffff30", "searchMatchBackground": "#ff0",
            "toolbar": "#000"
        },
        "variants": {"light": {"canvas": "#f8f4ee"}},
        "css": ":root { --background: #f4f2ee; }",
        "collection": {"id": "studio", "label": "Studio"},
        "managed": true
    });
    let loaded = Theme::read_value(earlier, bruhs_family_ramps_as_bruhs_ui_defines_them).unwrap();
    assert!(loaded.migrated);
    let theme = loaded.theme;
    assert_eq!(theme.id, "handmade");
    assert_eq!(theme.css, ":root { --background: #f4f2ee; }");
    assert_eq!(theme.collection.as_ref().unwrap().label, "Studio");
    assert!(theme.managed);
    let dark = &theme.modes[&Mode::Dark];
    let expect = [
        (Role::Canvas, "#101820"),
        (Role::Surface, "#141c24"),
        (Role::SurfaceRaised, "#304050"),
        (Role::SurfaceStrong, "#304050"),
        (Role::SurfaceFloating, "#405060"),
        (Role::Text, "#eeeeee"),
        (Role::TextBody, "#eeeeee"),
        (Role::TextSecondary, "#99aabb"),
        (Role::TextTertiary, "#99aabb"),
        (Role::Accent, "#33ccff"),
        (Role::AccentFill, "#ff660080"),
        (Role::AccentFillActive, "#ff660080"),
        (Role::Sidebar, "#141c24"),
        (Role::Field, "#ffffff10"),
        (Role::ChatBubble, "#1c2630"),
        (Role::TerminalSelection, "#ffffff30"),
    ];
    for (role, value) in expect {
        assert_eq!(dark.get(&role).map(String::as_str), Some(value), "{role:?}");
    }
    assert!(!dark.contains_key(&Role::SurfaceCard));
    assert!(!dark.contains_key(&Role::Ring));
    assert_eq!(
        theme.modes[&Mode::Light],
        Tokens::from([(Role::Canvas, "#f8f4ee".into())])
    );
    let again = Theme::read(&theme.json(), bruhs_family_ramps_as_bruhs_ui_defines_them).unwrap();
    assert!(!again.migrated, "written back, it is the current format");
    assert_eq!(again.theme, theme);
}

#[test]
fn theme_legacy_contrast_fallbacks_become_plain_colors() {
    let colors = BTreeMap::from([
        ("canvas".to_owned(), "#101820".to_owned()),
        ("text".to_owned(), "#eeeeee".to_owned()),
        ("secondary".to_owned(), "#333333".to_owned()),
        ("secondaryForeground".to_owned(), "#101820".to_owned()),
        ("accentSurface".to_owned(), "#550000".to_owned()),
        ("accentSurfaceForeground".to_owned(), "#ffcc00".to_owned()),
    ]);
    let tokens = legacy::migrate_colors(
        &colors,
        &bruhs_family_ramps_as_bruhs_ui_defines_them(Mode::Dark),
    )
    .unwrap();
    assert_eq!(
        tokens[&Role::TextBody],
        "#eeeeee",
        "unreadable on the canvas while a surface was set: the primary text"
    );
    assert_eq!(
        tokens[&Role::AccentSoftText],
        "#ffcc00",
        "readable already: kept"
    );
    assert!(legacy::migrate_colors(
        &BTreeMap::from([("sparkle".to_owned(), "#fff".to_owned())]),
        &bruhs_family_ramps_as_bruhs_ui_defines_them(Mode::Dark)
    )
    .unwrap_err()
    .contains("sparkle"));
    let only_unpainted = legacy::migrate_colors(
        &BTreeMap::from([("toolbar".into(), "#000".into())]),
        &bruhs_family_ramps_as_bruhs_ui_defines_them(Mode::Dark),
    )
    .unwrap();
    assert_eq!(
        only_unpainted,
        Tokens::from([(Role::Canvas, "#141210".into())])
    );
}

#[test]
fn theme_legacy_css_aliases_read_and_set_current_roles() {
    let aliases = legacy::css_aliases();
    let find = |variable: &str| {
        aliases
            .iter()
            .find(|a| a.variable == variable)
            .unwrap_or_else(|| panic!("{variable}"))
    };
    assert_eq!(
        find("--app-theme-text-muted").reads,
        Some(Role::TextSecondary)
    );
    assert!(find("--app-theme-text-muted").internal);
    assert_eq!(find("--background").sets, vec![(Role::Canvas, 0)]);
    assert!(!find("--background").internal);
    assert_eq!(
        find("--sidebar").sets,
        vec![(Role::Surface, 0), (Role::Sidebar, 0)]
    );
    assert_eq!(find("--app-theme-accent").reads, Some(Role::AccentFill));
    assert_eq!(find("--primary").reads, Some(Role::AccentFill));
    assert_eq!(
        find("--app-theme-terminal-selection-background").reads,
        Some(Role::TerminalSelection)
    );
    assert_eq!(find("--search-match-background").reads, None);
    assert_eq!(
        find("--foreground").points_to.as_deref(),
        Some("--app-theme-text"),
        "a short name points at the app's own earlier property"
    );
    assert_eq!(
        find("--app-theme-text").points_to.as_deref(),
        Some("--bruhs-text"),
        "the app's own earlier property points at the current role"
    );
    assert_eq!(
        find("--primary").points_to.as_deref(),
        Some("--message-action")
    );
    assert_eq!(
        find("--search-match-background").points_to.as_deref(),
        Some("--app-theme-search-match-background")
    );
    assert_eq!(find("--app-theme-search-match-background").points_to, None);
    for alias in &aliases {
        assert!(
            !alias.variable.starts_with(CSS_PREFIX),
            "{}",
            alias.variable
        );
    }
}

#[test]
fn theme_design_roles_mode_feeds_the_steps_the_design_system_leaves_out() {
    let feeds = legacy::design_feeds();
    let find = |variable: &str| {
        &feeds
            .iter()
            .find(|(v, _)| *v == variable)
            .unwrap_or_else(|| panic!("{variable}"))
            .1
    };
    assert_eq!(find("--role-canvas"), &vec![(Role::Canvas, 0)]);
    assert_eq!(
        find("--role-text"),
        &vec![(Role::Text, 0), (Role::TextBody, 1), (Role::TextSoft, 1)]
    );
    assert!(find("--role-text-secondary").contains(&(Role::TextFaint, 1)));
    assert!(find("--role-accent-fill").contains(&(Role::AccentFill, 0)));
    assert!(find("--role-accent-fill").contains(&(Role::Accent, 1)));
    for (variable, sets) in &feeds {
        let own = Role::ALL
            .into_iter()
            .find(|r| r.design_variable() == Some(variable))
            .unwrap_or_else(|| panic!("{variable}"));
        assert!(
            sets.contains(&(own, 0)),
            "{variable} sets its own role first"
        );
    }
}

#[test]
fn theme_resolve_paints_each_step_over_the_canvas() {
    let reference = bruhs_family_ramps_as_bruhs_ui_defines_them(Mode::Dark);
    let roles = parse_tokens(&Tokens::from([
        (Role::Canvas, "#000000".into()),
        (Role::Surface, "#ffffff80".into()),
        (Role::TextSecondary, "#123456".into()),
        (Role::AccentFill, "#ff0000".into()),
    ]));
    let ramps = resolve(&roles, &reference);
    assert_eq!(ramps.surface[0], 0);
    assert_eq!(ramps.surface[1], 0x808080);
    assert_eq!(ramps.surface[2], reference.surface[2]);
    assert_eq!(ramps.text[3], 0x123456);
    assert_eq!(ramps.text[0], reference.text[0]);
    assert_eq!(ramps.accent[4], 0xff0000);
}

#[test]
fn theme_derivation_fills_every_role_and_keeps_floors() {
    for mode in Mode::ALL {
        let reference = bruhs_family_ramps_as_bruhs_ui_defines_them(mode);
        for canvas in ["#0b1d2a", "#fdfbf8", "#777777", "#2a0f12"] {
            let given = Tokens::from([
                (Role::Canvas, canvas.to_owned()),
                (Role::AccentFill, "#3aa675".to_owned()),
            ]);
            let tokens = derive(mode, &given, &reference);
            assert_eq!(tokens.len(), Role::ALL.len(), "{mode:?} {canvas}");
            assert_eq!(tokens[&Role::Canvas], canvas);
            assert_eq!(tokens[&Role::AccentFill], "#3aa675");
            let c = rgb(canvas);
            for role in Role::ALL.into_iter().filter(|r| r.is_text()) {
                let under = match role {
                    Role::SidebarLabel => over(c, &tokens[&Role::Sidebar]).unwrap(),
                    Role::FieldPlaceholder => over(c, &tokens[&Role::Field]).unwrap(),
                    Role::CodeText => over(c, &tokens[&Role::Code]).unwrap(),
                    Role::TerminalText => over(c, &tokens[&Role::Terminal]).unwrap(),
                    Role::AccentSoftText => continue,
                    _ => c,
                };
                let ink = over(under, &tokens[&role]).unwrap();
                assert!(
                    ink.contrast(under) >= 4.5,
                    "{mode:?} {canvas} {role:?} {:.2}",
                    ink.contrast(under)
                );
            }
            for role in [Role::Accent, Role::TextFaint] {
                assert!(rgb(&tokens[&role]).contrast(c) >= 3., "{role:?}");
            }
            assert_eq!(tokens[&Role::Ring], tokens[&Role::Text]);
            assert_eq!(tokens[&Role::Sidebar], tokens[&Role::Surface]);
            assert_eq!(tokens[&Role::ChatBubble], tokens[&Role::SurfaceCard]);
        }
    }
}

#[test]
fn theme_derivation_from_the_bruhs_canvas_repeats_its_tone_steps() {
    for mode in Mode::ALL {
        let reference = bruhs_family_ramps_as_bruhs_ui_defines_them(mode);
        let canvas = Rgb::hex(reference.surface[0]);
        let tokens = derive(
            mode,
            &Tokens::from([(Role::Canvas, canvas.css())]),
            &reference,
        );
        let surfaces = [
            Role::Surface,
            Role::SurfaceCard,
            Role::SurfaceRaised,
            Role::SurfaceStrong,
        ];
        for (i, role) in surfaces.into_iter().enumerate() {
            let want = Rgb::hex(reference.surface[i + 1]).contrast(canvas);
            let got = rgb(&tokens[&role]).contrast(canvas);
            assert!(
                (want - got).abs() < 0.05,
                "{mode:?} {role:?} {want:.3} {got:.3}"
            );
        }
        let inks = [
            Role::Text,
            Role::TextBody,
            Role::TextSoft,
            Role::TextSecondary,
            Role::TextTertiary,
        ];
        for (i, role) in inks.into_iter().enumerate() {
            let want = Rgb::hex(reference.text[i]).contrast(canvas);
            let got = rgb(&tokens[&role]).contrast(canvas);
            assert!(
                (want - got).abs() < 0.1,
                "{mode:?} {role:?} {want:.3} {got:.3}"
            );
        }
        let selection = parse(&tokens[&Role::SidebarSelection]).unwrap();
        assert_eq!(selection.0, Rgb::hex(reference.accent[4]));
        let expected = if mode == Mode::Dark { 61. } else { 46. };
        assert!((selection.1 * 255. - expected).abs() < 0.5);
    }
}

#[test]
fn theme_vscode_import_covers_each_documented_pairing() {
    let canvas = "#202020";
    for pairing in vscode::PAIRINGS {
        assert!(!pairing.reason.is_empty());
        for key in pairing.keys {
            let source = json!({"type": "dark", "colors": {
                vscode::CANVAS_KEY: canvas, *key: "#3c6e9f"
            }});
            let theme =
                vscode::convert(&source, bruhs_family_ramps_as_bruhs_ui_defines_them).unwrap();
            let tokens = &theme.modes[&Mode::Dark];
            let floor = if pairing.role.is_text() {
                4.5
            } else if matches!(
                pairing.role,
                Role::Accent
                    | Role::TextFaint
                    | Role::TerminalCursor
                    | Role::TerminalScrollbar
                    | Role::TerminalScrollbarHover
            ) {
                3.
            } else {
                1.
            };
            let under = match pairing.over {
                Role::Canvas => rgb(canvas),
                parent => over(rgb(canvas), &tokens[&parent]).unwrap(),
            };
            let expected = rgb("#3c6e9f").contrasting(under, floor);
            assert_eq!(
                tokens[&pairing.role],
                expected.css(),
                "{key} → {:?}",
                pairing.role
            );
        }
    }
    let mut roles: Vec<_> = vscode::PAIRINGS.iter().map(|p| p.role).collect();
    roles.sort();
    roles.dedup();
    assert_eq!(
        roles.len(),
        vscode::PAIRINGS.len(),
        "every role a pairing names is a distinct pairing"
    );
}

#[test]
fn theme_vscode_import_paints_transparency_on_its_surface_and_needs_a_canvas() {
    let source = json!({"name": "signal-study", "colors": {
        "editor.background": "#000",
        "sideBar.background": "#fff5",
        "list.activeSelectionBackground": "#f009",
        "terminal.background": "#036",
        "terminal.selectionBackground": "#ffffff55",
        "textCodeBlock.background": "#123456ff"
    }});
    let theme = vscode::convert(&source, bruhs_family_ramps_as_bruhs_ui_defines_them).unwrap();
    assert_eq!(theme.name, "Signal Study");
    let tokens = &theme.modes[&Mode::Dark];
    assert_eq!(tokens[&Role::Sidebar], "#555555");
    assert_eq!(tokens[&Role::SidebarSelection], "#bb2222");
    assert_eq!(tokens[&Role::Terminal], "#003366");
    assert_eq!(tokens[&Role::TerminalSelection], "#557799");
    assert_eq!(tokens[&Role::Code], "#123456");
    assert_eq!(tokens.len(), Role::ALL.len());
    assert!(vscode::convert(
        &json!({"colors": {"foreground": "#fff"}}),
        bruhs_family_ramps_as_bruhs_ui_defines_them
    )
    .is_err());
    let light = vscode::convert(
        &json!({"type": "hc-light", "colors": {"editor.background": "#000"}}),
        bruhs_family_ramps_as_bruhs_ui_defines_them,
    )
    .unwrap();
    assert!(light.modes.contains_key(&Mode::Light));
    assert!(vscode::recognizes(&source));
    assert!(!vscode::recognizes(
        &json!({"bruhs-theme": 1, "colors": {"a.b": "#000"}})
    ));
    assert!(!vscode::recognizes(
        &json!({"version": 1, "colors": {"a.b": "#000"}})
    ));
}

#[test]
fn theme_vscode_import_reads_only_the_hex_colors_vscode_accepts() {
    for (value, css, alpha) in [
        ("#fa0", "#ffaa00", 255),
        ("#fa08", "#ffaa00", 136),
        ("#1e1f22", "#1e1f22", 255),
        (" #1E1F2280 ", "#1e1f22", 128),
    ] {
        let (rgb, given) = vscode::source_color(value).unwrap();
        assert_eq!(rgb.css(), css, "{value}");
        assert!((given - f64::from(alpha) / 255.).abs() < 1e-9, "{value}");
    }
    for value in [
        "fa0",
        "1e1f22",
        "#fa",
        "#1e1f2",
        "#1e1f22801",
        "#ggg",
        "red",
        "rgb(30 31 34)",
        "color(srgb 0.1 0.2 0.3)",
        "color(display-p3 1 0 0)",
    ] {
        assert_eq!(vscode::source_color(value), None, "{value}");
    }
}

#[test]
fn theme_vscode_import_names_and_ids_a_theme_for_the_picker() {
    for (raw, shown) in [
        ("one-dark-pro", "One Dark Pro"),
        ("github_dark.default", "Github Dark Default"),
        ("-tokyo--night-", "Tokyo Night"),
        ("Night Owl", "Night Owl"),
        ("dracula", "dracula"),
        ("nightOwl", "nightOwl"),
    ] {
        assert_eq!(vscode::display_name(raw), shown, "{raw}");
    }
    assert_eq!(
        vscode::display_name(&"é".repeat(document::MAX_NAME + 5)),
        "é".repeat(document::MAX_NAME)
    );
    let convert = |value| vscode::convert(&value, bruhs_family_ramps_as_bruhs_ui_defines_them);
    let mut unnamed = convert(json!({"colors": {"editor.background": "#000"}})).unwrap();
    assert_eq!(unnamed.name, vscode::UNNAMED);
    assert_eq!(unnamed.id, "vs-code-theme");
    assert!(unnamed.validate().is_ok());
    for name in [
        "Bruhs", "System", "Light", "Dark", "Grove", "Ocean", "Ember", "Iris",
    ] {
        let mut theme =
            convert(json!({"name": name, "colors": {"editor.background": "#000"}})).unwrap();
        assert_eq!(
            theme.id,
            format!("{}{}", name.to_lowercase(), vscode::RESERVED_ID_SUFFIX)
        );
        assert!(theme.validate().is_ok(), "{name}");
    }
    assert_eq!(vscode::RESERVED_ID_SUFFIX, "-vscode");
}

#[test]
fn theme_legacy_stylesheet_keeps_reading_the_earlier_values_roles_would_change() {
    let file = |css: &str| {
        json!({
            "version": 1, "name": "Kept", "appearance": "dark",
            "colors": {
                "canvas": "#101010", "sidebar": "#151515", "surface": "#202020",
                "secondary": "#303030", "mutedForeground": "#909090",
                "text": "#eeeeee", "error": "#e5484d"
            },
            "css": css
        })
    };
    let migrate = |value| legacy::migrate(value, bruhs_family_ramps_as_bruhs_ui_defines_them);
    let mut theme = migrate(file(
        "[data-slot=sidebar] { background: var(--destructive); }",
    ))
    .unwrap();
    let earlier = &theme.earlier_css_variables[&Mode::Dark];
    for (variable, value) in [
        ("--app-theme-error", "#e5484d"),
        ("--app-theme-secondary", "#303030"),
        ("--app-theme-surface", "#202020"),
        ("--app-theme-text-muted", legacy::UNDEFINED),
        ("--app-theme-muted", legacy::UNDEFINED),
    ] {
        assert_eq!(
            earlier.get(variable).map(String::as_str),
            Some(value),
            "{variable}"
        );
    }
    for read_through_its_role in [
        "--app-theme-canvas",
        "--app-theme-sidebar",
        "--app-theme-text",
        "--app-theme-muted-foreground",
    ] {
        assert!(
            !earlier.contains_key(read_through_its_role),
            "{read_through_its_role}"
        );
    }
    assert!(theme.validate().is_ok());
    let saved = serde_json::to_value(&theme).unwrap();
    assert_eq!(
        saved["earlier-css-variables"]["dark"]["--app-theme-error"],
        "#e5484d"
    );
    let read = Theme::read_value(saved, bruhs_family_ramps_as_bruhs_ui_defines_them).unwrap();
    assert!(!read.migrated);
    assert_eq!(read.theme, theme);
    assert!(migrate(file("")).unwrap().earlier_css_variables.is_empty());
    for (variable, value) in [("--bruhs-text", "#ffffff"), ("--app-theme-error", "nope")] {
        let mut bad = theme.clone();
        bad.earlier_css_variables
            .get_mut(&Mode::Dark)
            .unwrap()
            .insert(variable.into(), value.into());
        assert!(bad.validate().is_err(), "{variable}: {value}");
    }
    theme
        .earlier_css_variables
        .get_mut(&Mode::Dark)
        .unwrap()
        .clear();
    assert!(theme.validate().is_ok());
    let aliases = legacy::css_aliases();
    let keeps = |variable: &str| {
        aliases
            .iter()
            .find(|a| a.variable == variable)
            .and_then(|a| a.keeps_readable)
    };
    assert_eq!(keeps("--secondary"), Some(Role::TextBody));
    assert_eq!(keeps("--app-theme-secondary"), Some(Role::TextBody));
    assert_eq!(keeps("--code-background"), Some(Role::TextSoft));
    assert_eq!(keeps("--update-surface"), Some(Role::AccentTextStrong));
    assert_eq!(keeps("--accent"), Some(Role::AccentSoftText));
    assert_eq!(keeps("--background"), None);
}
