use super::*;

impl Workspace {
    pub(in super::super) fn toggle_settings_dropdown(
        &mut self,
        id: impl Into<SharedString>,
        cx: &mut Context<'_, Self>,
    ) {
        let id = id.into();
        let open = if self.settings_open_dropdown() == Some(id.as_ref()) {
            None
        } else {
            Some(id.clone())
        };
        if open.is_some() && id == "settings-voice-microphone" {
            self.refresh_voice_devices(cx);
        }
        if open.is_some() && id.starts_with("settings-font-") {
            self.load_font_names(cx);
        }
        self.set_settings_open_dropdown(open);
        cx.notify();
    }

    pub(in super::super) fn select_settings_option(
        &mut self,
        id: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if id == SETTINGS_MODEL_DROPDOWN_ID {
            self.choose_settings_model(value, window, cx);
            return;
        }
        if let Some(command) = id.strip_prefix("shortcut-options-") {
            self.shortcut_menu_action(command, value, window, cx);
            return;
        }
        if id == "keybinding-new-command" {
            if let Some(draft) = &mut self.keybinding_draft {
                draft.command = Some(value.to_string());
            }
            self.set_settings_open_dropdown(None);
            cx.notify();
            return;
        }
        if self.select_generator_option(id, value, window, cx)
            || self.select_worktree_cleanup(id, value, cx)
            || self.select_model_filter(id, value, cx)
            || self.select_cleanup(id, value, cx)
            || self.select_voice_runtime(id, value, cx)
            || self.select_project_default(id, value, cx)
            || self.select_device_option(id, value, cx)
            || self.select_access_option(id, value, cx)
        {
            self.set_settings_open_dropdown(None);
            return;
        }
        match id {
            "settings-provider-picker" => self.selected_provider_id = value.to_owned(),
            "usage-hub-key-source" => self.select_hub_key_source(value),
            "settings-project-defaults-scope" => {
                if matches!(
                    self.settings_section,
                    SettingsSection::Projects | SettingsSection::ScheduledTasks
                ) && self.select_linked_project_scope(value, cx)
                {
                    return;
                }
                self.settings_search_catalog.clear();
                self.commit_writer_instructions(window, cx);
                self.commit_branch_fields(window, cx);
                self.retention_editor = None;
                self.settings_project_scope = value.to_owned();
                if self.settings_section == SettingsSection::Projects {
                    self.refresh_thread_models(cx);
                }
                if matches!(
                    self.settings_section,
                    SettingsSection::Worktrees | SettingsSection::Projects
                ) {
                    self.watch_checkout_defaults(cx);
                }
                self.provider_availability = self
                    .provider_availability
                    .as_ref()
                    .map(|p| p.for_project(value.as_ref()))
                    .map_err(Clone::clone);
                if self.settings_section == SettingsSection::Updates {
                    self.health_check = None;
                    self.health_result = None;
                    self.provider_change_error = None;
                    self.check_provider_health(cx);
                }
                self.load_branch_fields(window, cx);
                self.worktree_cleanup_status = None;
                self.settings_advanced.clear();
                if self.settings_section == SettingsSection::SourceControl {
                    self.load_delivery_preferences(cx);
                }
                self.action_editor.open = false;
                self.action_editor.art_open = false;
                self.action_editor.art_error = None;
            }
            SETTINGS_ACCESS_MODE_DROPDOWN_ID => {
                if let Ok(mode) = value.parse() {
                    self.set_permission_mode(mode, cx);
                }
            }
            settings_ui::SETTINGS_WHISPER_DROPDOWN_ID => {
                if let Some(model) = settings_ui::whisper_model_for_key(value) {
                    self.update_meeting_prefs(|prefs| prefs.whisper_model = model, cx);
                }
            }
            settings_ui::SETTINGS_TRANSCRIPTION_PROVIDER_DROPDOWN_ID => {
                if let Some(provider) = bruhs_models::TranscriptionProvider::for_key(value) {
                    self.update_meeting_prefs(|prefs| prefs.transcription.provider = provider, cx);
                }
            }
            settings_ui::SETTINGS_LIVE_WHISPER_DROPDOWN_ID => {
                if let Some(model) = settings_ui::whisper_model_for_key(value) {
                    self.update_meeting_prefs(|prefs| prefs.live_whisper_model = model, cx);
                }
            }
            thread_notifications::MODE_ID => {
                if let Some((mode, _, _)) = thread_notifications::NotificationMode::OPTIONS
                    .into_iter()
                    .find(|(_, id, _)| *id == value)
                {
                    self.thread_notifications.mode = mode;
                    self.persist(cx);
                }
            }
            "settings-response-streaming" => {
                if let Some(mode) = crate::views::chat::response_stream::Mode::parse(value) {
                    self.response_stream = mode;
                    self.stamp_run_prefs_on_threads(cx);
                    self.persist_and_notify(cx);
                }
            }
            "settings-writing-style"
            | "settings-writer-options"
            | "settings-guide-options"
            | "settings-writer-model"
            | "settings-guide-model"
            | "settings-delivery-merge"
            | "settings-delivery-templates"
            | "settings-delivery-credits" => self.save_delivery_preference(id, value, cx),
            "settings-update-track" => {
                let track = match value {
                    "stable" => updates_ui::UpdateTrack::Stable,
                    "nightly" => updates_ui::UpdateTrack::Nightly,
                    _ => return,
                };
                self.updates
                    .update(cx, |updates, cx| updates.set_track(track, cx));
                self.persist(cx);
            }
            "settings-text-generation-model" => self.choose_title_model(value, cx),
            "diagnostic-metric" | "diagnostic-range" => self.choose_diagnostic(id, value, cx),
            "background-profile" | "background-active" | "background-idle" => {
                self.set_background_option(id, value, window, cx)
            }
            "settings-thread-model-options" | "settings-fallback-model-options" => {
                self.set_native_model_option(id, value, cx)
            }
            "settings-kiro-options" | "settings-fallback-kiro-options" => {
                self.choose_kiro_default(id, value, cx)
            }
            "settings-fallback-model" => self.choose_fallback_model(value, cx),
            "settings-branch-naming" => self.choose_branch_naming(value, cx),
            "settings-settle-merged" | "settings-keep-pull" => {
                self.choose_pull_policy(id, value, cx)
            }
            "settings-project-grouping-override" => self.set_grouping_override(value, cx),
            "settings-quota-snooze" | "settings-quota-resume" => {
                self.choose_quota_preference(id, value, cx)
            }
            "settings-word-wrap" => {
                let wrap = match value {
                    "default" => None,
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => return,
                };
                self.fonts.wrap = wrap;
                self.fonts.apply(cx);
                self.diff_panel
                    .update(cx, |panel, cx| panel.set_default_wrap(wrap, cx));
                self.persist_and_notify(cx);
            }
            "settings-log-retention" | "settings-capture-retention" | "settings-fetch-interval" => {
                self.set_maintenance_choice(id, value, cx)
            }
            id if id.starts_with("settings-font-") => self.select_typeface(id, value, cx),
            "settings-browser-viewport" => {
                cx.default_global::<crate::views::browser_preferences::BrowserPreferences>()
                    .viewport
                    .select(value);
                self.refresh_viewport_fields(window, cx);
                self.persist_and_notify(cx);
                cx.refresh_windows();
            }
            "settings-browser-search-engine"
            | "settings-browser-zoom"
            | "settings-browser-appearance"
            | "settings-browser-link-target"
            | "settings-browser-recording-frame-rate" => {
                self.change_browser_preference(id, value, cx);
            }
            "settings-voice-destination" => {
                use crate::voice_capture::Destination;
                if let Some(provider) = voice_cloud::provider(value) {
                    self.open_voice_cloud(provider, window, cx);
                    self.set_settings_open_dropdown(None);
                    return;
                }
                self.voice_cloud.close(window, cx);
                self.dictation_prefs.destination = match value {
                    "off" => Destination::Off,
                    "local" => Destination::Local,
                    "compatible" => Destination::Compatible,
                    _ => return,
                };
                self.stamp_run_prefs_on_threads(cx);
                self.persist(cx);
            }
            "settings-voice-environment" => {
                self.dictation_prefs.transcription_environment =
                    (value != "local").then(|| value.to_owned());
                self.stamp_run_prefs_on_threads(cx);
                self.persist(cx);
            }
            "settings-voice-shortcut-mode" => {
                use crate::voice_capture::ShortcutMode;
                self.dictation_prefs.shortcut_mode = match value {
                    "Auto" => ShortcutMode::Auto,
                    "Hold" => ShortcutMode::Hold,
                    "Toggle" => ShortcutMode::Toggle,
                    _ => return,
                };
                self.stamp_run_prefs_on_threads(cx);
                self.persist(cx);
            }
            "settings-voice-microphone" => self.choose_voice_microphone(value, cx),
            "settings-voice-model" => {
                if let Some(model) = settings_ui::whisper_model_for_key(value) {
                    self.dictation_prefs.model = model;
                    self.stamp_run_prefs_on_threads(cx);
                    self.persist(cx);
                }
            }
            "settings-voice-language" => {
                self.dictation_prefs.language = (value != "auto").then(|| value.to_owned());
                self.stamp_run_prefs_on_threads(cx);
                self.persist(cx);
            }
            "settings-worktree-submodules" => {
                use bruhs_models::logic::run_place::WorktreeSubmodules;
                self.worktree_prefs.submodules = if value == "inherit" {
                    WorktreeSubmodules::FromProject
                } else if let Some(mode) = WorktreeSubmodules::parse_choice(value) {
                    mode
                } else {
                    return;
                };
                self.stamp_run_prefs_on_threads(cx);
                self.persist(cx);
            }
            "settings-new-thread-placement" => {
                self.choose_default_placement(value, cx);
            }
            _ => {
                self.select_role_setting(id, value, window, cx);
            }
        }
        self.set_settings_open_dropdown(None);
        cx.notify();
    }
}
