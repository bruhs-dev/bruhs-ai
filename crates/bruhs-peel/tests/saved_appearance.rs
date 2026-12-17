use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
use peel::{App, Rgb};

#[test]
fn desktop_snapshot_uses_the_saved_light_family_at_first_render() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let source = root.path().join("workspace.json");
    std::fs::write(
        &source,
        r#"{"threads":[{"id":"one","title":"Preview","project_name":"","messages":[]}],"appearance":{"scheme":"light","light_theme":"ocean","dark_theme":"ember"}}"#,
    )
    .unwrap();
    let window = bruhs_peel::open_snapshot(&source).unwrap();
    let theme = window.theme().unwrap();
    assert!(!theme.dark, "saved light appearance opened in dark mode");
    let expected = ThemeFamily::Ocean.palette(ThemeMode::Light);
    assert_eq!(theme.window, Rgb::from_hex(expected.surface[0]));
    assert_eq!(theme.body.foreground, Some(Rgb::from_hex(expected.text[1])));
}
