//! Saved themes in the earlier format render exactly as they did.
//!
//! `legacy_files.json` holds themes the earlier editor wrote: every built-in
//! family as a saved theme, three VS Code imports, a hand-written file that
//! uses most of the earlier names and one that styles the app with earlier
//! custom properties. `legacy_rendered.json` is what the earlier loader
//! produced for each, captured before the schema changed: the three ramps
//! and the colors views read directly.
use super::library::{InstalledTheme, ThemeLibrary};
use bruhs_models::theme::{Role, FORMAT_KEY};
use bruhs_ui::theme::{Palette, ThemeMode};
use serde_json::Value;

const FILES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/themes/legacy_files.json"
));
const RENDERED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/themes/legacy_rendered.json"
));

/// A ramp slot: what a view paints when the theme leaves its color unset.
#[derive(Clone, Copy)]
enum Fallback {
    Surface(usize),
    Text(usize),
    Accent(usize),
    /// A fallback that depends only on the ramps, such as the selection tint.
    Ramps,
}

/// Every color a view reads directly by name, with the earlier name, the
/// role that replaces it, and the ramp slot the view falls back to.
const PAINTED: &[(&str, Role, Fallback)] = &[
    ("canvas", Role::Canvas, Fallback::Surface(0)),
    ("messageSurface", Role::ChatBubble, Fallback::Surface(2)),
    ("sidebar", Role::Sidebar, Fallback::Surface(1)),
    (
        "sidebarMutedForeground",
        Role::SidebarLabel,
        Fallback::Text(4),
    ),
    (
        "sidebarRowSelected",
        Role::SidebarSelection,
        Fallback::Ramps,
    ),
    ("mutedForeground", Role::TextSecondary, Fallback::Text(3)),
    ("text", Role::Text, Fallback::Text(0)),
    ("input", Role::Field, Fallback::Ramps),
    ("placeholder", Role::FieldPlaceholder, Fallback::Ramps),
    (
        "surfaceOverlay",
        Role::SurfaceFloating,
        Fallback::Surface(1),
    ),
    ("codeBackground", Role::Code, Fallback::Surface(0)),
    ("codeForeground", Role::CodeText, Fallback::Ramps),
    ("terminalBackground", Role::Terminal, Fallback::Surface(0)),
    ("terminalForeground", Role::TerminalText, Fallback::Ramps),
    ("terminalCursor", Role::TerminalCursor, Fallback::Accent(3)),
    (
        "terminalSelection",
        Role::TerminalSelection,
        Fallback::Surface(3),
    ),
    (
        "terminalScrollbar",
        Role::TerminalScrollbar,
        Fallback::Text(4),
    ),
    (
        "terminalScrollbarHover",
        Role::TerminalScrollbarHover,
        Fallback::Text(3),
    ),
];

/// The one rendered difference, kept on purpose. The earlier settings page
/// read `mutedForeground` for descriptions while the ramps read `textMuted`;
/// Bruhs has one secondary text role, so a file that gave the two different
/// values now shows the ramp's value in descriptions too. Imported themes
/// always gave both the same value; only the hand-written fixture differs.
const ACCEPTED: &[(&str, &str)] = &[("handmade", "mutedForeground")];

fn cases() -> Vec<(String, Value, Value)> {
    let files: Vec<Value> = serde_json::from_str(FILES).expect("fixture files");
    let rendered: Vec<Value> = serde_json::from_str(RENDERED).expect("fixture rendering");
    assert_eq!(files.len(), rendered.len());
    assert_eq!(files.len(), 11, "every fixture is checked");
    files
        .into_iter()
        .zip(rendered)
        .map(|(file, rendered)| {
            let label = file["label"].as_str().expect("label").to_owned();
            assert_eq!(rendered["label"], file["label"]);
            (label, file["file"].clone(), rendered["rendered"].clone())
        })
        .collect()
}

fn ramp(value: &Value) -> Vec<u32> {
    serde_json::from_value(value.clone()).expect("ramp")
}

fn rgba(value: &Value) -> Option<[u8; 4]> {
    (!value.is_null()).then(|| serde_json::from_value(value.clone()).expect("color"))
}

fn slot(palette: &Palette, fallback: Fallback) -> Option<[u8; 4]> {
    let hex = match fallback {
        Fallback::Surface(i) => palette.surface[i],
        Fallback::Text(i) => palette.text[i],
        Fallback::Accent(i) => palette.accent[i],
        Fallback::Ramps => return None,
    };
    let [_, r, g, b] = hex.to_be_bytes();
    Some([r, g, b, 255])
}

fn mode_key(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
    }
}

