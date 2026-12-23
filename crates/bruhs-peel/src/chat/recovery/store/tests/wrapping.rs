use super::*;

#[test]
fn settings_word_wrap_patches_only_the_font_choice_across_restarts() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["fonts"] =
        json!({"wrap":false,"hide_context_after_start":true,"unknown":{"name":"Café"}});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();

    for (choice, expected, active) in [
        (1, json!(true), "Off"),
        (0, Value::Null, "Code, diffs, and previews"),
        (2, json!(false), "Diffs and previews (default)"),
    ] {
        let mut ui = window(dir.path(), &path).unwrap();
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        let menu = ui.node("settings-word-wrap").unwrap();
        assert_eq!(menu.control.name(), active);
        assert!(ui.input("settings-word-wrap", Input::Activate));
        assert!(ui.input("wrap-choices", Input::Open(choice)));
        save(&mut ui);
        drop(ui);
        state["fonts"]["wrap"] = expected;
        assert_eq!(read(&path)["fonts"], state["fonts"]);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_profile_and_display_edits_preserve_unrelated_preferences() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["browser_preferences"] = json!({"engine":"brave", "zoom_percent":110, "foreign":{"version":77}, "viewport":{"mode":"fill","prior":"old"}});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-browser", Input::Activate));
    assert!(ui.input("browser-profile-name", Input::Edit("Research".into())));
    assert!(ui.input("browser-add-profile", Input::Activate));
    save(&mut ui);
    assert!(ui.input("browser-profile", Input::Activate));
    assert!(ui.input("browser-choices", Input::Open(1)));
    save(&mut ui);
    assert!(ui.input("browser-viewport", Input::Activate));
    assert!(ui.input("browser-choices", Input::Open(4)));
    save(&mut ui);
    drop(ui);
    let after = read(&path);
    let saved = &after["browser_preferences"];
    assert_eq!(saved["engine"], "brave");
    assert_eq!(saved["foreign"]["version"], 77);
    assert_eq!(saved["zoom_percent"], 110);
    assert_eq!(saved["viewport"]["mode"], "iphone-12-pro");
    assert_eq!(saved["viewport"]["prior"], "old");
    assert_eq!(saved["profiles"][0]["name"], "Research");
    assert_eq!(saved["default_profile"], saved["profiles"][0]["id"]);
    let ui = window(dir.path(), &path).unwrap();
    let prefs = ui.model().panel.browser_settings().unwrap();
    assert_eq!(prefs.viewport.dimensions(), Some((390, 844)));
    assert_eq!(prefs.default_profile, Some(prefs.profiles[0].id));
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_requires_confirmation_and_ownership_before_releasing_a_profile() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let id = bruhs_models::Uuid::new_v4();
    let mut data = read(&path);
    data["browser_preferences"] =
        json!({"profiles":[{"name":"Work","id":id}],"default_profile":id});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-browser", Input::Activate));
    assert!(
        ui.input("browser-delete", Input::Activate),
        "missing profile removal confirmation"
    );
    assert_eq!(ui.take_focus(), Some("browser-keep"));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("browser-confirm").is_none());
    assert_eq!(
        ui.model().panel.browser_settings().unwrap().default_profile,
        Some(id)
    );
    assert!(ui.take_requests().is_empty());
    let mut other = window(dir.path(), &path).unwrap();
    assert!(other.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(other.input("settings-browser", Input::Activate));
    assert!(!other.input("browser-delete", Input::Activate));
    assert!(other.node("browser-confirm").is_none());
    assert_eq!(
        read(&path)["browser_preferences"],
        data["browser_preferences"]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_removes_only_known_profiles_from_an_existing_workspace() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let first = bruhs_models::Uuid::new_v4();
    let other = bruhs_models::Uuid::new_v4();
    let mut data = read(&path);
    data["browser_preferences"] =
        json!({"profiles":[{"name":"First","id":first}],"default_profile":first});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-browser", Input::Activate));
    assert!(ui.input("browser-profile", Input::Activate));
    assert!(ui.input("browser-choices", Input::Open(0)));
    save(&mut ui);
    let external = json!({"id":other,"name":"Other","unknown":true});
    let mut doc = read(&path);
    doc["browser_preferences"]["profiles"]
        .as_array_mut()
        .unwrap()
        .push(external.clone());
    let live = ui.model().live.as_ref().unwrap();
    let recovery = live.recovery.as_ref().unwrap();
    let mut after = Workspace::capture(ui.model(), live, recovery);
    after.browser_preferences = Some(json!({"default_profile":null,"profiles":[]}));
    let next = view::View::of(&after).unwrap();
    let disk = recovery.disk.lock().unwrap();
    let Disk::Store(writer) = &*disk else {
        panic!("expected live workspace")
    };
    let updated = diff::apply(&doc.to_string(), &writer.baseline, &next).unwrap();
    drop(disk);
    let saved: Value = serde_json::from_str(&updated).unwrap();
    assert_eq!(
        saved["browser_preferences"]["profiles"],
        json!([external]),
        "deleted profile returned on disk"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_recording_preferences_and_reset_preserve_profiles() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let id = bruhs_models::Uuid::new_v4();
    let mut data = read(&path);
    let profiles = json!([{"name":"Video","id":id,"foreign":9}]);
    data["browser_preferences"] = json!({"profiles":profiles,"default_profile":id,"future":5});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("recording".into())));
    ui.input("settings-search", Input::Activate);
    assert!(
        ui.input("browser-frame-rate", Input::Activate),
        "missing browser recording choices"
    );
    assert!(ui.input("browser-choices", Input::Open(1)));
    for (key, before) in [
        ("browser-show-keys", false),
        ("browser-show-clicks", false),
        ("browser-auto-preview", true),
    ] {
        assert_eq!(ui.node(key).unwrap().control.toggled(), Some(before));
        assert!(ui.input(key, Input::Activate));
        assert_eq!(ui.node(key).unwrap().control.toggled(), Some(!before));
    }
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let prefs = &saved["browser_preferences"];
    assert_eq!(prefs["recording_frame_rate"], 60);
    assert_eq!(prefs["recording_show_key_presses"], true);
    assert_eq!(prefs["recording_show_mouse_presses"], true);
    assert_eq!(prefs["auto_show_floating_preview"], false);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    for key in [
        "settings-notifications",
        "settings-restore-device",
        "settings-restore-device-cancel",
        "settings-restore-device",
        "settings-restore-device-confirm",
    ] {
        assert!(ui.input(key, Input::Activate), "{key}");
    }
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let prefs = &saved["browser_preferences"];
    assert_eq!(prefs["profiles"], profiles);
    assert_eq!(prefs["future"], 5);
    assert!(prefs["default_profile"].is_null());
    let settings: bruhs_ui::browser::BrowserPreferences =
        serde_json::from_value(prefs.clone()).unwrap();
    assert!(!settings.has_changed_settings());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_persists_each_scheme_and_preserves_installed_themes_on_reset() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    let themes = json!([{"bruhs-theme":1,"name":"Sky","modes":{"dark":{"canvas":"#152235"}}}]);
    data["appearance"] = json!({"scheme":"dark","contrast":104,"light_theme":"grove","extra":23});
    data["custom_themes"] = json!({"dark":"sky","themes":themes,"foreign":9});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("color scheme".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("settings-scheme-dark"));
    for (key, index) in [("theme-dark-family", 4), ("theme-scheme", 1)] {
        assert!(ui.input(key, Input::Activate));
        assert!(ui.input("theme-choices", Input::Open(index)));
    }
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(
        saved["appearance"],
        json!({"scheme":"light","contrast":104,"light_theme":"grove","dark_theme":"iris","extra":23})
    );
    assert_eq!(
        saved["custom_themes"],
        json!({"dark":null,"themes":themes,"foreign":9})
    );
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(!ui.model().theme().unwrap().dark);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    for key in [
        "settings-notifications",
        "settings-restore-device",
        "settings-restore-device-confirm",
    ] {
        assert!(
            ui.input(key, Input::Activate),
            "theme defaults unavailable at {key}"
        );
    }
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["appearance"]["scheme"], "system");
    assert_eq!(saved["appearance"]["contrast"], 100);
    assert_eq!(saved["appearance"]["light_theme"], "bruhs");
    assert_eq!(saved["appearance"]["dark_theme"], "bruhs");
    assert_eq!(saved["appearance"]["extra"], 23);
    assert_eq!(saved["custom_themes"]["themes"], themes);
}

