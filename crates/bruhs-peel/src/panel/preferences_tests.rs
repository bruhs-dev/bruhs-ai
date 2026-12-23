use super::{tests::TestPanel, Sidebar};
use crate::{snapshot, EpochMs};
use peel::{Control, Input, Key, Session, WebAppearance, WebOptions};
use serde_json::{json, Value};
use std::sync::Arc;

const PRIMARY: &str = "14f69d7d-c87c-4de0-a98a-c4d9713171c4";
const SELECTED: &str = "3a95f2cb-f671-461c-9e7b-af6915163e70";
const DRAFT: &str = "Unsent draft 🍊";

fn workspace(preferences: Option<Value>) -> Session<Sidebar> {
    let mut data = json!({
        "threads": [{
            "id": "local", "title": "Local fixture", "project_name": "",
            "peel_draft": DRAFT,
            "messages": [{"role": "assistant", "content": "Saved answer"}]
        }]
    });
    if let Some(value) = preferences {
        data["browser_preferences"] = value;
    }
    let mut model = snapshot::decode(
        &serde_json::to_vec(&data).unwrap(),
        EpochMs::new(1_770_000_000_000).unwrap(),
    )
    .unwrap();
    model.panel.service = Some(Arc::new(TestPanel));
    let ui = Session::new(model, 1280., 740.);
    assert_chat(&ui);
    ui
}

fn assert_chat(ui: &Session<Sidebar>) {
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor{value,..} if value == DRAFT)
    );
    assert!(
        matches!(&ui.node("reply").unwrap().control, Control::Document{text,..} if text.text().contains("Saved answer"))
    );
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn open(ui: &mut Session<Sidebar>) {
    press(ui, "panel-toggle");
    press(ui, "panel-preview");
    assert_eq!(ui.take_focus(), Some("preview-url"));
}

fn navigate(ui: &mut Session<Sidebar>, port: &str) {
    assert!(ui.input("preview-url", Input::Edit(port.into())));
    press(ui, "preview-url");
}

fn check_named(options: &WebOptions) {
    assert_eq!(options.zoom_percent, 125);
    assert_eq!(options.viewport, Some((390, 844)));
    assert!(matches!(options.appearance, WebAppearance::Dark));
    assert_eq!(
        options.profile,
        Some(
            bruhs_models::Uuid::parse_str(SELECTED)
                .unwrap()
                .into_bytes()
        )
    );
}

fn check_committed(ui: &Session<Sidebar>, expected: &str) {
    check_named(ui.model().panel.page_options().unwrap());
    assert!(
        matches!(&ui.node("preview-url").unwrap().control, Control::Field{value,..} if value == expected)
    );
    assert!(ui.node("preview-error").is_none());
    #[cfg(target_os = "macos")]
    {
        let Control::WebView { session, url, .. } = &ui.node("preview-page").unwrap().control
        else {
            panic!("missing embedded preview")
        };
        assert_eq!(url, expected);
        check_named(session.options());
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert!(ui.node("preview-page").is_none());
        assert!(ui.node("preview-external").is_some());
    }
}

#[test]
fn panel_preview_saved_profile_and_page_settings_survive_clear_close_and_reopen() {
    let mut ui = workspace(Some(json!({
        "default_profile": SELECTED,
        "profiles":[{"id":PRIMARY,"name":"Work"},{"id":SELECTED,"name":"Review"}],
        "appearance":"dark",
        "zoom_percent":125,
        "viewport":{"mode":"iphone-12-pro","width":390,"height":844}
    })));
    open(&mut ui);
    navigate(&mut ui, "5173");
    #[cfg(target_os = "macos")]
    if !objc2::available!(macos = 14.0) {
        assert!(ui.model().panel.page_options().is_err());
        assert!(ui.node("preview-page").is_none());
        assert!(ui.node("preview-error").is_some());
        return;
    }
    check_committed(&ui, "http://localhost:5173");
    press(&mut ui, "preview-clear");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert!(ui.node("preview-page").is_none());
    check_named(ui.model().panel.page_options().unwrap());
    navigate(&mut ui, "8080");
    check_committed(&ui, "http://localhost:8080");
    press(&mut ui, "panel-close");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_chat(&ui);
    check_named(ui.model().panel.page_options().unwrap());
    press(&mut ui, "panel-toggle");
    check_committed(&ui, "http://localhost:8080");
}

#[test]
fn panel_preview_bad_or_dangling_profile_never_falls_back_to_the_default_session() {
    for preferences in [
        json!({"default_profile":"malformed","profiles":[{"id":"malformed","name":"Work"}]}),
        json!({"default_profile":SELECTED,"profiles":[{"id":PRIMARY,"name":"Work"}]}),
        json!({"default_profile":SELECTED}),
        json!({"default_profile":{"id":SELECTED}}),
    ] {
        let mut ui = workspace(Some(preferences));
        assert!(ui.model().panel.page_options().is_err());
        open(&mut ui);
        navigate(&mut ui, "3000");
        assert!(ui.node("preview-page").is_none());
        #[cfg(target_os = "macos")]
        assert!(ui.node("preview-error").is_some());
        press(&mut ui, "panel-close");
        assert_chat(&ui);
        assert!(ui.model().panel.page_options().is_err());
    }
}