#[test]
fn earlier_saved_themes_render_the_same_colors() {
    for (label, file, before) in cases() {
        let (theme, migrated) = InstalledTheme::load(file).expect(&label);
        assert!(migrated, "{label}: read as the earlier format");
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let old = &before[mode_key(mode)];
            let Some(now) = theme.installed_palette(mode) else {
                assert!(old.is_null(), "{label} {mode:?}: mode kept");
                continue;
            };
            assert!(!old.is_null(), "{label} {mode:?}: no mode added");
            let palette = now.palette;
            assert_eq!(
                palette.surface.to_vec(),
                ramp(&old["surface"]),
                "{label} {mode:?} surface"
            );
            assert_eq!(
                palette.text.to_vec(),
                ramp(&old["text"]),
                "{label} {mode:?} text"
            );
            assert_eq!(
                palette.accent.to_vec(),
                ramp(&old["accent"]),
                "{label} {mode:?} accent"
            );
            for &(name, role, fallback) in PAINTED {
                let earlier = rgba(&old["roles"][name]);
                let current = now.roles.get(role.id()).copied();
                if earlier == current {
                    continue;
                }
                // A view paints the ramp slot when the color is unset, so an
                // unset color and that slot's color render the same.
                let earlier = earlier.or_else(|| slot(&palette, fallback));
                let current = current.or_else(|| slot(&palette, fallback));
                if earlier != current && ACCEPTED.contains(&(label.as_str(), name)) {
                    continue;
                }
                assert_eq!(
                    current,
                    earlier,
                    "{label} {mode:?}: {name} as {}",
                    role.id()
                );
            }
            // Colors the stylesheet gives the app's regions keep their keys.
            let earlier: Vec<(String, [u8; 4])> = old["roles"]
                .as_object()
                .expect("roles")
                .iter()
                .filter(|(key, _)| key.starts_with("css"))
                .map(|(key, value)| (key.clone(), rgba(value).expect("css color")))
                .collect();
            let current: Vec<(String, [u8; 4])> = now
                .roles
                .iter()
                .filter(|(key, _)| key.starts_with("css"))
                .map(|(key, value)| (key.clone(), *value))
                .collect();
            assert_eq!(current, earlier, "{label} {mode:?}: stylesheet regions");
            // The ring was never themeable: it stays the design system's.
            assert!(!now.roles.contains_key(Role::Ring.id()), "{label}: ring");
        }
    }
}

#[test]
fn migrated_themes_save_only_the_current_format_and_load_unchanged() {
    for (label, file, _) in cases() {
        let (theme, _) = InstalledTheme::load(file).expect(&label);
        let saved: Value = serde_json::from_str(&theme.json()).expect("saved JSON");
        assert_eq!(saved[FORMAT_KEY], 1, "{label}");
        for earlier in ["version", "appearance", "colors", "variants"] {
            assert!(saved.get(earlier).is_none(), "{label}: no {earlier}");
        }
        let (again, migrated) = InstalledTheme::load(saved).expect(&label);
        assert!(!migrated, "{label}: already current");
        assert_eq!(again, theme, "{label}: the saved file loads the same theme");
    }
}

#[test]
fn a_saved_library_with_earlier_themes_asks_to_be_saved_once() {
    let themes: Vec<Value> = cases().into_iter().map(|(_, file, _)| file).collect();
    let library: ThemeLibrary = serde_json::from_value(serde_json::json!({
        "themes": themes,
        "light": "styled",
        "dark": "handmade",
    }))
    .expect("library");
    assert!(library.migrated());
    assert_eq!(library.themes.len(), 11);
    assert_eq!(library.selection(ThemeMode::Light), Some("styled"));
    assert_eq!(library.selection(ThemeMode::Dark), Some("handmade"));
    let saved = serde_json::to_value(&library).expect("save");
    for theme in saved["themes"].as_array().expect("themes") {
        assert_eq!(theme[FORMAT_KEY], 1);
        assert!(theme.get("colors").is_none());
    }
    // The family choices Peel reads keep their keys.
    assert_eq!(saved["light"], "styled");
    assert_eq!(saved["dark"], "handmade");
    let again: ThemeLibrary = serde_json::from_value(saved).expect("reload");
    assert!(!again.migrated(), "a current library is not saved again");
    assert_eq!(again.themes, library.themes);
}

/// A state file with earlier themes asks for one save at launch. The save
/// leaves only the current format in the file and the file as it was in the
/// backup, and a launch from the rewritten file asks for nothing more.
#[gpui::test]
async fn launch_rewrites_earlier_saved_themes_once_with_a_backup(cx: &mut gpui::TestAppContext) {
    use crate::views::workspace::persistence::desktop_state_backup_path;
    use crate::views::workspace::tests::launch::{init, launch, quit, saved};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let themes: Vec<Value> = cases().into_iter().map(|(_, file, _)| file).collect();
    let earlier = serde_json::json!({
        "custom_themes": {"themes": themes, "light": "styled", "dark": "handmade"}
    })
    .to_string();
    std::fs::write(&path, &earlier).unwrap();
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &path);
    let first = workspace.read_with(cx, |ws, _| {
        assert!(ws.custom_themes.migrated());
        ws.persist_requests
    });
    // Test workspaces get their state path after launch, so the launch's own
    // request did not reach the disk: save as it would have.
    workspace.update(cx, |ws, cx| ws.persist_view(cx));
    saved(&workspace, cx).await;
    let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let library = &written["custom_themes"];
    assert_eq!(library["themes"].as_array().map(Vec::len), Some(11));
    for theme in library["themes"].as_array().unwrap() {
        assert_eq!(theme[FORMAT_KEY], 1, "{theme}");
        assert!(theme.get("colors").is_none() && theme.get("variants").is_none());
    }
    assert_eq!(library["light"], "styled");
    assert_eq!(library["dark"], "handmade");
    assert_eq!(
        std::fs::read_to_string(desktop_state_backup_path(&path)).unwrap(),
        earlier,
        "the backup holds the file as it was"
    );
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &path);
    workspace.read_with(cx, |ws, _| {
        assert!(!ws.custom_themes.migrated());
        assert_eq!(ws.custom_themes.themes.len(), 11);
        assert_eq!(
            ws.persist_requests + 1,
            first,
            "only the earlier format asks for a save at launch"
        );
    });
}
