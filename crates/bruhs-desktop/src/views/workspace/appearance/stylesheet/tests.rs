use super::{apply, BTreeMap, Role, ThemeMode};

#[test]
fn theme_role_bindings_are_scoped_to_the_requested_mode() {
    let css = r#"
            :root {
                --background: #010203;
                --role-canvas: #040506;
                --role-surface: var(--role-surface);
                --sidebar: #070809;
                --role-text: invalid;
                --foreground: #0a0b0c;
                --accent: #101112;
                --role-accent-fill: var(--missing, #131415);
                --role-Accent: red;
                --ring: #161718;
            }
            :root.dark { --bruhs-palette: roles; }
            [data-chat-header] { color: var(--role-text-secondary, #202122); }
            [data-slot=sidebar] { --role-canvas: #232425; color: var(--role-canvas); }
        "#;
    for (mode, canvas, fill) in [
        (ThemeMode::Light, [1, 2, 3, 255], [0, 0, 0, 255]),
        (ThemeMode::Dark, [4, 5, 6, 255], [19, 20, 21, 255]),
    ] {
        let mut colors = BTreeMap::from([("accent-fill".into(), [0, 0, 0, 255])]);
        apply(css, mode, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["canvas"], canvas);
        assert_eq!(colors["accent-fill"], fill);
        assert_eq!(colors["sidebar"], [7, 8, 9, 255]);
        assert_eq!(colors["surface"], [7, 8, 9, 255]);
        assert_eq!(colors["text"], [10, 11, 12, 255]);
        assert_eq!(colors["accent-text"], [16, 17, 18, 255]);
        assert_eq!(colors["accent"], [22, 23, 24, 255]);
        assert_eq!(colors["cssHeaderForeground"], [32, 33, 34, 255]);
        assert_eq!(colors["cssSidebarForeground"], [35, 36, 37, 255]);
    }
}

#[test]
fn bruhs_properties_lead_and_earlier_properties_alias_them() {
    let css = r#"
            :root {
                --bruhs-text: #111111;
                --bruhs-accent-fill: #222222 !important;
                --sidebar: #333333;
            }
            [data-slot=sidebar] { color: var(--foreground); background: var(--app-theme-accent); }
            [data-chat-header] { color: var(--bruhs-text-secondary, #444444); background: var(--bruhs-canvas); }
            [data-user-message-bubble] { color: var(--app-theme-text-muted, #555555); }
        "#;
    let mut colors = BTreeMap::from([
        ("canvas".into(), [5, 5, 5, 255]),
        ("text".into(), [0, 0, 0, 255]),
        ("accent-fill".into(), [1, 1, 1, 255]),
    ]);
    apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut colors);
    assert_eq!(
        colors["text"],
        [0, 0, 0, 255],
        "a theme's own color wins over a plain declaration of its property"
    );
    assert_eq!(colors["accent-fill"], [0x22, 0x22, 0x22, 255]);
    assert_eq!(
        colors["sidebar"],
        [0x33, 0x33, 0x33, 255],
        "an earlier short name still sets what it set"
    );
    assert_eq!(colors["surface"], [0x33, 0x33, 0x33, 255]);
    assert_eq!(
        colors["cssSidebarForeground"],
        [0, 0, 0, 255],
        "`--foreground` → `--app-theme-text` → `--bruhs-text`"
    );
    assert_eq!(colors["cssSidebarBackground"], [0x22, 0x22, 0x22, 255]);
    assert_eq!(colors["cssHeaderForeground"], [0x44, 0x44, 0x44, 255]);
    assert_eq!(colors["cssHeaderBackground"], [5, 5, 5, 255]);
    assert_eq!(
            colors["cssUserBubbleForeground"],
            [0x55, 0x55, 0x55, 255],
            "an earlier property for a color the theme leaves out is undefined, as it was, so its fallback applies"
        );
}

#[test]
fn a_theme_color_of_its_own_outranks_a_property_that_only_feeds_its_role_as_a_fallback() {
    let css = ":root { --app-theme-text: #111111 !important; }";
    let mut colors = BTreeMap::from([
        ("text".into(), [0x20, 0x20, 0x20, 255]),
        ("text-body".into(), [0x30, 0x30, 0x30, 255]),
        ("text-soft".into(), [0x40, 0x40, 0x40, 255]),
    ]);
    apply(css, ThemeMode::Light, &BTreeMap::new(), &mut colors);
    assert_eq!(colors["text"], [0x11, 0x11, 0x11, 255]);
    assert_eq!(colors["text-body"], [0x30, 0x30, 0x30, 255]);
    assert_eq!(colors["text-soft"], [0x40, 0x40, 0x40, 255]);
}

#[test]
fn a_role_the_theme_paints_like_the_property_or_leaves_out_follows_the_property() {
    let css = ":root { --app-theme-text: #111111 !important; }";
    let mut colors = BTreeMap::from([
        ("text".into(), [0x20, 0x20, 0x20, 255]),
        ("text-body".into(), [0x20, 0x20, 0x20, 255]),
    ]);
    apply(css, ThemeMode::Light, &BTreeMap::new(), &mut colors);
    assert_eq!(colors["text-body"], [0x11, 0x11, 0x11, 255]);
    assert_eq!(colors["text-soft"], [0x11, 0x11, 0x11, 255]);
}

#[test]
fn design_roles_mode_keeps_the_theme_colors_a_design_property_only_feeds_as_a_fallback() {
    let css = ":root { --bruhs-palette: roles; --role-text: #eeeeee; }";
    let mut colors = BTreeMap::from([
        ("text".into(), [0x20, 0x20, 0x20, 255]),
        ("text-body".into(), [0x30, 0x30, 0x30, 255]),
        ("text-soft".into(), [0x40, 0x40, 0x40, 255]),
    ]);
    apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut colors);
    assert_eq!(colors["text"], [0xee, 0xee, 0xee, 255]);
    assert_eq!(colors["text-body"], [0x30, 0x30, 0x30, 255]);
    assert_eq!(colors["text-soft"], [0x40, 0x40, 0x40, 255]);
}

#[test]
fn native_css_cascades_for_each_variant_and_surface() {
    let css = r#"
            @import "https://invalid.test/external.css";
            :root { --mark: #138399; --background: #121416; --app-theme-accent: red; }
            [data-user-message-bubble] {color: var(--background);}
            :root.dark { --app-theme-text: #e2e5e9 !important; }
            [data-slot="sidebar"] { --local: #334455; color: var(--local); }
            .dark [data-slot=sidebar] { background: var(--mark); }
            [data-slot=sidebar] { background: yellow; }
            :root:not(.dark) [data-slot=sidebar] { background-color: #ddccee; }
            [data-slot='sidebar-inner'] { background: var(--local); }
            [data-chat-header], [data-workspace-area=conversation] { background: var(--missing, #ffff0080); }
            [data-chat-header] { background-image: url("https://invalid.test/image.png"); }
            .unrelated [data-slot=sidebar] {background:red !important;}
        "#;
    for (mode, bg, text) in [
        (
            ThemeMode::Dark,
            [0x13, 0x83, 0x99, 255],
            [0xe2, 0xe5, 0xe9, 255],
        ),
        (ThemeMode::Light, [0xdd, 0xcc, 0xee, 255], [0, 0, 0, 255]),
    ] {
        let mut colors = BTreeMap::from([
            ("text".into(), [0, 0, 0, 255]),
            ("accent-fill".into(), [1, 2, 3, 255]),
        ]);
        apply(css, mode, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["cssSidebarBackground"], bg);
        assert_eq!(colors["text"], text);
        assert_eq!(colors["canvas"], [0x12, 0x14, 0x16, 255]);
        assert_eq!(colors["cssUserBubbleForeground"], colors["canvas"]);
        assert_eq!(colors["accent-fill"], [1, 2, 3, 255]);
        assert_eq!(colors["cssSidebarInnerBackground"], [0x33, 0x44, 0x55, 255]);
        assert_eq!(colors["cssConversationBackground"], [255, 255, 0, 128]);
        assert_eq!(colors["cssHeaderBackground"], [255, 255, 0, 128]);
    }
}

#[test]
fn earlier_css_variables_define_what_a_stylesheet_for_the_earlier_format_read() {
    let css = r#"
            :root { --app-theme-text-muted: #123456; }
            [data-slot=sidebar] { background: var(--destructive); color: var(--muted, #00ff00); }
        "#;
    let earlier = BTreeMap::from(
        [
            ("--app-theme-error", "#e5484d"),
            ("--app-theme-text-muted", "initial"),
            ("--app-theme-muted", "initial"),
        ]
        .map(|(variable, value)| (variable.to_owned(), value.to_owned())),
    );
    let theme = BTreeMap::from([
        ("canvas".to_owned(), [16, 16, 16, 255]),
        ("surface".to_owned(), [21, 21, 21, 255]),
        ("text-secondary".to_owned(), [144, 144, 144, 255]),
    ]);
    let mut colors = theme.clone();
    apply(css, ThemeMode::Dark, &earlier, &mut colors);
    assert_eq!(colors["cssSidebarBackground"], [229, 72, 77, 255]);
    assert_eq!(colors["cssSidebarForeground"], [0, 255, 0, 255]);
    assert_eq!(
        colors["text-secondary"],
        [0x12, 0x34, 0x56, 255],
        "a property the earlier file left undefined takes a plain declaration, as it did"
    );
    let mut colors = theme;
    apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut colors);
    assert_eq!(colors["text-secondary"], [144, 144, 144, 255]);
    assert!(!colors.contains_key("cssSidebarBackground"));
}

#[test]
fn a_stylesheet_that_sets_an_earlier_surface_keeps_the_ink_on_it_readable() {
    for (css, kept) in [
        (":root { --secondary: #eeeeee; }", vec![Role::TextBody]),
        (
            ":root { --accent: #e8f0fe; --app-theme-update-surface: #fff6e0; }",
            vec![Role::AccentTextStrong, Role::AccentSoftText],
        ),
        (":root { --secondary: not-a-color; }", Vec::new()),
        (":root { --background: #ffffff; }", Vec::new()),
    ] {
        let applied = apply(
            css,
            ThemeMode::Light,
            &BTreeMap::new(),
            &mut BTreeMap::new(),
        );
        let mut found = applied.inks_to_keep_readable;
        found.sort_unstable();
        let mut kept = kept;
        kept.sort_unstable();
        assert_eq!(found, kept, "{css}");
    }
}
