use super::library::{InstalledTheme, ThemeLibrary};
use bruhs_models::theme::{Role, FORMAT_KEY};
use bruhs_ui::theme::{Palette, ThemeMode};
use serde_json::Value;

const FILES_THE_EARLIER_EDITOR_WROTE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/themes/legacy_files.json"
));
const WHAT_THE_EARLIER_LOADER_RENDERED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/themes/legacy_rendered.json"
));

#[derive(Clone, Copy)]
enum RampSlotPaintedWhenUnset {
    Surface(usize),
    Text(usize),
    Accent(usize),
    RampsOnlyLikeTheSelectionTint,
}

const READ_DIRECTLY_BY_VIEWS_AS_EARLIER_NAME_ROLE_AND_FALLBACK: &[(
    &str,
    Role,
    RampSlotPaintedWhenUnset,
)] = &[
    ("canvas", Role::Canvas, RampSlotPaintedWhenUnset::Surface(0)),
    (
        "messageSurface",
        Role::ChatBubble,
        RampSlotPaintedWhenUnset::Surface(2),
    ),
    (
        "sidebar",
        Role::Sidebar,
        RampSlotPaintedWhenUnset::Surface(1),
    ),
    (
        "sidebarMutedForeground",
        Role::SidebarLabel,
        RampSlotPaintedWhenUnset::Text(4),
    ),
    (
        "sidebarRowSelected",
        Role::SidebarSelection,
        RampSlotPaintedWhenUnset::RampsOnlyLikeTheSelectionTint,
    ),
    (
        "mutedForeground",
        Role::TextSecondary,
        RampSlotPaintedWhenUnset::Text(3),
    ),
    ("text", Role::Text, RampSlotPaintedWhenUnset::Text(0)),
    (
        "input",
        Role::Field,
        RampSlotPaintedWhenUnset::RampsOnlyLikeTheSelectionTint,
    ),
    (
        "placeholder",
        Role::FieldPlaceholder,
        RampSlotPaintedWhenUnset::RampsOnlyLikeTheSelectionTint,
    ),
    (
        "surfaceOverlay",
        Role::SurfaceFloating,
        RampSlotPaintedWhenUnset::Surface(1),
    ),
    (
        "codeBackground",
        Role::Code,
        RampSlotPaintedWhenUnset::Surface(0),
    ),
    (
        "codeForeground",
        Role::CodeText,
        RampSlotPaintedWhenUnset::RampsOnlyLikeTheSelectionTint,
    ),
    (
        "terminalBackground",
        Role::Terminal,
        RampSlotPaintedWhenUnset::Surface(0),
    ),
    (
        "terminalForeground",
        Role::TerminalText,
        RampSlotPaintedWhenUnset::RampsOnlyLikeTheSelectionTint,
    ),
    (
        "terminalCursor",
        Role::TerminalCursor,
        RampSlotPaintedWhenUnset::Accent(3),
    ),
    (
        "terminalSelection",
        Role::TerminalSelection,
        RampSlotPaintedWhenUnset::Surface(3),
    ),
    (
        "terminalScrollbar",
        Role::TerminalScrollbar,
        RampSlotPaintedWhenUnset::Text(4),
    ),
    (
        "terminalScrollbarHover",
        Role::TerminalScrollbarHover,
        RampSlotPaintedWhenUnset::Text(3),
    ),
];

const EARLIER_SAVED_THEMES: usize = 15;

const ONE_DIFFERENCE_KEPT_ON_PURPOSE_IN_THE_HANDWRITTEN_FIXTURE: &[(&str, &str)] =
    &[("handmade", "mutedForeground")];

fn cases() -> Vec<(String, Value, Value)> {
    let files: Vec<Value> =
        serde_json::from_str(FILES_THE_EARLIER_EDITOR_WROTE).expect("fixture files");
    let rendered: Vec<Value> =
        serde_json::from_str(WHAT_THE_EARLIER_LOADER_RENDERED).expect("fixture rendering");
    assert_eq!(files.len(), rendered.len());
    assert_eq!(
        files.len(),
        EARLIER_SAVED_THEMES,
        "every fixture is checked"
    );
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

fn slot(palette: &Palette, fallback: RampSlotPaintedWhenUnset) -> Option<[u8; 4]> {
    let hex = match fallback {
        RampSlotPaintedWhenUnset::Surface(i) => palette.surface[i],
        RampSlotPaintedWhenUnset::Text(i) => palette.text[i],
        RampSlotPaintedWhenUnset::Accent(i) => palette.accent[i],
        RampSlotPaintedWhenUnset::RampsOnlyLikeTheSelectionTint => return None,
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
            for &(name, role, fallback) in READ_DIRECTLY_BY_VIEWS_AS_EARLIER_NAME_ROLE_AND_FALLBACK
            {
                let earlier = rgba(&old["roles"][name]);
                let current = now.roles.get(role.id()).copied();
                if earlier == current {
                    continue;
                }
                let earlier = earlier.or_else(|| slot(&palette, fallback));
                let current = current.or_else(|| slot(&palette, fallback));
                if earlier != current
                    && ONE_DIFFERENCE_KEPT_ON_PURPOSE_IN_THE_HANDWRITTEN_FIXTURE
                        .contains(&(label.as_str(), name))
                {
                    continue;
                }
                assert_eq!(
                    current,
                    earlier,
                    "{label} {mode:?}: {name} as {}",
                    role.id()
                );
            }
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
            assert_eq!(
                current, earlier,
                "{label} {mode:?}: colors the stylesheet gives the app's regions keep their keys"
            );
            assert!(
                !now.roles.contains_key(Role::Ring.id()),
                "{label}: the ring was never themeable, so it stays the design system's"
            );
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
    assert_eq!(library.themes.len(), EARLIER_SAVED_THEMES);
    assert_eq!(library.selection(ThemeMode::Light), Some("styled"));
    assert_eq!(library.selection(ThemeMode::Dark), Some("handmade"));
    let saved = serde_json::to_value(&library).expect("save");
    for theme in saved["themes"].as_array().expect("themes") {
        assert_eq!(theme[FORMAT_KEY], 1);
        assert!(theme.get("colors").is_none());
    }
    assert_eq!(
        saved["light"], "styled",
        "the family choices Peel reads keep their keys"
    );
    assert_eq!(saved["dark"], "handmade");
    let again: ThemeLibrary = serde_json::from_value(saved).expect("reload");
    assert!(!again.migrated(), "a current library is not saved again");
    assert_eq!(again.themes, library.themes);
}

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
    workspace.update(
        cx,
        save_as_launch_would_have_since_test_workspaces_get_their_state_path_after_launch,
    );
    saved(&workspace, cx).await;
    let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let library = &written["custom_themes"];
    assert_eq!(
        library["themes"].as_array().map(Vec::len),
        Some(EARLIER_SAVED_THEMES)
    );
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
        assert_eq!(ws.custom_themes.themes.len(), EARLIER_SAVED_THEMES);
        assert_eq!(
            ws.persist_requests + 1,
            first,
            "only the earlier format asks for a save at launch"
        );
    });
}

fn save_as_launch_would_have_since_test_workspaces_get_their_state_path_after_launch(
    workspace: &mut crate::views::workspace::Workspace,
    cx: &mut gpui::Context<'_, crate::views::workspace::Workspace>,
) {
    workspace.persist_view(cx);
}