#[cfg(target_os = "macos")]
#[test]
fn meeting_settings_search_preserves_recording_consent_and_persists_live_model() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"] =
        json!({"live_whisper_model":"tiny_en","suppressed_events":["day-off"],"future":19});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("Minimum attendees".into())));
    assert!(
        ui.input("settings-search", Input::Activate),
        "Meeting recording preferences are missing from Settings search"
    );
    assert!(ui.node("meetings-auto-record").is_some());
    assert!(ui.node("meetings-attendees-plus").is_none());
    assert!(ui.node("meetings-remove-exclusion").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("meetings-live-model", Input::Activate));
    assert!(ui.input("meetings-models", Input::Open(2)));
    save(&mut ui);
    drop(ui);
    state["meeting_prefs"]["live_whisper_model"] = json!("small_en");
    assert_eq!(read(&path)["meeting_prefs"], state["meeting_prefs"]);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-meetings", Input::Activate));
    assert!(ui
        .node("meetings-live-model")
        .unwrap()
        .control
        .name()
        .contains("Small"));
}

#[cfg(target_os = "macos")]
#[test]
fn settings_typefaces_keep_separate_prompt_and_terminal_when_wrap_changes() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    data["fonts"] = json!({"code":"Menlo","interface":"Georgia","wrap":true,"unknown":{"scale":2}});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let face = ui.model().theme().unwrap().body.font;
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("interface font".into())));
    assert!(
        ui.input("settings-search", Input::Activate),
        "missing installed font search"
    );
    assert_eq!(
        ui.take_focus(),
        Some("settings-font-interface"),
        "missing installed font search"
    );
    assert!(ui
        .node("settings-font-interface")
        .unwrap()
        .control
        .name()
        .contains("Georgia"));
    assert!(ui.node("settings-font-prompt").is_none());
    assert!(ui.input("settings-separate-fonts", Input::Activate));
    for key in ["settings-font-prompt", "settings-font-terminal"] {
        assert!(ui.node(key).unwrap().control.name().contains("Menlo"));
    }
    for key in ["settings-font-code", "settings-font-interface"] {
        assert!(ui.input(key, Input::Activate));
        assert!(ui.input("theme-choices", Input::Open(0)));
    }
    assert!(face != ui.model().theme().unwrap().body.font);
    assert!(ui.input("settings-word-wrap", Input::Activate));
    assert!(ui.input("wrap-choices", Input::Open(2)));
    save(&mut ui);
    drop(ui);
    let expected = json!({"separate":true,"prompt":"Menlo","terminal":"Menlo","code":"","interface":"","wrap":false,"unknown":{"scale":2}});
    assert_eq!(read(&path)["fonts"], expected);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("appearance-advanced-fonts", Input::Activate));
    assert!(ui
        .node("settings-font-prompt")
        .unwrap()
        .control
        .name()
        .contains("Menlo"));
    assert!(ui.input("settings-separate-fonts", Input::Activate));
    assert!(ui.node("settings-font-prompt").is_none());
    save(&mut ui);
    assert_eq!(read(&path)["fonts"]["terminal"], "Menlo");
}

#[cfg(target_os = "macos")]
#[test]
fn settings_maintenance_preserves_other_policies_and_unlisted_retention() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["maintenance"] =
        json!({"retention_days":19,"keep_awake":false,"auto_pull":true,"future":"retained"});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("log retention".into())));
    assert!(
        ui.input("settings-search", Input::Activate),
        "missing Maintenance settings search"
    );
    assert!(ui.input("settings-keep-awake", Input::Activate));
    save(&mut ui);
    state["maintenance"]["keep_awake"] = json!(true);
    assert_eq!(read(&path)["maintenance"], state["maintenance"]);
    assert!(ui.input("settings-log-retention", Input::Activate));
    assert!(ui.input("settings-retention-options", Input::Open(2)));
    save(&mut ui);
    drop(ui);
    state["maintenance"]["retention_days"] = json!(7);
    assert_eq!(read(&path)["maintenance"], state["maintenance"]);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-maintenance", Input::Activate));
    assert!(ui
        .node("settings-log-retention")
        .unwrap()
        .control
        .name()
        .contains("7 days"));
}

