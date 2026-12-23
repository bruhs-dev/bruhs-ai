use super::*;

#[test]
fn stylesheet_resolves_scoped_important_colors_and_slot_variables() {
    let css = r#"
        :root { --bruhs-canvas: #000; --foreground: #abc; --mint: #135; }
        :root.dark { --bruhs-canvas: var(--mint) !important; }
        [data-slot=sidebar] { background: green; --ink: #080; color: var(--ink); }
        [data-user-message-bubble] { background-color: var(--missing,#567); }
    "#;
    for (mode, want) in [
        (ThemeMode::Dark, [17, 51, 85, 255]),
        (ThemeMode::Light, [255; 4]),
    ] {
        let mut colors = BTreeMap::from([("canvas".into(), [255; 4])]);
        apply(css, mode, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["canvas"], want);
        assert_eq!(colors["cssSidebarBackground"], [0, 128, 0, 255]);
        assert_eq!(colors["cssSidebarForeground"], [0, 136, 0, 255]);
        assert_eq!(colors["cssUserBubbleBackground"], [85, 102, 119, 255]);
    }
}

#[test]
fn stylesheet_resolves_no_urls_or_invalid_declarations() {
    let mut colors = BTreeMap::from([("canvas".into(), [20, 18, 16, 255])]);
    apply(
        r#"
        @import url("https://example.invalid/remote.css");
        :root { --bruhs-canvas: var(--cycle) !important; --cycle: var(--cycle); }
        [data-slot=sidebar] { background: #123; background: url(file:///unavailable.png); color: #noColor; }
        [data-chat-header] { background-image: url("https://example.invalid/frame"); }
        [data-user-message-bubble] { background: image-set(url("./image") 1x); }
    "#,
        ThemeMode::Dark,
        &BTreeMap::new(),
        &mut colors,
    );
    assert_eq!(colors["canvas"], [20, 18, 16, 255]);
    assert_eq!(colors["cssSidebarBackground"], [17, 34, 51, 255]);
    for absent in [
        "cssSidebarForeground",
        "cssHeaderBackground",
        "cssUserBubbleBackground",
    ] {
        assert!(!colors.contains_key(absent));
    }
    let unchanged = colors.clone();
    apply(
        &"🟩".repeat(25_001),
        ThemeMode::Dark,
        &BTreeMap::new(),
        &mut colors,
    );
    assert_eq!(colors, unchanged);
}

#[test]
fn stylesheet_bounds_repeated_variable_fallbacks() {
    let variables = (0..29)
        .map(|i| {
            (
                format!("--v{i}"),
                format!("var(--v{},var(--v{}))", i + 1, i + 2),
            )
        })
        .collect();
    let mut steps = 512;
    assert_eq!(
        resolve("var(--v0)", &variables, &mut Vec::new(), &mut steps),
        None
    );
    assert_eq!(steps, 0);
}

#[test]
fn jsonc_keeps_comment_markers_in_literals() {
    assert_eq!(
        strip_jsonc(r#"{/* metadata */"name":"//Demo,}",}"#),
        r#"{"name":"//Demo,}"}"#
    );
}
