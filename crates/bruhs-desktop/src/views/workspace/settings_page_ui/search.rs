use super::*;

impl Workspace {
    pub(super) fn settings_find_available(&self, window: &Window, cx: &App) -> bool {
        self.top_layer.is_none()
            && self.settings_open_dropdown().is_none()
            && self.keybinding_recording.is_none()
            && self.keybinding_when_open.is_none()
            && self.active_modal_focus_bounds(cx).0 == self.modal_start_focus_handle
            && !self.theme_picker_has_focus(window, cx)
            && !self.accent_panel_has_focus(window, cx)
    }

    pub(super) fn focus_settings_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.settings_search_open = true;
        let field = self.settings_search.clone();
        cx.defer_in(window, move |_, window, cx| {
            field.update(cx, |input, cx| {
                input.focus(window, cx);
                input.set_selected_range(0..input.value().len(), cx);
            })
        });
        cx.notify();
    }

    pub(in super::super) fn clear_focused_settings_query(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.settings_visible()
            && self.settings_section == SettingsSection::Archived
            && self.archive_filter.focus_handle(cx).is_focused(window)
            && !self.archive_filter.read(cx).is_empty()
        {
            self.archive_filter
                .update(cx, |input, cx| input.set_value("", window, cx));
            cx.notify();
            return true;
        }
        if !self.settings_visible()
            || !self.settings_search.focus_handle(cx).is_focused(window)
            || self.settings_search.read(cx).value().is_empty()
        {
            return false;
        }
        self.settings_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.refresh_settings_search(cx);
        true
    }

    pub(in super::super) fn refresh_settings_search(&mut self, cx: &mut Context<'_, Self>) {
        let query = normalize_search(&self.settings_search.read(cx).value());
        self.settings_search_index = 0;
        self.settings_nav_scroll.set_offset(point(px(0.), px(0.)));
        self.settings_search_results.clear();
        if query.is_empty() {
            self.settings_nav_reveal.set(true);
            self.settings_search_catalog.clear();
            cx.notify();
            return;
        }
        if self.settings_search_catalog.is_empty() {
            // Snapshot available controls once per search, including conditional rows.
            for section in SettingsSection::ALL {
                self.settings_search_inventory.replace(Some(Vec::new()));
                drop(self.render_settings_section(section, SETTINGS_PAGE_CONTENT_MAX_WIDTH_PX, cx));
                let mut entries = self.settings_search_inventory.take().unwrap_or_default();
                if matches!(
                    section,
                    SettingsSection::Browser
                        | SettingsSection::Devices
                        | SettingsSection::Updates
                        | SettingsSection::Projects
                        | SettingsSection::ScheduledTasks
                        | SettingsSection::SourceControl
                        | SettingsSection::Environments
                        | SettingsSection::Worktrees
                        | SettingsSection::Access
                        | SettingsSection::Meetings
                        | SettingsSection::Maintenance
                        | SettingsSection::Labs
                        | SettingsSection::Diagnostics
                        | SettingsSection::About
                ) {
                    for hit in &mut entries {
                        let aliases = match hit.selector.as_deref() {
                            Some("desktop-settings-row-defaults-scope") => "scope environment project",
                            Some("desktop-settings-row-trusted-folders") => "folder permissions revoke saved trust linked worktrees",
                            Some("settings-diagnostic-resources") => "resource usage cpu memory ram disk read write process pid processes timeline time range",
                            Some("settings-export-traces" | "settings-export-metrics" | "settings-export-logs") => "opentelemetry otlp http export telemetry receiver endpoint url",
                            Some("labs-simlock-hosts") => "remote devices simulators emulators manage hosts",
                            Some("settings-about-mobile") => "mobile app pair phone sharing access",
                            Some("settings-about-welcome") => "setup overview onboarding",
                            Some("settings-about-command") => "terminal install CLI shell PATH",
                            Some("settings-about-report-bug") => "bug reports issue feedback",
                            Some("desktop-settings-about-source") => "github repository",
                            Some("desktop-settings-row-auto-record") => "auto record calendar meetings minimum attendees stop delay stop after the event ends grace period ask before recording prompt before starting microphone audio activity excluded events always skip",
                            Some("desktop-settings-row-transcription-provider") => "transcription provider final transcript server transcription model whisper local",
                            Some("desktop-settings-row-whisper-model") => "whisper transcription model",
                            Some("desktop-settings-row-observations") => "person observations people meeting summary",
                            Some("desktop-settings-row-subspeaker") => "distinguish multiple speakers max speakers",
                            Some("desktop-settings-row-auto-link") => "linking threshold voice match",
                            Some("desktop-settings-row-keep-awake") => "keep awake agents working idle sleep power",
                            Some("settings-row-background-pause") => "active idle power check interval locked low power mode on battery",
                            Some("settings-row-background-profile") => "background activity profile pause when power check interval active idle battery saver",
                            Some("desktop-settings-row-continue-threads") => {
                                "recovery after restarts automatically reopen desktop crash reboot machine update active work running"
                            }
                            Some("desktop-settings-row-log-retention") => "delete old rotated logs retention cleanup delete now expired files",
                            Some("desktop-settings-row-browser-captures") => "delete old browser captures retention cleanup delete now expired files",
                            Some("desktop-settings-row-log-cleanup") => "delete now expired logs browser captures cleanup",
                            Some("settings-access-phone-network") => "phone access remote network relay connect cellular same network Wi-Fi custom HTTPS proxy direct TLS",
                            Some("settings-access-connect-reset") => "reset key same network phone access pair",
                            Some("settings-remote-environments") => "add remote environment SSH connection host",
                            Some("settings-linked-shortcuts") => "shared keybindings link keybindings",
                            Some("settings-linked-projects") => "link projects",
                            Some("settings-environment-local") => "sharing access local computer",
                            Some("worktree-naming-mode") => "git worktree prefix naming rules",
                            Some("worktree-naming-instructions") => "custom instructions generated git branch naming",
                            Some("settings-worktree-location") => "worktree location storage path copy folder",
                            Some("settings-row-worktree-cleanup-mode") => "automatic inherit custom off",
                            Some("settings-row-cleanup-deleted") => "delete remove with deleted threads scratch folders",
                            Some("settings-row-cleanup-inactive") => "idle inactive days delete",
                            Some("settings-row-cleanup-settled") => "settled days delete grace period",
                            Some("settings-row-cleanup-unchanged") => "unchanged delete branch history",
                            Some("settings-row-cleanup-merged") => "merged PR delete",
                            Some("settings-row-worktree-keep-when") => "keep local changes with untracked ignored files .env node_modules",
                            Some("settings-projects-empty") => "add project",
                            Some("desktop-settings-row-project-start-folder") => "add project starting folder",
                            Some("desktop-settings-row-clone-host-folders") => "repository destination folders directory into",
                            Some("settings-project-action-add") => "add action save a command checkout worktree",
                            Some("settings-row-writing-style") => "git history conventional commits pull request PR custom instructions",
                            Some("settings-row-writer-model") => "git commit message branch names pull request PR generator",
                            Some("desktop-settings-row-pr-templates") => "repository PR template",
                            Some("desktop-settings-row-browser-engine") => {
                                "address bar custom search URL"
                            }
                            Some("desktop-settings-row-browser-link-target") => {
                                "chat documents default browser"
                            }
                            Some("desktop-settings-row-browser-viewport") => {
                                "responsive page size dimensions"
                            }
                            Some("desktop-settings-row-browser-zoom") => "page zoom",
                            Some("settings-browser-profiles") => "cookies sign-ins site data",
                            Some("desktop-settings-row-browser-recording-mouse-presses") => {
                                "show mouse presses recording"
                            }
                            Some("desktop-settings-row-browser-recording-key-presses") => {
                                "keyboard shortcuts recording"
                            }
                            Some("settings-local-simulators") => {
                                "browse devices Android iOS emulators simulators"
                            }
                            Some("settings-row-device-policy") => {
                                "device access policy sessions restarts"
                            }
                            Some("desktop-settings-row-roles") => {
                                "effort role presets models access instructions"
                            }
                            Some("settings-row-provider-health-interval") => {
                                "automatic status refresh frequency background health interval"
                            }
                            _ => continue,
                        };
                        hit.keywords = format!("{aliases} {}", hit.keywords).into();
                    }
                }
                if section == SettingsSection::Voice {
                    for hit in &mut entries {
                        match hit.selector.as_deref() {
                            Some("desktop-settings-row-voice-mic") => {
                                hit.keywords = "test microphone input device playback".into()
                            }
                            Some("desktop-settings-row-voice-test-model") => {
                                hit.keywords = "test model record sample".into()
                            }
                            Some("desktop-settings-row-dictation-shortcut-mode") => {
                                hit.keywords =
                                    "auto hold to talk tap toggle short long press release".into()
                            }
                            Some("desktop-settings-row-voice-hardware") => {
                                hit.keywords = format!("processor CPU GPU {}", hit.keywords).into()
                            }
                            _ => {}
                        }
                    }
                }
                if section == SettingsSection::Appearance {
                    for hit in &mut entries {
                        match hit.selector.as_deref() {
                            Some("desktop-settings-row-themes") => {
                                let names = theme::ThemeFamily::ALL
                                    .map(|family| {
                                        format!("{} {}", family.label(), family.picker_key())
                                    })
                                    .join(" ");
                                hit.keywords = format!("color scheme system light dark mode themes palette add theme import export duplicate edit copy remove customize create VS Code Open VSX CSS {names}").into();
                            }
                            Some("desktop-settings-row-zoom") => {
                                hit.keywords = "interface size scale".into()
                            }
                            Some("desktop-settings-row-word-wrap") => {
                                hit.keywords = "code diffs previews".into()
                            }
                            Some("desktop-settings-font-code") => {
                                hit.keywords = format!("monospace {}", hit.keywords).into();
                            }
                            Some("desktop-settings-font-interface") => {
                                hit.keywords = "labels headings controls".into();
                            }
                            Some("desktop-settings-font-prompt") => {
                                hit.keywords = "chat composer".into()
                            }
                            _ => {}
                        }
                    }
                }
                if section == SettingsSection::SourceControl {
                    // Keep both search entries while guides are off.
                    // They lead to the switch that reveals their controls.
                    entries.retain(|hit| {
                        !matches!(
                            hit.selector.as_deref(),
                            Some("settings-row-guide-model" | "settings-row-guide-instructions")
                        )
                    });
                    for (title, keywords) in [
                        (
                            "Review guide model",
                            "PR pull request guided review choose coding agent reviewer maintainer",
                        ),
                        (
                            super::super::source_writer::GUIDE_FOCUS,
                            "PR pull request checklist custom instructions for guides preferences prompt",
                        ),
                    ] {
                        entries.push(SettingsHit {
                            command: None,
                            source_title: None,
                            title: title.into(),
                            keywords: keywords.into(),
                            section,
                            selector: Some("settings-row-review-guides".into()),
                        });
                    }
                }
                self.settings_search_catalog
                    .extend(entries.into_iter().map(|mut hit| {
                        hit.section = section;
                        hit
                    }));
                self.settings_search_catalog.push(SettingsHit {
                    command: None,
                    section,
                    source_title: Some(section.label().into()),
                    title: self.ui_language().text(section.label()).into(),
                    keywords: match section {
                        SettingsSection::Notifications => {
                            "thread notifications alerts sound in-app system notifications updates questions quiet hours agent notifications".into()
                        }
                        SettingsSection::ScheduledTasks => "new task schedule prompt automatically".into(),
                        SettingsSection::Meetings => {
                            "recording transcription speakers people whisper diarize".into()
                        }
                        // Not drawn on the page, but search still finds it.
                        SettingsSection::Inbox => {
                            bruhs_models::logic::settings_search::inbox_keywords().into()
                        }
                        SettingsSection::Labs => "experiments experimental features".into(),
                        SettingsSection::Archived => "archived threads restore unarchive chats".into(),
                        SettingsSection::Backup => format!("{} restore choose file password encrypted archive keychain saved logins keys app tokens meeting audio browser sign-ins bruhsbak", section.description()).into(),
                        SettingsSection::Vault => format!("{} secret providers connected accounts password manager 1Password Bitwarden", section.description()).into(),
                        SettingsSection::Apps => format!("{} connect plugin token {}", bruhs_models::apps::APPS_DESCRIPTION, bruhs_models::apps::CONNECTORS.iter().map(|app| app.name).collect::<Vec<_>>().join(" ")).into(),
                        _ => section.description().into(),
                    },
                    selector: None,
                });
            }
        }
        let language = self.ui_language();
        let mut commands = std::collections::BTreeMap::<String, Vec<String>>::new();
        for rule in bruhs_models::logic::keybindings::default_keybindings() {
            commands.entry(rule.command).or_default();
        }
        for rule in self.settings_keybindings() {
            let shortcuts = commands.entry(rule.command.clone()).or_default();
            if !rule.key.is_empty() {
                shortcuts.push(keybindings_ui::shortcut_label(&rule.key));
                shortcuts.push(rule.key.clone());
            }
        }
        let command_hits = commands
            .into_iter()
            .map(|(command, shortcuts)| SettingsHit {
                title: keybindings_ui::command_label(&command).into(),
                source_title: None,
                keywords: format!("{command} {}", shortcuts.join(" ")).into(),
                section: SettingsSection::Keyboard,
                command: Some(command),
                selector: None,
            });
        let mut matches: Vec<_> = self
            .settings_search_catalog
            .iter()
            .cloned()
            .chain(command_hits)
            .filter_map(|hit| {
                hit.rank(&query, language.text(hit.section.label()))
                    .map(|rank| (rank, hit))
            })
            .collect();
        matches.sort_by_key(|(rank, hit)| (hit.command.is_some(), *rank));
        self.settings_search_results = matches.into_iter().map(|(_, hit)| hit).collect();
        cx.notify();
    }

    pub(in super::super) fn expand_settings_row(&mut self, id: &str) {
        match id {
            "voice-row-local-models"
            | "voice-row-streaming"
            | "desktop-settings-row-voice-silence"
            | "desktop-settings-row-voice-hardware"
            | "desktop-settings-row-voice-unload"
            | "desktop-settings-row-voice-test-model"
            | "settings-row-voice-environment" => {
                self.settings_advanced.insert("voice-transcription-options");
            }
            "settings-voice-shared-dictionary"
            | "settings-voice-project-dictionary"
            | "settings-voice-project-device"
            | "settings-voice-dictionary" => {
                self.settings_advanced.insert("voice-dictionaries");
            }
            "desktop-settings-row-voice-fillers"
            | "voice-row-clean-transcripts"
            | "voice-row-cleanup-style"
            | "voice-row-cleanup-prompt"
            | "voice-row-cleanup-model"
            | "voice-row-correction-cue" => {
                self.settings_advanced.insert("voice-cleanup");
            }
            "desktop-settings-font-interface"
            | "desktop-settings-separate-fonts"
            | "desktop-settings-font-prompt"
            | "desktop-settings-font-code"
            | "desktop-settings-font-terminal"
            | "desktop-settings-row-font-smoothing" => {
                self.settings_advanced.insert("appearance-advanced-fonts");
            }
            id if matches!(
                id,
                "settings-row-provider-health-interval" | "settings-row-text-generators"
            ) || id.starts_with("generator-row-") =>
            {
                self.settings_advanced.insert("provider-health-advanced");
            }
            "desktop-settings-row-pr-templates" | "settings-row-writer-model" => {
                self.settings_advanced.insert("source-writer-advanced");
            }
            "background-active" | "background-idle" => {
                self.settings_advanced.insert("background-advanced");
            }
            "settings-access-connect-reset"
            | "settings-access-hold-webhooks"
            | "settings-access-preview-tunnel"
            | "settings-access-managed-relay"
            | "settings-access-tailscale" => {
                self.settings_advanced.insert("access-advanced");
            }
            "desktop-settings-row-worktree-submodules" => {
                self.settings_advanced.insert("worktree-creation-advanced");
            }
            "settings-row-cleanup-settled"
            | "settings-row-cleanup-unchanged"
            | "settings-row-worktree-keep-when" => {
                self.settings_advanced.insert("worktree-cleanup-advanced");
            }
            _ => {}
        }
    }

    pub(in super::super) fn reveal_settings_row(
        &mut self,
        selector: SharedString,
        cx: &Context<'_, Self>,
    ) {
        if let Some(id) = selector.strip_prefix("settings-health-") {
            self.selected_provider_id = id.to_owned();
        }
        if self.settings_section == SettingsSection::Projects
            && (selector.starts_with("settings-group-name-")
                || selector.starts_with("linked-checkout-"))
        {
            self.settings_advanced.insert("project-checkout-groups");
        }
        self.settings_search_anchor = Some(SettingsReveal {
            selector,
            pending: Rc::new(std::cell::Cell::new(true)),
            scroll: self.settings_scroll.clone(),
            workspace: cx.entity_id(),
        });
    }

    pub(in super::super) fn open_settings_hit(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.settings_search.read(cx).value().trim().is_empty() {
            return;
        }
        let Some(hit) = self.settings_search_results.get(index).cloned() else {
            return;
        };
        self.set_settings_section(hit.section, cx);
        if let Some(command) = hit.command {
            let assigned = self
                .settings_keybindings()
                .iter()
                .any(|rule| rule.command == command);
            self.keybinding_filter.update(cx, |input, cx| {
                input.set_value(keybindings_ui::command_label(&command), window, cx)
            });
            if !assigned {
                self.open_new_binding_for(Some(command), window, cx);
            }
        }
        if let Some(id) = hit.selector {
            self.expand_settings_row(&id);
            self.reveal_settings_row(id, cx);
        }
        self.settings_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.focus_modal_dialog(window, cx);
        cx.notify();
    }
}