#[cfg(target_os = "macos")]
#[test]
fn settings_maintenance_holds_one_assertion_per_turn_and_releases_on_close() {
    use std::sync::Mutex;
    #[derive(Clone, Default)]
    struct Host(Arc<Mutex<Vec<bool>>>);
    impl crate::chat::MaintenanceHost for Host {
        fn prevent_idle_sleep(&self) -> Box<dyn FnOnce()> {
            self.0.lock().unwrap().push(true);
            let trace = self.0.clone();
            Box::new(move || trace.lock().unwrap().push(false))
        }
        fn capture_retention(&self, _: Option<u16>) -> Result<u16, String> {
            unreachable!()
        }
        fn cleanup(&self, _: u16, _: u16) -> Result<String, String> {
            unreachable!()
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(
        &path,
        br#"{"threads":[],"maintenance":{"keep_awake":true}}"#,
    )
    .unwrap();
    let host = Host::default();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |s| {
        s.dock.maintenance.host = Some(Arc::new(host.clone()));
    })
    .unwrap();
    send(&mut ui, "one");
    assert_eq!(*host.0.lock().unwrap(), [true, false]);
    assert!(ui.input("draft", Input::Edit("two".into())));
    assert!(ui.input("send", Input::Activate));
    assert_eq!(*host.0.lock().unwrap(), [true, false, true]);
    drop(ui);
    assert_eq!(*host.0.lock().unwrap(), [true, false, true, false]);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_labs_preserves_unknown_switches_and_task_models_across_restarts() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["labs_flags"] = json!({"guest_links":true,"simlock_hosts":false,"future":42});
    state["task_models"] =
        json!({"suggestion_model":"codex/fixture","summary":"claude/fixture","other":7});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("guest links".into())));
    assert!(
        ui.input("settings-search", Input::Activate),
        "missing Labs settings search"
    );
    for key in [
        "labs-enable-guest-links",
        "labs-enable-simlock-hosts",
        "labs-enable-suggestions",
    ] {
        assert!(ui.input(key, Input::Activate), "{key}");
        save(&mut ui);
    }
    drop(ui);
    state["labs_flags"]["guest_links"] = json!(false);
    state["labs_flags"]["simlock_hosts"] = json!(true);
    state["task_models"]["prompt_suggestions"] = json!(false);
    assert_eq!(read(&path)["labs_flags"], state["labs_flags"]);
    assert_eq!(read(&path)["task_models"], state["task_models"]);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-labs", Input::Activate));
    assert!(ui.input("labs-enable-guest-links", Input::Activate));
    save(&mut ui);
    state["labs_flags"]["guest_links"] = json!(true);
    assert_eq!(read(&path)["labs_flags"], state["labs_flags"]);
}