#[test]
fn panel_preview_legacy_and_unselected_profiles_use_builtin_defaults() {
    for preferences in [
        None,
        Some(Value::Null),
        Some(json!({})),
        Some(
            json!({"profiles":[{"id":PRIMARY,"name":"Work"}],"default_profile":null,
            "viewport":{"mode":"fill","width":1280,"height":800}}),
        ),
    ] {
        let ui = workspace(preferences);
        let options = ui.model().panel.page_options().unwrap();
        assert_eq!(options.profile, None);
        assert_eq!(options.zoom_percent, 100);
        assert_eq!(options.viewport, None);
        assert!(matches!(options.appearance, WebAppearance::System));
    }
}

#[test]
fn panel_preview_import_applies_desktop_zoom_and_responsive_viewport_limits() {
    for (saved, expected) in [(1, 50), (350, 200)] {
        let ui = workspace(Some(json!({
            "appearance":"light","zoom_percent":saved,
            "viewport":{"mode":"responsive","width":220,"height":9000}
        })));
        let options = ui.model().panel.page_options().unwrap();
        assert_eq!(options.zoom_percent, expected);
        assert_eq!(options.viewport, Some((240, 7680)));
        assert!(matches!(options.appearance, WebAppearance::Light));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_preview_never_mounts_a_default_page_while_resolving_a_live_profile() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    std::fs::write(
        &path,
        br#"{"threads":[],"browser_preferences":{"zoom_percent":150}}"#,
    )
    .unwrap();
    let mut app = Sidebar::fixture();
    app.panel.service = Some(Arc::new(TestPanel));
    app.panel.browser_source(path.clone());
    let mut ui = Session::new(app, 1280., 740.);
    ui.take_requests();
    open(&mut ui);
    let pending: Vec<_> = ui
        .take_requests()
        .into_iter()
        .filter_map(|job| job.run())
        .collect();
    assert_eq!(pending.len(), 2);
    navigate(&mut ui, "3000");
    assert!(ui.node("preview-wait").is_some());
    assert!(ui.node("preview-page").is_none());
    press(&mut ui, "panel-close");
    for result in pending {
        assert!(!ui.complete(result));
    }
    std::fs::write(
        &path,
        br#"{"browser_preferences":{"default_profile":"broken"}}"#,
    )
    .unwrap();
    press(&mut ui, "panel-toggle");
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
    assert!(ui.node("preview-page").is_none());
    assert!(ui.node("preview-error").is_some());
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_changes_the_next_page_and_keeps_the_draft() {
    let mut ui = workspace(None);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(
        ui.input("settings-browser", Input::Activate),
        "missing Browser section"
    );
    press(&mut ui, "browser-zoom");
    assert!(ui.input("browser-choices", Input::Open(5)));
    press(&mut ui, "browser-appearance");
    assert!(ui.input("browser-choices", Input::Open(2)));
    press(&mut ui, "browser-viewport");
    assert!(ui.input("browser-choices", Input::Open(4)));
    press(&mut ui, "settings-close");
    assert_chat(&ui);
    open(&mut ui);
    navigate(&mut ui, "5173");
    let options = ui.model().panel.page_options().unwrap();
    assert_eq!(options.zoom_percent, 125);
    assert_eq!(options.viewport, Some((390, 844)));
    assert_eq!(options.appearance, WebAppearance::Dark);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_uses_saved_search_engine_for_explicit_queries_only() {
    let mut ui = workspace(Some(
        json!({"engine":"custom", "custom_url":"https://example.org/find/%s"}),
    ));
    open(&mut ui);
    navigate(&mut ui, "c++ & é");
    let Some(Control::WebView { url, .. }) = ui.node("preview-page").map(|n| &n.control) else {
        panic!("saved search engine ignored");
    };
    assert_eq!(url, "https://example.org/find/c%2B%2B%20%26%20%C3%A9");
    for input in [
        "file:///private/draft",
        "http://name@host.test",
        "mailto:private@example.org",
        "data:text/plain,private",
    ] {
        navigate(&mut ui, input);
        assert!(ui.node("preview-error").is_some());
        assert!(ui.take_requests().is_empty());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_escape_validation_and_profile_isolation() {
    let mut ui = workspace(None);
    open(&mut ui);
    navigate(&mut ui, "5173");
    assert!(ui.shortcut(
        peel::Shortcut::character(',', false, false),
        Some("preview-url")
    ));
    press(&mut ui, "settings-browser");
    press(&mut ui, "browser-zoom");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("browser-zoom"));
    assert!(ui.node("browser-choices").is_none());
    let addable = |ui: &Session<Sidebar>| {
        matches!(
            ui.node("browser-add-profile").unwrap().control,
            Control::Button { enabled: true, .. }
        )
    };
    assert!(!addable(&ui));
    assert!(ui.input("browser-profile-name", Input::Edit(" ".into())));
    assert!(!addable(&ui));
    for name in ["Default", "Built-in profile"] {
        assert!(ui.input("browser-profile-name", Input::Edit(name.into())));
        press(&mut ui, "browser-add-profile");
        assert!(ui.node("browser-problem").is_some());
    }
    assert!(ui.input("browser-profile-name", Input::Edit("Work".into())));
    press(&mut ui, "browser-add-profile");
    assert!(ui.node("browser-problem").is_none());
    assert!(ui.model().panel.page_options().unwrap().profile.is_none());
    press(&mut ui, "browser-profile");
    assert!(ui.input("browser-choices", Input::Open(1)));
    assert!(ui.model().panel.page_options().unwrap().profile.is_some());
    press(&mut ui, "settings-close");
    assert!(
        ui.node("preview-page").is_none(),
        "a page was replayed into another profile"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_invalid_preferences_cannot_be_overwritten() {
    let mut ui = workspace(Some(json!({"default_profile":"bad"})));
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-browser");
    assert!(ui.node("browser-read-error").is_some());
    assert!(ui.node("browser-add-profile").is_none());
    assert!(ui.model().panel.browser_edits().is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_switches_have_visible_and_spoken_states() {
    let mut ui = workspace(None);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-browser");
    for key in [
        "browser-auto-preview",
        "browser-show-keys",
        "browser-show-clicks",
    ] {
        let state = |ui: &Session<Sidebar>| {
            let node = ui.node(key).unwrap();
            let Control::Button {
                style: Some(style), ..
            } = &node.control
            else {
                panic!("missing visible Browser switch")
            };
            let enabled = node.control.toggled().unwrap();
            let accessible = style.accessibility_label.as_deref().unwrap();
            assert!(accessible.ends_with(if enabled { ", on" } else { ", off" }));
            (enabled, style.svg.expect("missing visible Browser switch"))
        };
        let (before, art) = state(&ui);
        press(&mut ui, key);
        let (after, other) = state(&ui);
        assert_ne!(before, after);
        assert_ne!(art, other);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_groups_its_choices_and_stacks_them_when_narrow() {
    for (width, beside) in [(1100., true), (650., false)] {
        let mut ui = workspace(None);
        ui.resize(width, 820.);
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        press(&mut ui, "settings-browser");
        let bounds = |key: &str| ui.node(key).unwrap_or_else(|| panic!("{key}")).bounds;
        let order = [
            "browser-engine",
            "browser-links",
            "browser-profiles",
            "browser-profile-name",
            "browser-preview",
            "browser-viewport",
            "browser-appearance",
            "browser-zoom",
            "browser-auto-preview",
            "browser-recording",
            "browser-frame-rate",
            "browser-show-keys",
            "browser-show-clicks",
        ];
        for pair in order.windows(2) {
            assert!(bounds(pair[0]).y < bounds(pair[1]).y, "{pair:?}");
        }
        let title = bounds("browser-engine-label");
        let choice = bounds("browser-engine");
        assert_eq!(choice.y < title.y + title.height, beside);
        assert!((choice.width - 318.).abs() <= 2.);
        assert!(
            ui.node("browser-profile").is_none(),
            "one built-in profile leaves nothing to choose"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_shows_the_chosen_search_engine_mark() {
    use peel::Control;
    let mut marks = Vec::new();
    for engine in ["duckduckgo", "google", "bing", "brave", "kagi", "ecosia"] {
        let mut ui = workspace(Some(json!({ "engine": engine })));
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        press(&mut ui, "settings-browser");
        let Control::Button {
            style: Some(style), ..
        } = &ui.node("browser-engine").unwrap().control
        else {
            panic!("the search engine is not a menu")
        };
        let mark = style.svg.expect("the search engine has no mark");
        assert!(mark.starts_with(b"\x89PNG") && style.preserve_svg_color);
        assert!(!marks.contains(&mark), "{engine} repeats another mark");
        marks.push(mark);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_descriptions_leave_room_for_their_last_character() {
    let mut ui = workspace(None);
    ui.resize(1280., 2400.);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-browser");
    let bounds = ui.node("browser-frame-rate-detail").unwrap().bounds;
    let words = "30 fps saves storage. 60 fps is smoother.".len();
    let needed = 13. * 0.62 * f64::from(u16::try_from(words).unwrap());
    assert!(
        needed <= bounds.width || bounds.height >= 40.,
        "the frame rate description needs {needed} of {bounds:?}"
    );
}
