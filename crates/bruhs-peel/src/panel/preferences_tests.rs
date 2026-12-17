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