#[cfg(target_os = "macos")]
#[test]
fn prompt_prediction_accepts_only_a_live_matching_prefix_without_sending() {
    use crate::chat::{DesktopServices, FileStore};
    use bruhs_models::logic::prompt_suggestion::SuggestionReply;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let sent = Sent::default();
    let mut ui = launch_with(dir.path(), &path, None, &sent, |s| {
        s.live.as_mut().unwrap().predictions =
            DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
                .with_prompt_suggestions(|req, _| {
                    assert!(req.is_valid());
                    assert_eq!(req.model, "gpt-6-luna");
                    assert!(req.messages.last().unwrap().text.starts_with("answer to "));
                    Some(SuggestionReply {
                        suggestion: "Inspect 京都 🍊".into(),
                    })
                })
                .predictions;
    })
    .unwrap();
    let pending = |ui: &mut Session<Sidebar>| {
        ui.take_requests()
            .into_iter()
            .find(|r| r.key() == Some("next-prompt"))
            .unwrap()
    };
    send(&mut ui, "one");
    let job = pending(&mut ui);
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(
        ui.model().prompt_completion().as_deref(),
        Some("Inspect 京都 🍊")
    );
    assert_eq!(draft(&ui), "");
    assert!(ui.input("draft", Input::Edit("Inspect 京".into())));
    assert!(ui.model().prompt_completion().is_some());
    assert!(ui.input("draft", Input::Cancel));
    assert_eq!(draft(&ui), "Inspect 京");
    assert!(ui.model().prompt_completion().is_none());
    assert_eq!(sent.borrow().len(), 1);
    send(&mut ui, "two");
    let old = pending(&mut ui).run().unwrap();
    send(&mut ui, "three");
    let new = pending(&mut ui).run().unwrap();
    assert!(!ui.complete(old));
    assert!(ui.model().prompt_completion().is_none());
    assert!(ui.complete(new));
    assert!(ui.input("draft", Input::Edit("Unrelated".into())));
    assert!(ui.input("draft", Input::Edit(String::new())));
    assert!(ui.model().prompt_completion().is_none());
    assert_eq!(sent.borrow().len(), 3);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_palette_create_rename_and_confirmed_remove_survive_restart() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    let future = json!({"bruhs-theme":87,"id":"future","foreign":true});
    state["appearance"] = json!({"scheme":"dark","dark_theme":"grove","future":17});
    state["custom_themes"] = json!({"themes":[future],"other":[2,3]});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let manage = |ui: &mut Session<Sidebar>, id: u64| {
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-theme-library", Input::Activate));
        assert!(ui.input("theme-library", Input::Open(id)));
    };
    let mut ui = window(dir.path(), &path).unwrap();
    manage(&mut ui, 1);
    assert!(ui.node("theme-remove").is_none());
    assert!(ui.input("theme-duplicate", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Forest".into())));
    assert!(ui.input("theme-role-canvas", Input::Edit("bad color".into())));
    assert!(ui.input("theme-editor-save", Input::Activate));
    assert!(ui.node("theme-editor-error").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-role-canvas", Input::Edit("#163925".into())));
    assert!(ui.input("theme-edit-light", Input::Activate));
    assert!(ui.input("theme-role-canvas", Input::Edit("#effaea".into())));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0xeffaea)
    );
    assert!(ui.input("theme-editor-save", Input::Activate));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x163925)
    );
    save(&mut ui);
    drop(ui);
    let mut saved = read(&path);
    assert_eq!(saved["custom_themes"]["dark"], "forest");
    assert_eq!(saved["custom_themes"]["light"], "forest");
    assert_eq!(saved["custom_themes"]["themes"][0], future);
    assert_eq!(
        saved["custom_themes"]["themes"][1]["modes"]["light"]["canvas"],
        "#effaea"
    );
    saved["custom_themes"]["themes"][1]["future"] = json!(true);
    saved["custom_themes"]["light"] = json!("a-different-theme");
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x163925)
    );
    manage(&mut ui, 5);
    assert!(ui.input("theme-edit", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Forest canopy".into())));
    assert!(ui.input("theme-editor-save", Input::Activate));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let renamed = &saved["custom_themes"]["themes"][1];
    assert_eq!(renamed["name"], "Forest canopy");
    assert_eq!(renamed["id"], "forest");
    assert_eq!(renamed["future"], true);
    assert_eq!(saved["custom_themes"]["light"], "a-different-theme");
    let mut ui = window(dir.path(), &path).unwrap();
    manage(&mut ui, 5);
    assert!(ui.input("theme-remove", Input::Activate));
    assert_eq!(ui.take_focus(), Some("theme-editor-cancel"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("theme-remove"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-remove", Input::Activate));
    assert!(ui.input("theme-confirm-remove", Input::Activate));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["appearance"], state["appearance"]);
    assert_eq!(
        saved["custom_themes"],
        json!({"themes":[future],"other":[2,3],"dark":null,"light":"a-different-theme"})
    );
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(
            bruhs_ui::tokens::ThemeFamily::Grove
                .palette(bruhs_ui::tokens::ThemeMode::Dark)
                .surface[0]
        )
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_palette_rejects_stale_removal_after_an_unrelated_checkpoint() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["custom_themes"] = json!({"dark":"sky","themes":[{"bruhs-theme":1,"id":"sky","name":"Sky","modes":{"dark":{"canvas":"#152235"}}}]});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.input("draft", Input::Edit("Saved first".into())));
    save(&mut ui);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-theme-library", Input::Activate));
    assert!(ui.input("theme-library", Input::Open(5)));
    assert!(ui.input("theme-remove", Input::Activate));
    let mut current = read(&path);
    current["custom_themes"]["themes"][0]["modes"]["dark"]["canvas"] = json!("#163925");
    fs::write(&path, serde_json::to_vec(&current).unwrap()).unwrap();
    assert!(ui.input("theme-confirm-remove", Input::Activate));
    save(&mut ui);
    assert_eq!(read(&path)["custom_themes"], current["custom_themes"]);
}

#[cfg(target_os = "macos")]
#[test]
fn terminal_drawer_commits_only_a_complete_resize_and_clamps_without_overwriting_the_preference() {
    use peel::DividerEvent::*;
    struct Mock;
    impl crate::terminal::Shell for Mock {
        fn poll(
            &mut self,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Result<crate::terminal::Status, String>> {
            std::task::Poll::Pending
        }
        fn input(&mut self, _: peel::DocumentKey) -> Result<(), String> {
            panic!("unexpected input")
        }
        fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
            Ok(())
        }
        fn screen(&self) -> peel::TextSnapshot {
            peel::TextBuffer::default().snapshot()
        }
        fn title(&self) -> String {
            "Synthetic".into()
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut initial = read(&path);
    initial["terminal_drawer_height"] = json!(280.0);
    fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
    let open = || {
        let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |app| {
            app.terminal.launch = Some(Box::new(|_| Box::new(Mock)));
        })
        .unwrap();
        assert!(ui.input("terminal-toggle", Input::Activate));
        ui
    };
    let mut ui = open();
    let height = |ui: &Session<Sidebar>| ui.node("terminal").unwrap().bounds.height;
    let start = height(&ui);
    for event in [Press(320), Move(-400), Cancel] {
        assert!(ui.input("terminal-resize", Input::Divider(event)));
    }
    assert_eq!(height(&ui), start);
    assert!(ui.take_requests().is_empty());
    for event in [Press(320), Move(220), Release] {
        assert!(ui.input("terminal-resize", Input::Divider(event)));
    }
    assert_eq!(height(&ui), start + 100.);
    save(&mut ui);
    assert_eq!(read(&path)["terminal_drawer_height"], 380);
    drop(ui);
    let mut ui = open();
    assert_eq!(height(&ui), start + 100.);
    ui.resize(900., 435.);
    assert!(height(&ui) < start);
    ui.resize(1280., 740.);
    assert_eq!(height(&ui), start + 100.);
    assert!(ui.input("terminal-taller", Input::Activate));
    assert_eq!(height(&ui), start + 148.);
    save(&mut ui);
    assert_eq!(read(&path)["terminal_drawer_height"], 428);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_pair_and_single_mode_keep_the_other_mode_and_width_across_restart() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    let themes = json!([{"bruhs-theme":1,"name":"Sky","modes":{"dark":{"canvas":"#152235"}}}]);
    data["appearance"] = json!({"scheme":"dark","light_theme":"ember","extra":23});
    data["custom_themes"] = json!({"dark":"sky","themes":themes,"foreign":9});
    data["fonts"] = json!({"code":"Menlo","unknown":"preserved"});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.input("draft", Input::Edit("Keep this draft".into())));
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    let previous = ui.model().theme().unwrap().window;
    assert!(
        ui.input("settings-theme-Ocean", Input::Activate),
        "Appearance needs a paired Blueberry theme action"
    );
    assert_eq!(ui.take_focus(), Some("settings-theme-Ocean"));
    for width in [1152., 680., 430.] {
        let mut ui = Session::with_scroll_areas(Sidebar::fixture(), width, 720.);
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui
            .scroll_areas()
            .iter()
            .any(|area| area.key == "appearance-scroll"
                && area.content_height > area.viewport.height));
        for key in [
            "settings-theme-Ocean",
            "settings-theme-Grove-Light",
            "settings-theme-Iris-Dark",
        ] {
            let rect = ui.node(key).expect("theme action").bounds;
            assert!(
                rect.height >= 28. && rect.width >= 80.,
                "theme target {key} has collapsed to {rect:?}"
            );
        }
    }
    let blue = ui.model().theme().unwrap().window;
    assert_ne!(blue, previous);
    assert!(ui.input("settings-theme-Grove-Light", Input::Activate));
    assert_eq!(ui.take_focus(), Some("settings-theme-Grove-Light"));
    assert_eq!(ui.model().theme().unwrap().window, blue);
    assert!(ui.input("width-wide", Input::Activate));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(
        saved["appearance"],
        json!({"scheme":"dark","light_theme":"grove","dark_theme":"ocean","extra":23})
    );
    assert_eq!(
        saved["custom_themes"],
        json!({"dark":null,"themes":themes,"foreign":9})
    );
    assert_eq!(saved["fonts"], data["fonts"]);
    assert_eq!(saved["chat_width"], "wide");
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().theme().unwrap().window, blue);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    for (key, selected) in [
        ("settings-theme-Ocean-Dark", true),
        ("settings-theme-Grove-Light", true),
        ("settings-theme-Ocean-Light", false),
        ("width-wide", true),
    ] {
        let spoken = ui.node(key).unwrap().control.accessibility_label().unwrap();
        assert_eq!(spoken.ends_with(", selected"), selected, "{key}: {spoken}");
    }
    assert!(ui.input("theme-scheme", Input::Activate));
    assert!(ui.input("theme-choices", Input::Open(1)));
    assert!(!ui.model().theme().unwrap().dark);
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep this draft"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_fonts_disclosure_cancels_the_picker_and_search_reveals_the_nested_control() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(
        ui.input("appearance-advanced-fonts", Input::Activate),
        "missing Fonts disclosure"
    );
    assert_eq!(ui.take_focus(), Some("appearance-advanced-fonts"));
    assert!(ui.input("settings-font-code", Input::Activate));
    assert!(ui.node("theme-choices").is_some());
    assert!(ui.input("appearance-advanced-fonts", Input::Activate));
    assert!(ui.node("theme-choices").is_none());
    assert!(ui.node("settings-font-code").is_none());
    assert!(ui.input("settings-search", Input::Edit("interface font".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("settings-font-interface"));
    assert!(ui.input("settings-font-interface", Input::Activate));
    assert!(ui.input("theme-choices", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("settings-font-interface"));
    assert!(ui.input("settings-close", Input::Activate));
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_contrast_repaints_the_window_and_survives_width_changes_and_restart() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    data["appearance"] = json!({"scheme":"dark","contrast":150,"extra":23});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let initial = ui.model().theme().unwrap().window;
    assert_eq!(
        initial,
        peel::Rgb::from_hex(0x080706),
        "saved contrast must affect the native window"
    );
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("contrast".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("contrast-value"));
    let press = |ui: &mut Session<Sidebar>, key: &str| {
        let key = peel::DrawEvent::Key {
            key: key.into(),
            primary: false,
            shift: false,
        };
        assert!(ui.draw_input("contrast-value", key));
    };
    press(&mut ui, "left");
    press(&mut ui, "right");
    assert_eq!(ui.model().theme().unwrap().window, initial);
    press(&mut ui, "right");
    let adjusted = ui.model().theme().unwrap().window;
    assert_ne!(adjusted, initial);
    assert!(ui.input("width-wide", Input::Activate));
    assert!(ui.input("settings-word-wrap", Input::Activate));
    assert!(ui.input("wrap-choices", Input::Open(1)));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    data["appearance"]["contrast"] = json!(155);
    assert_eq!(saved["appearance"], data["appearance"]);
    assert_eq!(saved["chat_width"], "wide");
    assert_eq!(saved["fonts"]["wrap"], true);
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().theme().unwrap().window, adjusted);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("contrast-reset", Input::Activate));
    assert_eq!(ui.take_focus(), Some("contrast-value"));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x141210)
    );
    assert!(ui.node("contrast-reset").is_none());
    save(&mut ui);
    assert_eq!(read(&path)["appearance"]["contrast"], 100);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_zoom_shortcuts_resume_saved_scale_without_changing_the_draft_or_browser() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    data["zoom"] = json!(1.25);
    data["browser_preferences"] = json!({"zoom_percent": 120, "future": true});
    data["appearance"] = json!({"scheme":"dark","contrast":105});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let press = |ui: &mut Session<Sidebar>, key| {
        ui.shortcut(peel::Shortcut::character(key, false, false), Some("draft"))
    };
    assert!(ui.input("draft", Input::Edit("Keep my selection".into())));
    assert!(
        press(&mut ui, '='),
        "Command = should zoom the Mac workspace"
    );
    assert!(press(&mut ui, ','));
    assert_eq!(ui.node("zoom-value").unwrap().control.name(), "150%");
    assert!(ui.input("zoom-less", Input::Activate));
    assert!(ui.input("settings-search", Input::Edit("zoom".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("zoom-more"));
    assert!(ui.input("zoom-more", Input::Activate));
    assert_eq!(ui.node("zoom-value").unwrap().control.name(), "150%");
    assert!(ui.input("settings-close", Input::Activate));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["zoom"], 1.5);
    assert_eq!(saved["browser_preferences"], data["browser_preferences"]);
    assert_eq!(saved["appearance"], data["appearance"]);
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep my selection"
    );
    assert!(press(&mut ui, '-'));
    assert!(press(&mut ui, ','));
    assert_eq!(ui.node("zoom-value").unwrap().control.name(), "125%");
    assert!(ui.input("zoom-reset", Input::Activate));
    assert_eq!(ui.take_focus(), Some("zoom-more"));
    assert_eq!(ui.node("zoom-value").unwrap().control.name(), "100%");
    assert!(ui.node("zoom-reset").is_none());
    assert!(ui.input("settings-close", Input::Activate));
    assert!(press(&mut ui, '+'));
    assert!(press(&mut ui, '0'));
    save(&mut ui);
    assert!(read(&path)["zoom"].is_null());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_zoom_keeps_invalid_workspace_data_readable_and_scales_only_the_working_copy() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("original.json");
    let copy = dir.path().join("copy.json");
    let mut data = json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[]}],"browser_preferences":{"zoom_percent": 120}});
    for invalid in [json!(0.01), json!(4.0), json!("invalid"), json!(null)] {
        data["zoom"] = invalid;
        let bytes = serde_json::to_vec(&data).unwrap();
        let sidebar = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
        assert_eq!(sidebar.window_zoom(), 1.);
    }
    data["zoom"] = json!(1.2);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = Session::new(
        crate::workspace_copy::create_copy(&path, &copy).unwrap(),
        1152.,
        814.,
    );
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert_eq!(ui.node("zoom-value").unwrap().control.name(), "120%");
    assert!(ui.input("zoom-more", Input::Activate));
    assert_eq!(ui.model().window_zoom(), 1.25);
    for (key, limit) in [("zoom-more", "300%"), ("zoom-less", "67%")] {
        for _ in 0..16 {
            if !ui.input(key, Input::Activate) {
                break;
            }
        }
        assert_eq!(ui.node("zoom-value").unwrap().control.name(), limit);
        assert!(matches!(
            &ui.node(key).unwrap().control,
            peel::Control::Button { enabled: false, .. }
        ));
    }
    assert!(ui.input("zoom-reset", Input::Activate));
    assert!(ui.input("zoom-more", Input::Activate));
    assert!(ui.input("zoom-more", Input::Activate));
    drop(ui);
    assert_eq!(read(&path), data);
    assert_eq!(read(&copy)["zoom"], 1.25);
    assert_eq!(
        read(&copy)["browser_preferences"],
        data["browser_preferences"]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_zoom_reflow_keeps_the_active_snapshot_editor_across_the_sidebar_breakpoint() {
    use peel::App;
    let data =
        json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[]}],"zoom":1.75});
    let app = crate::snapshot::decode(
        &serde_json::to_vec(&data).unwrap(),
        bruhs_models::EpochMs::now(),
    )
    .unwrap();
    let mut ui = Session::new(app, 1152. / 1.75, 814. / 1.75);
    assert!(ui.input("draft", Input::Edit("Keep me".into())));
    assert!(ui.shortcut(peel::Shortcut::character('=', false, false), Some("draft")));
    let zoom = ui.model().window_zoom();
    ui.resize(1152. / zoom, 814. / zoom);
    assert!(
        ui.node("draft").is_some(),
        "zoom switched from the draft to the thread list"
    );
    assert_eq!(ui.model().threads["a"].draft, "Keep me");
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    for key in [
        "settings-notifications",
        "settings-restore-device",
        "settings-restore-device-confirm",
    ] {
        assert!(ui.input(key, Input::Activate), "{key}");
    }
    assert_eq!(ui.model().window_zoom(), 1.);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_editor_swatch_previews_and_restores_or_saves_the_current_palette() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["appearance"] = json!({"scheme":"dark","future":17});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Dawn".into())));
    assert!(ui.input("theme-role-canvas", Input::Edit("#183052".into())));
    let initial = ui.model().theme().unwrap();
    assert!(
        ui.input("theme-picker-canvas", Input::Activate),
        "Background swatch must open the live color picker"
    );
    assert_eq!(ui.take_focus(), Some("theme-picker-saturation"));
    assert!(ui.input("theme-picker-hex", Input::Edit("#998065".into())));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x998065)
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("theme-picker-canvas"));
    assert!(ui.model().theme().unwrap() == initial);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-picker-canvas", Input::Activate));
    assert!(ui.input("theme-picker-rgb", Input::Edit("rgb(11, 32, 71)".into())));
    let preview = ui.model().theme().unwrap().window;
    assert_eq!(preview, peel::Rgb(11, 32, 71));
    assert!(ui.input("theme-picker-rgb", Input::Edit("255, 300, 11".into())));
    assert_eq!(ui.model().theme().unwrap().window, preview);
    assert!(ui.input("theme-picker-rgb", Input::Edit("11 32 71".into())));
    assert!(ui.input("theme-picker-done", Input::Activate));
    assert_eq!(ui.take_focus(), Some("theme-role-canvas"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-editor-save", Input::Activate));
    save(&mut ui);
    drop(ui);
    let after = read(&path);
    assert_eq!(after["appearance"], state["appearance"]);
    assert_eq!(after["custom_themes"]["themes"][0]["name"], "Dawn");
    assert_eq!(
        after["custom_themes"]["themes"][0]["modes"]["dark"]["canvas"],
        "#0b2047"
    );
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().theme().unwrap().window, preview);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_editor_advanced_swatch_preserves_alpha_and_rejects_stale_submissions() {
    use bruhs_models::theme::Role;
    use peel::{Control, DrawEvent};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    let action = |ui: &Session<Sidebar>, key: &str| {
        let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
            panic!("{key}")
        };
        action.clone()
    };
    let value = |ui: &Session<Sidebar>, key: &str| {
        let Control::Field { value, .. } = &ui.node(key).unwrap().control else {
            panic!("{key}")
        };
        value.clone()
    };
    let key = |key: &str| DrawEvent::Key {
        key: key.into(),
        primary: false,
        shift: false,
    };
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Lilac".into())));
    assert!(ui.input("theme-editor-advanced", Input::Activate));
    let id = Role::ALL
        .into_iter()
        .position(|r| r == Role::SidebarSelection)
        .unwrap();
    assert!(ui.input("theme-roles", Input::Open(id as u64)));
    assert!(ui.input("theme-role-value", Input::Edit("#ff000080".into())));
    let save = action(&ui, "theme-editor-save");
    assert!(ui.input("theme-picker-role", Input::Activate));
    let stale = action(&ui, "theme-picker-done");
    assert_eq!(value(&ui, "theme-picker-hex"), "#ff0000");
    assert!(ui.draw_input("theme-picker-hue", key("right")));
    assert_eq!(value(&ui, "theme-picker-hex"), "#ff0400");
    assert!(ui.draw_input("theme-picker-brightness", key("home")));
    assert_eq!(value(&ui, "theme-picker-hex"), "#000000");
    assert!(ui.dismiss_dialog());
    assert_eq!(value(&ui, "theme-role-value"), "#ff000080");
    assert!(ui.input("theme-picker-role", Input::Activate));
    ui.dispatch(stale);
    ui.dispatch(save);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-picker-rgb", Input::Edit("100, 255, 255".into())));
    assert!(ui.draw_input("theme-picker-saturation", key("end")));
    assert_eq!(value(&ui, "theme-picker-hex"), "#00ffff");
    assert!(ui.input("theme-picker-done", Input::Activate));
    assert_eq!(value(&ui, "theme-role-value"), "#00ffff80");
    assert_eq!(ui.take_focus(), Some("theme-role-value"));
    assert!(ui.dismiss_dialog());
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_editor_keeps_the_scrollbar_clear_of_advanced_colors() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 430., 540.);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-editor-advanced", Input::Activate));
    assert!(ui.input("theme-role-filter", Input::Edit("sidebar-label".into())));
    assert!(ui.input("theme-role-filter", Input::Activate));
    let viewport = ui
        .scroll_areas()
        .iter()
        .find(|s| s.key == "theme-editor-scroll")
        .unwrap()
        .viewport;
    let field = ui.node("theme-role-value").unwrap().bounds;
    assert!(
        viewport.x + viewport.width - field.x - field.width >= 12.,
        "leave the color field clear of the scrollbar"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_custom_css_applies_local_colors_and_round_trips_the_stylesheet() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["appearance"] = json!({"scheme":"dark"});
    let css = ":root.dark { --bruhs-canvas: #163925 !important; }";
    state["custom_themes"] = json!({"dark":"forest","themes":[{"bruhs-theme":1,"id":"forest","name":"Forest","modes":{"dark":{"canvas":"#fff"}},"css":css,"future":9}]});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x163925),
        "Saved custom CSS should override the dark canvas"
    );
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-theme-library", Input::Activate));
    assert!(ui.input("theme-library", Input::Open(5)));
    assert!(ui.input("theme-edit", Input::Activate));
    assert!(ui.node("settings-import-theme").is_none());
    assert!(ui.input("theme-css-toggle", Input::Activate));
    assert_eq!(ui.take_focus(), Some("theme-css"));
    let next=":root { --ink: #152235; --bruhs-canvas: var(--ink) !important; }\n[data-slot=sidebar] { background: #203330; }\n";
    assert!(ui.input("theme-css", Input::Edit(next.into())));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x152235)
    );
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-editor-save", Input::Activate));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let entry = &saved["custom_themes"]["themes"][0];
    assert_eq!(entry["css"], next);
    assert_eq!(entry["future"], 9);
    assert_eq!(entry["modes"]["dark"]["canvas"], "#fff");
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x152235)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_custom_css_validates_before_saving_and_can_be_cleared() {
    use peel::edit::Command;
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["appearance"] = json!({"scheme":"dark"});
    state["custom_themes"] = json!({"dark":"forest","themes":[{"bruhs-theme":1,"id":"forest","name":"Forest","modes":{"dark":{"canvas":"#123"}},"css":":root { --bruhs-canvas: #234 !important; }","unknown":true}]});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-theme-library", Input::Activate));
    assert!(ui.input("theme-library", Input::Open(5)));
    assert!(ui.input("theme-edit", Input::Activate));
    assert!(ui.node("settings-import-theme").is_none());
    assert!(ui.input("theme-css-toggle", Input::Activate));
    assert!(ui.input("theme-css", Input::Edit("α {".into())));
    assert_eq!(
        ui.editor_command("theme-css", 4..4, Command::Enter),
        Some(7..7)
    );
    assert_eq!(
        ui.editor_command("theme-css", 7..7, Command::ShiftTab),
        Some(5..5)
    );
    assert!(ui.input("theme-css", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("theme-css-toggle"));
    assert!(ui.input("theme-css", Input::Edit("🟩".repeat(25_001))));
    assert!(ui.input("theme-editor-save", Input::Activate));
    assert!(ui.node("theme-editor-error").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-css", Input::Edit("".into())));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x112233)
    );
    assert!(ui.input("theme-editor-save", Input::Activate));
    save(&mut ui);
    drop(ui);
    let after = read(&path);
    let file = &after["custom_themes"]["themes"][0];
    assert!(file.get("css").is_none());
    assert_eq!(file["unknown"], true);
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x112233)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_custom_css_import_cancel_and_late_file_reads_keep_the_current_draft() {
    use peel::{App, Control};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["appearance"] = json!({"scheme":"dark"});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let source = dir.path().join("single.json");
    let imported = r##"{"bruhs-theme":1,"name":"Spruce","modes":{"dark":{"canvas":"#175"}}}"##;
    fs::write(&source, imported).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Unfinished".into())));
    assert!(ui.input("settings-import-theme", Input::Activate));
    assert!(ui.input("theme-import-choose", Input::Activate));
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(vec![source.clone()])).unwrap()));
    let job = ui.take_requests().pop().unwrap();
    assert!(ui.input("theme-import-json", Input::Edit("typed".into())));
    assert!(ui.complete(job.run().unwrap()));
    let Control::Editor { value, .. } = &ui.node("theme-import-json").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "typed");
    assert!(ui.input("theme-import-save", Input::Activate));
    assert!(ui.node("theme-import-error").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("settings-import-theme"));
    let Control::Field { value, .. } = &ui.node("theme-editor-name").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Unfinished");
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("settings-import-theme", Input::Activate));
    assert!(ui.input("theme-import-choose", Input::Activate));
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(vec![source])).unwrap()));
    step(&mut ui);
    let Control::Editor { value, .. } = &ui.node("theme-import-json").unwrap().control else {
        panic!()
    };
    assert_eq!(value, imported);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-import-save", Input::Activate));
    assert_eq!(
        ui.model().theme().unwrap().window,
        peel::Rgb::from_hex(0x117755)
    );
    save(&mut ui);
    assert_eq!(read(&path)["custom_themes"]["dark"], "spruce");
}

#[cfg(target_os = "macos")]
#[test]
fn settings_custom_css_import_offers_only_valid_local_files_without_switching_on_batch() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    let color = ui.model().theme().unwrap().window;
    let first = dir.path().join("grove.json");
    fs::write(
        &first,
        r##"{"bruhs-theme":1,"name":"Spruce","modes":{"dark":{"canvas":"#175"}}}"##,
    )
    .unwrap();
    let second = dir.path().join("other.json");
    fs::write(&second,r##"{/*VS Code*/"name":"Hearth","type":"dark","colors":{"editor.background":"#123456",},}"##).unwrap();
    let huge = dir.path().join("too-big.json");
    fs::write(&huge, vec![b' '; 262145]).unwrap();
    let alias = dir.path().join("link.json");
    std::os::unix::fs::symlink(&first, &alias).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    for key in [
        "settings-add-theme",
        "settings-import-theme",
        "theme-import-choose",
    ] {
        assert!(ui.input(key, Input::Activate), "{key}");
    }
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(vec![first, second, huge, alias])).unwrap()));
    step(&mut ui);
    assert!(ui
        .node("theme-import-skipped")
        .unwrap()
        .control
        .name()
        .contains("Skipped 2"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("theme-import-save", Input::Activate));
    assert_eq!(ui.model().theme().unwrap().window, color);
    save(&mut ui);
    let saved = read(&path);
    let files = saved["custom_themes"]["themes"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["name"], "Spruce");
    assert_eq!(files[1]["name"], "Hearth");
}

#[cfg(target_os = "macos")]
#[test]
fn settings_custom_css_duplicate_reviews_guard_against_a_superseded_choice() {
    use peel::Control;
    for keep in [true, false] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = fixture(dir.path());
        let mut state = read(&path);
        state["custom_themes"] = json!({"dark":"forest","themes":[{"bruhs-theme":1,"id":"forest","name":"Forest","modes":{"dark":{"canvas":"#123"}},"future":9}]});
        fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
        let mut ui = window(dir.path(), &path).unwrap();
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-add-theme", Input::Activate));
        assert!(ui.input("settings-import-theme", Input::Activate));
        let text = r##"{"bruhs-theme":1,"id":"forest","name":"Forest","modes":{"dark":{"canvas":"#175"}}}"##;
        assert!(ui.input("theme-import-json", Input::Edit(text.into())));
        assert!(ui.input("theme-import-save", Input::Activate));
        assert_eq!(ui.take_focus(), Some("theme-import-cancel"));
        let Control::Button { action, .. } = &ui.node("theme-import-replace").unwrap().control
        else {
            panic!()
        };
        let stale = action.clone();
        assert!(ui.dismiss_dialog());
        assert!(ui.input("theme-import-save", Input::Activate));
        ui.dispatch(stale);
        assert!(ui.take_requests().is_empty());
        assert!(ui.input(
            if keep {
                "theme-import-copy"
            } else {
                "theme-import-replace"
            },
            Input::Activate
        ));
        save(&mut ui);
        let state = read(&path);
        let themes = state["custom_themes"]["themes"].as_array().unwrap();
        assert_eq!(themes.len(), if keep { 2 } else { 1 });
        assert_eq!(themes[0]["future"], 9);
        assert_eq!(
            themes[0]["modes"]["dark"]["canvas"],
            if keep { "#123" } else { "#175" }
        );
        if keep {
            assert_eq!(themes[1]["name"], "Forest (1)");
            assert_eq!(themes[1]["modes"]["dark"]["canvas"], "#175");
        }
        assert_eq!(state["custom_themes"]["dark"], "forest");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_import_pairs_light_and_dark_files_without_changing_active_theme() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    let original = ui.model().theme().unwrap().window;
    let mut variants = vec![];
    for (mode, color) in [("Dark", "#123"), ("Light", "#ffe")] {
        let p = dir.path().join(format!("Frost {mode}.json"));
        let source = json!({"bruhs-theme":1,"name":"Frost","modes":{(mode.to_lowercase()):{"canvas":color}}});
        fs::write(&p, source.to_string()).unwrap();
        variants.push(p);
    }
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    for key in [
        "settings-add-theme",
        "settings-import-theme",
        "theme-import-choose",
    ] {
        assert!(ui.input(key, Input::Activate));
    }
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.complete(prompt.finish(Ok(variants)).unwrap()));
    step(&mut ui);
    assert_eq!(
        ui.node("theme-import-names").unwrap().control.name(),
        "Frost",
        "Light and dark files must be reviewed as one theme"
    );
    assert!(ui.input("theme-import-save", Input::Activate));
    assert_eq!(ui.model().theme().unwrap().window, original);
    save(&mut ui);
    let state = read(&path);
    let themes = state["custom_themes"]["themes"].as_array().unwrap();
    assert_eq!(themes.len(), 1);
    assert_eq!(themes[0]["id"], "frost");
    assert_eq!(themes[0]["modes"]["dark"]["canvas"], "#123");
    assert_eq!(themes[0]["modes"]["light"]["canvas"], "#ffe");
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_export_reopens_custom_css_and_both_modes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    let css = ":root { --bruhs-canvas: #473 !important; }";
    let source = json!({"bruhs-theme":1,"id":"frost","name":"Frost","modes":{"dark":{"canvas":"#123"},"light":{"canvas":"#ffe"}},"css":css});
    state["custom_themes"] = json!({"themes":[source]});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-theme-library", Input::Activate));
    assert!(ui.input("theme-library", Input::Open(0)));
    assert!(ui.node("theme-export").is_none());
    assert!(ui.dismiss_dialog());
    assert!(ui.input("theme-library", Input::Open(5)));
    assert!(
        ui.input("theme-export", Input::Activate),
        "Custom themes must offer JSON export"
    );
    let picker = ui.take_file_prompt().unwrap();
    assert_eq!(picker.suggested_name.as_deref(), Some("frost.json"));
    let target = dir.path().join("frost.json");
    assert!(ui.complete(picker.finish(Ok(vec![target.clone()])).unwrap()));
    step(&mut ui);
    assert_eq!(read(&target), source);
    assert_eq!(ui.take_focus(), Some("theme-export"));
    assert_eq!(read(&path), state);
}
