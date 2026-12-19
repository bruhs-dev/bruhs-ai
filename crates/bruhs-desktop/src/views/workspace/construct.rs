use super::*;

impl Workspace {
    pub(super) fn from_loaded_state(
        (mut persisted, persistence_error, disk_version): (
            Option<PersistedWorkspaceState>,
            Option<String>,
            DiskVersion,
        ),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        #[cfg(test)] restore_records: fn(Option<&mut PersistedWorkspaceState>) -> RestoredRecords,
        #[cfg(test)] restore_threads: ThreadRestorer,
    ) -> Self {
        let untrusted_workspace_state = disk_version == DiskVersion::Untrusted;
        let favorite_models = persisted
            .as_ref()
            .map(|s| s.favorite_models.clone())
            .unwrap_or_default();
        let explicit_model = persisted
            .as_ref()
            .is_some_and(|state| state.current_model.is_some());
        let current_model = persisted
            .as_ref()
            .and_then(|state| state.current_model.clone())
            .unwrap_or_else(|| "sonnet".to_owned());
        let permission_mode = initial_permission_mode_from_persisted(persisted.as_ref());
        // A missing file is a new workspace with no plan to recover.
        let day_plan_loaded = persisted.is_some() || persistence_error.is_none();
        let saved_records_loaded = day_plan_loaded;
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.on_app_quit(|this, cx| this.flush_on_quit(cx)));
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reconcile_usage_on_focus(cx);
            } else {
                this.release_voice_shortcut(cx);
            }
        }));
        let workspace_for_appearance = cx.weak_entity();
        subscriptions.push(window.observe_window_appearance(move |window, cx| {
            let _ = workspace_for_appearance.update(cx, |this, cx| {
                if this.theme_preview_active {
                    this.preview_theme_draft(window, cx);
                } else if this.appearance.scheme == appearance::ColorScheme::System {
                    this.apply_device_appearance(window, cx);
                }
            });
        }));
        let appearance = persisted
            .as_ref()
            .and_then(|state| state.appearance)
            .unwrap_or_default()
            .normalized();
        let system_language = language::Language::system();
        let search_placeholder = system_language.text("Search");
        let settings_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(search_placeholder));
        subscriptions.push(cx.subscribe_in(
            &settings_search,
            window,
            |this: &mut Self, field, event: &InputEvent, window, cx| match event {
                InputEvent::Focus if !this.settings_search_open => {
                    this.settings_search_open = true;
                    cx.notify();
                }
                InputEvent::Blur
                    if this.settings_search_open && field.read(cx).value().trim().is_empty() =>
                {
                    this.settings_search_open = false;
                    cx.notify();
                }
                InputEvent::Change => this.refresh_settings_search(cx),
                InputEvent::PressEnter { .. } => {
                    this.open_settings_hit(this.settings_search_index, window, cx)
                }
                _ => {}
            },
        ));
        let command_input = Self::new_command_input(window, cx, &mut subscriptions);
        let import_input = Self::new_import_input(window, cx, &mut subscriptions);
        let record_picker = record_picker_ui::RecordPickerUi::new(window, cx, &mut subscriptions);
        let capture_input = Self::new_capture_input(window, cx, &mut subscriptions);
        let knowledge_ui::KnowledgeInputs {
            knowledge_title_input,
            knowledge_body_input,
            knowledge_tags_input,
            clip_title_input,
            clip_url_input,
            clip_source_name_input,
            clip_author_input,
            clip_published_input,
            clip_tags_input,
            clip_excerpt_input,
        } = Self::new_knowledge_inputs(window, cx, &mut subscriptions);
        let knowledge = knowledge_ui::KnowledgeState::new(window, cx, &mut subscriptions);
        let inbox_ui::InboxInputs {
            inbox_search_input,
            inbox_sender_input,
            inbox_address_input,
            inbox_subject_input,
            inbox_body_input,
            inbox_reply_input,
        } = Self::new_inbox_inputs(window, cx, &mut subscriptions);
        // Build the connection pool and load system certificates once per workspace.
        // Clones still read the current owner token on every request.
        let server = meetings_client();
        let connected_inbox =
            cx.new(|cx| connected_inbox::ConnectedInbox::new(server.clone(), window, cx));
        subscriptions.push(cx.subscribe_in(
            &connected_inbox,
            window,
            |this: &mut Self, _, event, window, cx| {
                match event {
                    connected_inbox::InboxEvent::ShowImports => this.inbox_mail_visible = false,
                    connected_inbox::InboxEvent::OpenConnections => {
                        this.open_settings(&OpenSettings, window, cx);
                        this.set_settings_section(SettingsSection::Inbox, cx);
                    }
                }
                cx.notify();
            },
        ));
        let scheduling_ui::SchedulingInputs {
            scheduling_link_title_input,
            scheduling_link_duration_input,
        } = Self::new_scheduling_inputs(window, cx, &mut subscriptions);
        let calendar_page = Self::new_calendar_page_state(window, cx, &mut subscriptions);
        let life_ui::LifeInputs {
            life_health,
            life_finance,
            life_csv_input,
        } = Self::new_life_inputs(window, cx, &mut subscriptions);
        let TaskFormInputs {
            task_create_title_input,
            task_create_description_input,
            task_create_due_input,
            task_detail_title_input,
            task_detail_description_input,
            task_detail_due_input,
            task_detail_cycle_input,
            task_detail_waiting_input,
        } = Self::new_task_form_inputs(window, cx, &mut subscriptions);
        let EventFormInputs {
            event_create_title_input,
            event_create_start_input,
            event_create_end_input,
            event_create_notes_input,
        } = Self::new_event_form_inputs(window, cx, &mut subscriptions);
        let sidebar_search =
            Self::new_sidebar_search(system_language, window, cx, &mut subscriptions);
        let browser_prefs = persisted
            .as_ref()
            .and_then(|p| p.browser_preferences.clone())
            .unwrap_or_default();
        let browser_search_url_input =
            Self::new_browser_settings(browser_prefs, window, cx, &mut subscriptions);
        let viewport_fields = Self::new_viewport_fields(window, cx, &mut subscriptions);
        let health_interval = persisted.as_ref().map_or(300, |p| p.health_interval);
        let health_interval = if health_interval == 0 {
            0
        } else {
            health_interval.clamp(30, 86400)
        };
        let health_interval_input =
            Self::new_health_interval(health_interval, window, cx, &mut subscriptions);
        let branch_naming = persisted
            .as_ref()
            .map(|p| p.branch_naming.clone())
            .unwrap_or_default();
        let voice_cleanup_fields = voice_cleanup::Fields::new(
            &persisted
                .as_ref()
                .and_then(|state| state.dictation_prefs.as_ref())
                .map(|p| p.cleanup.clone())
                .unwrap_or_default(),
            window,
            cx,
            &mut subscriptions,
        );
        let voice_cloud = voice_cloud::Editor::new(window, cx, &mut subscriptions);
        let voice_models = voice_models::Browser::new(window, cx, &mut subscriptions);
        let voice_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Model ID from your server")
                .default_value(
                    persisted
                        .as_ref()
                        .and_then(|state| state.dictation_prefs.as_ref())
                        .map(|p| p.remote_model.clone())
                        .unwrap_or_default(),
                )
        });
        subscriptions.push(cx.subscribe_in(
            &voice_model_input,
            window,
            |this: &mut Self, field, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = field.read(cx).value().to_string();
                    if this.dictation_prefs.remote_model != value {
                        this.dictation_prefs.remote_model = value;
                        this.stamp_run_prefs_on_threads(cx);
                        this.persist_and_notify(cx);
                    }
                }
            },
        ));
        let (branch_prefix_input, branch_instructions_input) =
            Self::new_branch_fields(&branch_naming, window, cx, &mut subscriptions);
        let project_start_folder_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("~/").default_value(
                persisted
                    .as_ref()
                    .and_then(|p| p.project_start_folder.clone())
                    .unwrap_or_default(),
            )
        });
        subscriptions.push(cx.subscribe(
            &project_start_folder_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.persist(cx);
                }
            },
        ));
        let project_picker_search =
            project_picker_ui::ProjectPickerSearch::new(window, cx, &mut subscriptions);
        let project_picker_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Enter a project folder path"));
        subscriptions.push(cx.subscribe(
            &project_picker_path_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && this.project_picker_visible() {
                    this.project_picker_path_changed(cx);
                }
            },
        ));
        let project_picker = cx.weak_entity();
        subscriptions.push(cx.intercept_keystrokes(move |event, window, cx| {
            if window.has_active_prompt()
                || !matches!(
                    event.keystroke.key.as_str(),
                    "up" | "down" | "enter" | "tab" | "backspace"
                )
            {
                return;
            }
            if let Some(workspace) = project_picker.upgrade() {
                if workspace.read(cx).project_picker_visible() {
                    workspace.update(cx, |this, cx| {
                        this.project_picker_keystroke(&event.keystroke, window, cx);
                    });
                }
            }
        }));
        let keybindings = keybindings_ui::rules_from_saved(
            persisted
                .as_ref()
                .map(|state| state.keybindings.clone())
                .unwrap_or_default(),
            persisted
                .as_ref()
                .map_or(0, |state| state.keybinding_schema),
        );
        let archive_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter by thread or project"));
        subscriptions.push(redraw_on_edit(&archive_filter, window, cx));
        let keybinding_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search shortcuts"));
        subscriptions.push(redraw_on_edit(&keybinding_filter, window, cx));
        let (keybinding_key_input, keybinding_when_input) =
            keybindings_ui::new_keybinding_inputs(&keybindings, window, cx, &mut subscriptions);
        let (modal_start_focus_handle, modal_end_focus_handle) = Self::new_modal_focus_handles(cx);
        let Panels {
            tasks_panel,
            diff_panel,
            terminal_panel,
            terminal_drawer_height,
            terminal_split_state,
            right_panel_width,
            right_panel_split_state,
            preview_panel,
        } = Self::new_panels(persisted.as_ref(), window, cx, &mut subscriptions);
        if let Some(prefs) = persisted.as_ref().and_then(|state| state.diff_preferences) {
            diff_panel.update(cx, |panel, cx| panel.set_preferences(prefs, cx));
        }
        let meetings_hub = Self::new_meetings_hub(
            server.clone(),
            persisted.as_ref(),
            window,
            cx,
            &mut subscriptions,
        );
        let meetings_ui::PeopleInputs {
            relationship_company_input,
            relationship_role_input,
            relationship_email_input,
            relationship_phone_input,
            relationship_location_input,
            relationship_notes_input,
            relationship_item_input,
            search_query_input,
            person_rename_input,
            speaker_rename_input,
            meeting_folder_input,
            people_page,
        } = Self::new_people_inputs(window, cx, &mut subscriptions);
        let stepper_prefs = meetings_hub.read(cx).prefs.clone();
        let settings_stepper_inputs =
            Self::new_settings_stepper_inputs(&stepper_prefs, window, cx, &mut subscriptions);
        let settings_transcription_model_input =
            Self::new_transcription_model_input(&stepper_prefs, window, cx, &mut subscriptions);
        let (date_picker_hour_input, date_picker_minute_input) =
            Self::new_date_picker_inputs(window, cx, &mut subscriptions);
        // Subscribe before taking the initial per-chat task snapshots.
        let running_tasks = Self::watch_running_tasks(cx);
        #[cfg(not(test))]
        let (threads, active_thread_id) = Self::restore_threads(
            persisted.as_mut(),
            &current_model,
            permission_mode,
            window,
            cx,
        );
        #[cfg(test)]
        let (threads, active_thread_id) = restore_threads(
            persisted.as_mut(),
            &current_model,
            permission_mode,
            window,
            cx,
        );
        #[cfg(not(test))]
        let records = RestoredRecords::take_from_persisted(persisted.as_mut());
        #[cfg(test)]
        let records = restore_records(persisted.as_mut());
        let RestoredRecords {
            projects,
            work_items,
            calendar_events,
            captures,
            knowledge_documents,
            source_clips,
            inbox_conversations,
            meeting_notes,
            meeting_folders,
            relationships,
            scheduling_preferences,
            life_context,
            automation_state,
            active_project,
            recent_projects,
        } = records;
        Self::restore_contact_people(&captures, &meetings_hub, cx);

        let selected_work_item_id = initial_selected_work_item_after_start(
            persisted
                .as_ref()
                .and_then(|state| state.selected_work_item_id.clone()),
        );
        if let Some(item_id) = &selected_work_item_id {
            if let Some(item) = work_items.iter().find(|item| item.id == *item_id) {
                set_task_detail_inputs(
                    [
                        &task_detail_title_input,
                        &task_detail_description_input,
                        &task_detail_due_input,
                        &task_detail_cycle_input,
                        &task_detail_waiting_input,
                    ],
                    item,
                    window,
                    cx,
                );
            }
        }

        cx.defer_in(window, |this, _, cx| {
            this.dispatch_saved_scratch(this.pending_scratch_cleanups.clone(), cx);
            this.watch_checkout_cleanup(cx);
            this.drive_background_automations(cx);
        });
        cx.defer_in(window, |this, _, cx| this.refresh_branch_pull(cx));
        let run_choice = persisted
            .as_ref()
            .filter(|s| !s.run_choice.is_empty())
            .map(|s| WorkspaceChoice::parse(&s.run_choice));
        let claude_effort = persisted.as_ref().and_then(|state| {
            state
                .claude_effort
                .as_deref()
                .and_then(bruhs_models::logic::run_place::claude_effort)
                .map(str::to_string)
        });
        let previous_worktree = persisted
            .as_ref()
            .and_then(|state| state.previous_worktree.clone());
        let follow_up_steer = persisted
            .as_ref()
            .and_then(|state| state.follow_up.as_deref())
            == Some("steer");
        let claude_autocompact = persisted
            .as_ref()
            .and_then(|state| autocompact_flag(state.claude_autocompact.as_deref()));
        let idle_summary = persistence::saved_idle_summary(persisted.as_ref());
        let thread_hops = persisted
            .as_ref()
            .and_then(|state| state.thread_hops)
            .filter(|hops| bruhs_models::thread_link::HOP_CHOICES.contains(hops))
            .unwrap_or(bruhs_models::thread_link::MAX_HOPS);
        let roles = persisted
            .as_ref()
            .and_then(|state| state.roles.clone())
            .unwrap_or_default()
            .sanitized();
        let task_models = persisted
            .as_ref()
            .and_then(|state| state.task_models.clone())
            .unwrap_or_default()
            .sanitized();
        crate::server_client::set_summary_model(task_models.summary.clone());
        let meeting_suggestions = meetings_ui::suggestions::MeetingSuggestionsUi::new(
            persisted
                .as_ref()
                .and_then(|state| state.meeting_suggestions.clone())
                .unwrap_or_default(),
        );
        let role_inputs = Self::new_role_inputs(window, cx, &mut subscriptions);
        let base_branch = String::new();
        let reopen_view = persisted
            .as_ref()
            .and_then(|state| state.active_view.clone());
        let vault_settings = {
            let settings =
                cx.new(|cx| vault_settings::VaultSettings::new(server.clone(), window, cx));
            let sources = settings.read(cx).secret_sources();
            cx.observe(&sources, |_, _, cx| cx.notify()).detach();
            settings
        };
        let apps_settings = cx.new(|cx| {
            let mut apps = apps_settings::AppsSettings::new(server.clone(), window, cx);
            apps.show_calendar(meetings_hub.clone(), cx);
            apps
        });
        let inbox_settings =
            cx.new(|cx| apps_settings::InboxSettings::new(apps_settings.clone(), cx));
        let mut workspace = Self {
            workflow_window: window.window_handle(),
            automation_pending: false,
            sidebar_visible: initial_sidebar_visible_after_start(
                persisted.as_ref().and_then(|state| state.sidebar_visible),
            ),
            compact_sidebar_open: false,
            tasks_panel_visible: false,
            diff_panel_visible: false,
            preview_panel_visible: false,
            file_surface: false,
            open_file: None,
            file_preview: DesktopFilePreview::Empty,
            file_generation: 0,
            files_panel_visible: false,
            database_panel: None,
            project_tool: panels_ui::ProjectTool::Files,
            api_client_panel: None,
            files_dir: String::new(),
            files_root: None,
            files_entries: Vec::new(),
            files_error: None,
            files_loading: false,
            files_generation: 0,
            pull_panel_visible: false,
            branch_pull: None,
            known_thread_pulls: persisted
                .as_ref()
                .map(|p| p.known_thread_pulls.clone())
                .unwrap_or_default(),
            pull_preferences: persisted
                .as_ref()
                .map(|p| p.pull_preferences)
                .unwrap_or_default(),
            pull_check_times: Default::default(),
            pull_lifecycle_task: None,
            linked_pull: None,
            opened_pull_key: None,
            pull_generation: 0,
            side_terminal_visible: false,
            panel_launcher_visible: false,
            last_panel_surface: RightPanelSurface::Launcher,
            panel_tools: Vec::new(),
            panel_tool_menu_open: false,
            editor_id: persisted
                .as_ref()
                .and_then(|state| {
                    state
                        .editor_id
                        .as_ref()
                        .or(state.thread_folder_opener.as_ref())
                })
                .filter(|id| crate::editors::target_by_id(id).is_some())
                .cloned(),
            overlay: None,
            top_layer: None,
            selected_meeting_note_id: None,
            meeting_notes_page: 0,
            note_editor: None,
            capture_kind: CaptureKind::Task,
            capture_edit_id: None,
            capture_error: None,
            captures,
            knowledge_documents,
            source_clips,
            inbox_conversations,
            meeting_notes,
            meeting_folders,
            meetings_view: meetings_sidebar_ui::MeetingsView::default(),
            renaming_meeting_folder: None,
            relationships,
            scheduling_preferences,
            life_context,
            selected_search_record: None,
            search_record_focus: cx.focus_handle().tab_stop(false),
            automation_state,
            reactive_automations: {
                let panel = cx.new(|cx| {
                    crate::views::reactive_automations::ReactiveAutomations::with_client(
                        server.clone(),
                        cx,
                    )
                });
                subscriptions.push(cx.observe(&panel, |this, _, cx| {
                    if this
                        .details
                        .open_for_active_thread(this.active_thread_id.as_deref())
                        || (this.settings_visible()
                            && matches!(
                                this.settings_section,
                                SettingsSection::Notifications | SettingsSection::ScheduledTasks
                            ))
                    {
                        cx.notify();
                    }
                }));
                subscriptions.push(cx.subscribe(
                    &panel,
                    |this,
                     _,
                     event: &crate::views::reactive_automations::ReactiveProjectOpened,
                     cx| {
                        let project = DesktopProjectLocation {
                            path: event.path.clone(),
                            name: event
                                .path
                                .rsplit('/')
                                .next()
                                .unwrap_or("Project")
                                .to_string(),
                        };
                        this.active_project = Some(project.clone());
                        this.remember_project(project, cx);
                        this.persist_and_notify(cx);
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &panel,
                    window,
                    |this,
                     _,
                     event: &crate::views::reactive_automations::ReactiveBruhCreated,
                     window,
                     cx| {
                        this.open_created_bruh(event.agent_id.clone(), window, cx)
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &panel,
                    window,
                    |this,
                     _,
                     event: &crate::views::reactive_automations::ReactiveRoomDone,
                     window,
                     cx| {
                        this.room_dialog_done(event.open.clone(), window, cx)
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &panel,
                    window,
                    |this,
                     _,
                     _: &crate::views::reactive_automations::ReactiveOpenAutomations,
                     window,
                     cx| {
                        this.activate_sidebar_view(AppView::Automations, window, cx)
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &panel,
                    window,
                    |this,
                     _,
                     event: &crate::views::reactive_automations::ReactiveOpenRoomSettings,
                     window,
                     cx| {
                        this.open_room_dialog(Some(event.room_id.clone()), window, cx)
                    },
                ));
                subscriptions.push(cx.subscribe(
                    &panel,
                    |this,
                     _,
                     activity: &crate::views::reactive_automations::DesktopTaskActivity,
                     cx| {
                        this.read_scheduled_replies(activity, cx);
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &panel,
                    window,
                    |this,
                     _,
                     event: &crate::views::reactive_automations::TaskThreadLocation,
                     window,
                     cx| {
                        if this
                            .desktop_task_links
                            .contains_key(event.thread_id.as_str())
                            && this
                                .threads
                                .iter()
                                .any(|thread| thread.id == event.thread_id.as_str())
                        {
                            this.select_thread_by_id(event.thread_id.as_str(), cx);
                            return;
                        }
                        this.activate_sidebar_view(
                            AppView::Bruh {
                                agent_id: event.agent_id.clone(),
                            },
                            window,
                            cx,
                        );
                        this.task_thread_view = Some(event.clone());
                        this.persist_and_notify(cx);
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &panel,
                    window,
                    |this, _, event, window, cx| {
                        this.task_thread_deletion(event, window, cx);
                    },
                ));
                // A crew change can end a held `message_bruh` call.
                subscriptions.push(cx.subscribe(
                    &panel,
                    |this, _, _: &crate::views::reactive_automations::ReactiveCrewChanged, cx| {
                        this.check_bruh_waits(cx)
                    },
                ));
                subscriptions.push(cx.subscribe(
                    &panel,
                    |this, _, event: &crate::views::reactive_automations::ReactivePreview, cx| {
                        let now = EpochMs::now().as_millis();
                        let id = this.automation_state.create_reactive_workflow(
                            &event.title,
                            event.operations.clone(),
                            &event.run_id,
                            now,
                        );
                        if this.automation_state.preview(&id, now).is_none() {
                            this.automation_error = Some(
                                "This draft could not be previewed. No records were changed."
                                    .into(),
                            );
                        }
                        this.show_dry_run(id);
                        this.persist_and_notify(cx);
                    },
                ));
                panel
            },
            palette_mode: PaletteMode::Commands,
            automation_error: None,
            reviewed_workflow_id: None,
            mcp_bridge: mcp_bridge::WorkspaceBridge::default(),
            automations_scroll: ScrollHandle::new(),
            calendar_timegrid_scroll: ScrollHandle::new(),
            calendar_timegrid_autoscroll: std::cell::Cell::new(true),
            calendar_month_row_px: 0.0,
            dry_run_workflow_id: None,
            workflow_disclosures: HashSet::new(),
            dismissed_workflow_notice: None,
            workflow_notice_open_focus: cx.focus_handle().tab_stop(true),
            inbox_back_focus: cx.focus_handle().tab_stop(true),
            inbox_row_focus: RefCell::new(std::collections::HashMap::new()),
            inbox_row_geometry: Rc::new(Cell::new(None)),
            inbox_message_geometry: Rc::default(),
            inbox_return_row: None,
            mobile: mobile::MobileUi::new(window, cx),
            local_servers: Vec::new(),
            local_servers_loading: false,
            local_servers_generation: 0,
            thread_origins: persisted
                .as_ref()
                .map(|p| p.thread_origins.clone())
                .unwrap_or_default(),
            details: {
                let mut details = thread_details::DetailsUi::new(cx);
                if let Some(state) = &persisted {
                    details
                        .folder_opener
                        .clone_from(&state.thread_folder_opener);
                    details
                        .preferred_scripts
                        .clone_from(&state.thread_preferred_scripts);
                    details
                        .hidden_inline
                        .clone_from(&state.hidden_inline_thread_details);
                }
                details
            },
            settings_section: SettingsSection::Notifications,
            license_browser: None,
            license_trigger: cx.focus_handle(),
            license_forward: false,
            vault_settings,
            apps_settings,
            inbox_settings,
            backup_settings: cx.new(|cx| backup_settings::BackupSettings::new(server, window, cx)),
            updates: {
                let updates = cx.new(|cx| {
                    updates_ui::DesktopUpdates::new(
                        persisted
                            .as_ref()
                            .and_then(|s| s.update_track)
                            .unwrap_or_else(|| {
                                updates_ui::UpdateTrack::for_installed(env!(
                                    "BRUHS_RELEASE_VERSION"
                                ))
                            }),
                        cx,
                    )
                });
                cx.subscribe(&updates, Self::combined_update_event).detach();
                let mut registry_revision = 0;
                cx.observe(&updates, move |ws, u, cx| {
                    let revision = u.read(cx).registry_revision;
                    if revision != registry_revision {
                        registry_revision = revision;
                        ws.health_check = None;
                        ws.check_provider_health(cx);
                    }
                    cx.notify();
                })
                .detach();
                updates
            },
            settings_search,
            thread_catalog: if cfg!(test) {
                Arc::new(WriterCatalog::saved_model_metadata())
            } else {
                Default::default()
            },
            thread_catalog_load: None,
            default_options: persisted
                .as_ref()
                .map(|s| s.default_options.clone())
                .unwrap_or_default(),
            fallback_options: persisted
                .as_ref()
                .map(|s| s.fallback_options.clone())
                .unwrap_or_default(),
            settings_search_results: Vec::new(),
            settings_search_catalog: Vec::new(),
            settings_search_index: 0,
            settings_search_open: false,
            settings_nav_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            settings_nav_scroll: ScrollHandle::new(),
            settings_nav_reveal: Default::default(),
            settings_search_inventory: RefCell::default(),
            settings_search_anchor: None,
            settings_scroll: ScrollHandle::new(),
            settings_slider_bounds: (0..settings_ui::SettingsSlider::COUNT)
                .map(|_| Rc::new(std::cell::Cell::new(None)))
                .collect(),
            settings_slider_drag: None,
            settings_stepper_inputs,
            settings_transcription_model_input,
            date_picker: None,
            date_picker_hour_input,
            date_picker_minute_input,
            active_view: initial_active_view_after_start(
                persisted
                    .as_ref()
                    .and_then(|state| state.active_view.clone()),
            ),
            command_selected_index: 0,
            command_scroll: ScrollHandle::new(),
            save_status: persistence_error.map_or(SaveStatus::Saved, SaveStatus::RecoveryRequired),
            persistence_error: None,
            #[cfg(test)]
            persistence_test_path: None,
            #[cfg(test)]
            persist_requests: 0,
            day_plan_proposal: None,
            day_plan_undo: persisted
                .as_ref()
                .and_then(|state| state.day_plan_undo.clone()),
            day_plan_error: None,
            work_item_handoff: work_item_handoff_ui::HandoffUi::default(),
            day_plan_saving: false,
            day_plan_reading: false,
            day_plan_loaded,
            #[cfg(any(test, feature = "visual-reference"))]
            day_plan_test_now: None,
            persistence: Arc::new(PersistenceCoordinator {
                write_lock: Mutex::new(disk_version),
                ..Default::default()
            }),
            save_queue: save_queue::SaveQueue::default(),
            retired_question_files: BTreeSet::new(),
            unread_thread_ids: HashSet::new(),
            sidebar_search,
            sidebar_project_filter: persisted
                .as_ref()
                .map_or_else(Vec::new, |state| state.sidebar_project_filter.clone()),
            sidebar_project_menu: None,
            sidebar_project_filter_focus: cx.focus_handle(),
            sidebar_rename: None,
            sidebar_viewport: RefCell::new(sidebar_ui::SidebarViewport::new(cx)),
            sidebar_drag: None,
            sidebar_settled_open: persisted
                .as_ref()
                .and_then(|state| state.sidebar_settled_open)
                .unwrap_or(false),
            sidebar_working_open: persisted
                .as_ref()
                .and_then(|state| state.sidebar_working_open)
                .unwrap_or(false),
            sidebar_snoozed_open: persisted
                .as_ref()
                .and_then(|state| state.sidebar_snoozed_open)
                .unwrap_or(false),
            crew_notice_expanded: false,
            thread_notifications: persisted
                .as_ref()
                .and_then(|state| state.thread_notifications)
                .unwrap_or_default(),
            voice_press: None,
            labs_sidebar: persisted
                .as_ref()
                .map(|s| s.labs_sidebar.clone())
                .unwrap_or_default(),
            labs_flags: persisted
                .as_ref()
                .map(|s| s.labs_flags.clone())
                .unwrap_or_default(),
            access_preferences: persisted
                .as_ref()
                .map(|s| s.access_preferences.clone())
                .unwrap_or_default(),
            environment_sharing: persisted
                .as_ref()
                .map(|s| s.environment_sharing.clone())
                .unwrap_or_default(),
            device_preferences: persisted
                .as_ref()
                .map(|s| s.device_preferences.clone())
                .unwrap_or_default(),
            simlock_label_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Host label (e.g. Mac Studio)")),
            simlock_origin_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("https://gateway.example.ts.net:4700")
            }),
            sidebar_working_section: persisted
                .as_ref()
                .and_then(|state| state.sidebar_working_section)
                .unwrap_or(true),
            title_instructions: persisted
                .as_ref()
                .and_then(|state| state.title_instructions.clone())
                .unwrap_or_default(),
            title_instructions_by_project: persisted
                .as_ref()
                .map(|state| state.title_instructions_by_project.clone())
                .unwrap_or_default(),
            keybindings,
            keybinding_index: 0,
            keymap_file: keybinding_file::KeymapFile::new(),
            linked_projects: linked_keybindings::LinkedProjects::restore(
                persisted.as_ref().map(|s| &s.project_links),
            ),
            linked_keybindings: linked_keybindings::LinkedKeybindings::restore(
                persisted.as_ref().map(|s| &s.shortcut_links),
            ),
            keybinding_edit_open: false,
            keybinding_draft: None,
            keybinding_when_open: None,
            keybinding_recording: None,
            keybinding_record_focus: cx.focus_handle().tab_stop(true),
            keybinding_add_focus: cx.focus_handle().tab_stop(true),
            keybinding_condition_focus: cx.focus_handle().tab_stop(true),
            keybinding_filter,
            keybinding_key_input,
            keybinding_when_input,
            keybinding_installed: keybindings_ui::startup_bindings(),
            crew_row_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            crew_new_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            crew_scroll: ScrollHandle::new(),
            thread_menu_id: None,
            thread_menu_page: sidebar_ui::ThreadMenuPage::Actions,
            thread_menu_items: (0..sidebar_ui::THREAD_MENU_MAX_ITEMS)
                .map(|_| cx.focus_handle().tab_index(0).tab_stop(true))
                .collect(),
            sidebar_apps_open: false,
            sidebar_apps_trigger_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            sidebar_apps_items: (0..sidebar_ui::SIDEBAR_APPS_ITEM_COUNT)
                .map(|_| cx.focus_handle().tab_index(0).tab_stop(true))
                .collect(),
            snooze_inputs: snooze_ui::SnoozeInputs::new(window, cx),
            record_picker,
            booking: booking_ui::BookingUi::new(window, cx),
            sidebar_undo: None,
            sidebar_undo_generation: 0,
            archive_filter,
            archived_threads: persisted
                .as_mut()
                .map(|state| std::mem::take(&mut state.archived_threads))
                .unwrap_or_default()
                .into_iter()
                .map(|record| archive::ArchivedThread::Stored(Box::new(record)))
                .collect(),
            threads,
            active_thread_id,
            current_model,
            explicit_model,
            favorite_models,
            saved_prompts: persisted
                .as_mut()
                .map(|state| std::mem::take(&mut state.saved_prompts))
                .unwrap_or_default(),
            permission_mode,
            run_choice,
            claude_effort,
            follow_up_steer,
            dictation_prefs: persisted
                .as_ref()
                .and_then(|state| state.dictation_prefs.clone())
                .unwrap_or_default(),
            voice_dictionary_editor: voice_dictionary::DictionaryEditor::new(window, cx),
            voice_model_input,
            voice_cleanup_fields,
            voice_models,
            voice_cloud,
            voice_devices: None,
            worktree_prefs: match persisted.as_ref() {
                Some(state) => state.worktree_prefs.unwrap_or_default(),
                None => bruhs_models::logic::run_place::WorktreePreferences {
                    submodules: bruhs_models::logic::run_place::WorktreeSubmodules::FromProject,
                    ..Default::default()
                },
            },
            voice_device_generation: 0,
            voice_testing: false,
            microphone_test: Default::default(),
            voice_runtime: Default::default(),
            voice_test_result: None,
            fonts: persisted
                .as_ref()
                .and_then(|s| s.fonts.clone())
                .unwrap_or_default(),
            available_fonts: Vec::new(),
            snapshots: persisted
                .as_ref()
                .and_then(|s| s.snapshots)
                .unwrap_or_default(),
            picking_window: false,
            capture_binding: Default::default(),
            environments: environments::Environments::new(window, cx),
            diagnostics: Default::default(),
            local_tools: Default::default(),
            trusted_folders: Default::default(),
            command_launcher: None,
            command_launcher_busy: false,
            telemetry: telemetry::Editor::new(window, cx),
            delivery_preferences: Default::default(),
            theme_import_notice: None,
            theme_navigation: Default::default(),
            theme_preview_active: false,
            custom_themes: persisted
                .as_ref()
                .and_then(|state| state.custom_themes.clone())
                .unwrap_or_default(),
            appearance,
            system_language,
            chat_width: persisted
                .as_ref()
                .and_then(|state| state.chat_width)
                .unwrap_or_default(),
            last_reader_title: None,
            screen_reader: persisted
                .as_ref()
                .and_then(|p| p.screen_reader)
                .unwrap_or_default(),
            composer_rich_text: persisted
                .as_ref()
                .and_then(|p| p.composer_rich_text)
                .unwrap_or(true),
            slash_skills: persisted
                .as_ref()
                .and_then(|p| p.slash_skills)
                .unwrap_or(true),
            tool_visibility: persisted
                .as_ref()
                .map(|p| p.tool_visibility)
                .unwrap_or_default(),
            send_shortcut: persisted
                .as_ref()
                .and_then(|p| {
                    SendShortcut::OPTIONS
                        .into_iter()
                        .find(|(_, id)| Some(*id) == p.send_shortcut.as_deref())
                        .map(|(mode, _)| mode)
                })
                .unwrap_or_default(),
            claude_autocompact,
            idle_summary,
            thread_hops,
            thread_waits: Vec::new(),
            bruh_waits: thread_link_ui::BruhWaits::default(),
            roles,
            task_models,
            meeting_suggestions,
            role_selected: None,
            role_inputs,
            page_history: PageHistory::new(),
            previous_worktree,
            base_branch,
            task_view_mode: persisted
                .as_ref()
                .and_then(|state| state.task_view_mode)
                .unwrap_or(DesktopTaskViewMode::List),
            library_pages: Default::default(),
            projects,
            task_view: tasks_sidebar_ui::TaskView::All,
            selected_project_id: initial_selected_project_after_start(
                persisted
                    .as_ref()
                    .and_then(|state| state.selected_project_id.clone()),
            ),
            work_items,
            selected_work_item_id,
            task_create_project_id: None,
            task_create_status: DesktopWorkItemStatus::Backlog,
            task_create_priority: DesktopPriority::None,
            task_create_error: None,
            task_detail_menu_open: None,
            calendar_mode: initial_calendar_mode_after_start(
                persisted.as_ref().and_then(|state| state.calendar_mode),
            ),
            calendar_anchor: initial_calendar_anchor_after_start(
                persisted
                    .as_ref()
                    .and_then(|state| state.calendar_anchor.as_deref()),
                today_date(),
            ),
            calendar_events,
            #[cfg(test)]
            calendar_legacy_preparation: std::cell::Cell::new(false),
            selected_calendar_event_id: initial_selected_calendar_event_after_start(
                persisted
                    .as_ref()
                    .and_then(|state| state.selected_calendar_event_id.clone()),
            ),
            event_create_all_day: false,
            event_dialog_provider: None,
            event_create_color: "persimmon".to_string(),
            event_create_error: None,
            timegrid_drag: None,
            active_project,
            recent_projects,
            browser_search_url_input,
            viewport_fields,
            #[cfg(target_os = "macos")]
            browser_profile_editor: browser_settings::ProfileEditor::new(window, cx),
            project_start_folder_input,
            branch_naming,
            branch_prefix_input,
            branch_instructions_input,
            branch_editor_scope: String::new(),
            branch_prefix_edited: false,
            branch_instructions_edited: false,
            generators: text_generators::GeneratorSettings::new(cx),
            acp_models: crate::views::acp_models::load().unwrap_or_default(),
            provider_availability:
                bruhs_core::agent_extensions::availability::ProviderAvailability::load()
                    .map_err(|err| err.to_string()),
            provider_change_error: None,
            provider_sign_in_pending: HashSet::new(),
            provider_sign_in_notice: std::collections::HashMap::new(),
            usage_hubs: usage_hubs::UsageHubs::new(cx),
            provider_editor: None,
            selected_provider_id: "claude".into(),
            provider_add_focus: cx.focus_handle(),
            provider_change_pending: false,
            provider_override_source: String::new(),
            settings_dropdown_trigger: None,
            first_override_project: cx.focus_handle(),
            checkout_defaults: Default::default(),
            checkout_defaults_watch: None,
            health_interval,
            health_interval_input,
            health_result: None,
            health_timer: None,
            health_check: None,
            retention_editor: None,
            worktree_retention: persisted
                .as_ref()
                .map(|s| s.worktree_retention)
                .unwrap_or_default(),
            #[cfg(target_os = "macos")]
            worktree_reuse: Default::default(),
            worktree_location: None,
            location_error: None,
            location_busy: false,
            worktree_cleanup_status: None,
            settings_advanced: Default::default(),
            cleanup_keep_when: persisted
                .as_ref()
                .map(|state| state.cleanup_keep_when)
                .unwrap_or_default(),
            pending_scratch_cleanups: persisted
                .as_mut()
                .map(|s| std::mem::take(&mut s.pending_scratch_cleanups))
                .unwrap_or_default(),
            pending_worktree_cleanups: persisted
                .as_mut()
                .map(|s| std::mem::take(&mut s.pending_worktree_cleanups))
                .unwrap_or_default(),
            dispatched_scratch_cleanups: Default::default(),
            cleanup_deleted_worktrees: persisted
                .as_ref()
                .is_some_and(|s| s.cleanup_deleted_worktrees),
            maintenance: maintenance::Maintenance::new(persisted.as_ref().map_or_else(
                maintenance::MaintenancePreferences::for_new_install,
                |state| state.maintenance.clone().unwrap_or_default(),
            )),
            idle_settle_days: persisted
                .as_ref()
                .map_or(3, |state| state.idle_settle_days.unwrap_or(1))
                .min(365),
            clone_host_folders: persisted.as_ref().is_some_and(|p| p.clone_host_folders),
            clone_editor: clone_project::CloneEditor::new(window, cx),
            snooze_options: persisted.as_ref().and_then(|s| s.snooze_options.clone()),
            quota_prefs: persisted
                .as_ref()
                .and_then(|s| s.quota_prefs)
                .unwrap_or_default(),
            desktop_task_cursors: persisted
                .as_ref()
                .map(|p| p.desktop_task_cursors.clone())
                .unwrap_or_default(),
            reading_desktop_tasks: Default::default(),
            desktop_task_links: persisted
                .as_ref()
                .map(|p| p.desktop_task_links.clone())
                .unwrap_or_default(),
            quota_timers: BTreeMap::new(),
            foreign_runs: BTreeMap::new(),
            quota_recoveries: persisted
                .as_mut()
                .map(|s| std::mem::take(&mut s.quota_recoveries))
                .unwrap_or_default(),
            quota_dispatching: BTreeMap::new(),
            default_kiro: persisted
                .as_ref()
                .map(|p| p.default_kiro.clone())
                .unwrap_or_default(),
            fallback_kiro: persisted
                .as_ref()
                .map(|p| p.fallback_kiro.clone())
                .unwrap_or_default(),
            fallback_model: persisted.as_ref().and_then(|p| p.fallback_model.clone()),
            provider_resets: persisted
                .as_ref()
                .map(|p| p.provider_resets.clone())
                .unwrap_or_default(),
            capacity_task: None,
            project_identities: Default::default(),
            prompt_link_resolution: None,
            prompt_link_choice: None,
            expanded_project_groups: Default::default(),
            removal: Default::default(),
            project_names: Default::default(),
            project_list: persisted
                .as_ref()
                .map(|s| s.project_list.clone())
                .unwrap_or_default(),
            title_requests: persisted
                .as_mut()
                .map(|p| std::mem::take(&mut p.title_requests))
                .unwrap_or_default(),
            title_request_serial: 0,
            task_thread_view: persisted.as_ref().and_then(|p| p.task_thread_view.clone()),
            text_generation_model: persisted
                .as_ref()
                .and_then(|s| s.text_generation_model.clone()),
            response_stream: persisted
                .as_ref()
                .and_then(|s| s.response_stream)
                .unwrap_or_default(),
            idle_action_runs: None,
            action_editor: project_actions::ActionEditor::new(window, cx),
            project_actions: persisted
                .as_ref()
                .map(|s| s.project_actions.clone())
                .unwrap_or_default(),
            project_defaults: persisted
                .as_ref()
                .map(|state| state.project_defaults.clone())
                .unwrap_or_default(),
            settings_project_scope: String::new(),
            discovered_project_marks: RefCell::new(BTreeMap::new()),
            project_picker_search,
            project_picker_path_input,
            project_picker_request_path: None,
            project_picker_highlight: None,
            project_picker_show_sources: false,
            project_picker_loading: false,
            project_picker_selecting: false,
            project_picker_current_path: String::new(),
            project_picker_current_name: String::new(),
            project_picker_parent_path: None,
            project_picker_dirs: Vec::new(),
            project_picker_error: None,
            project_picker_start_warning: None,
            project_picker_task: None,
            project_picker_native_task: None,
            project_picker_scroll: ScrollHandle::new(),
            workspace_focus_handle: cx.focus_handle().tab_stop(false),
            area_focus: workspace_focus::AreaFocus::new(window, cx),
            #[cfg(target_os = "macos")]
            last_embedded_shell_focus: None,
            palette_return_focus: None,
            palette_back: None,
            palette_back_focus: cx.focus_handle().tab_stop(true),
            modal_start_focus_handle,
            blur_scrim: BlurScrimHandle::default(),
            modal_end_focus_handle,
            modal_focus: modal_ui::ModalFocus::new(cx),
            modal_scroll: ScrollHandle::new(),
            import_picker: import_ui::ImportPicker::default(),
            import_input,
            move_in: move_in_ui::MoveInPicker::default(),
            command_input,
            capture_input,
            capture_cancel_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            capture_submit_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            knowledge_title_input,
            knowledge_body_input,
            knowledge_tags_input,
            clip_title_input,
            clip_url_input,
            clip_source_name_input,
            clip_author_input,
            clip_published_input,
            clip_tags_input,
            clip_excerpt_input,
            knowledge,
            clip_create_visible: false,
            saved_records_loaded,
            inbox_import_visible: false,
            inbox_import_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            inbox_import_returns_focus: false,
            inbox_mail_visible: false,
            connected_inbox,
            inbox_page: 0,
            inbox_filter: bruhs_models::InboxFilter::Inbox,
            inbox_account: None,
            inbox_search_input,
            inbox_directory: RefCell::new(None),
            inbox_directory_stale: Cell::new(false),
            inbox_snooze_wake: None,
            inbox_person_menu_open: false,
            inbox_filter_menu_open: false,
            page_bar: RefCell::new(None),
            page_width_css: Cell::new(f32::MAX),
            sidebar_docked_now: Cell::new(false),
            detail_actions_open: false,
            meeting_folder_menu_open: false,
            calendar_mode_menu_open: false,
            task_view_mode_menu_open: false,
            life_section_menu_open: false,
            search_app_filter: None,
            people_filter: library_sidebar_ui::PeopleFilter::All,
            automation_anchors: library_sidebar_ui::SectionAnchors::default(),
            inbox_import_source: InboxSource::Email,
            inbox_sender_input,
            inbox_address_input,
            inbox_subject_input,
            inbox_body_input,
            inbox_import_tried: false,
            inbox_reply_input,
            inbox_reply_for: None,
            relationship_company_input,
            relationship_role_input,
            relationship_email_input,
            relationship_phone_input,
            relationship_location_input,
            relationship_notes_input,
            relationship_item_input,
            relationship_item_kind: RelationshipItemKind::Interaction,
            scheduling_visible: false,
            calendar_rail_hidden: persisted
                .as_ref()
                .is_some_and(|state| state.calendar_rail_hidden),
            calendar_page,
            scheduling_error: None,
            scheduling_scroll: ScrollHandle::new(),
            scheduling_link_title_input,
            scheduling_link_duration_input,
            scheduling_selected_task_id: None,
            life_tab: DesktopLifeTab::Finance,
            life_notice: None,
            life_health,
            life_finance,
            life_csv_input,
            task_create_title_input,
            task_create_description_input,
            task_create_due_input,
            task_detail_title_input,
            task_detail_description_input,
            task_detail_due_input,
            task_detail_cycle_input,
            task_detail_waiting_input,
            event_create_title_input,
            event_create_start_input,
            event_create_end_input,
            event_create_notes_input,
            tasks_panel,
            diff_panel,
            meetings_hub,
            meeting_dock: None,
            meeting_transcript_view: RefCell::new(None),
            live_transcript_view: RefCell::new(None),
            #[cfg(test)]
            transcript_rendered_rows: std::cell::Cell::new(0),
            search_query_input,
            universal_search_index: RefCell::new(None),
            search_selected: 0,
            person_rename_input,
            speaker_rename_input,
            meeting_folder_input,
            renaming_person_id: None,
            expanded_person_id: None,
            merge: None,
            people_page,
            editing_speaker: None,
            live_chunk: None,
            speaker_menu: None,
            smoke_thread_id: None,
            smoke_previous_active_id: None,
            terminal_panel,
            preview_panel,
            terminal_drawer_open: false,
            workbench_panel: None,
            whiteboard_panel: None,
            whiteboard_panels: std::collections::BTreeMap::new(),
            whiteboard_bar: None,
            terminal_drawer_height,
            right_panel_width,
            sidebar_motion: Default::default(),
            right_panel_motion: Default::default(),
            right_panel_split_state,
            terminal_split_state,
            zoom: crate::zoom::restore(persisted.as_ref().and_then(|state| state.zoom)),
            _running_tasks: running_tasks,
            _subscriptions: subscriptions,
        };
        workspace.sync_credential_sections(window, cx);
        workspace.diff_panel.update(cx, |panel, cx| {
            panel.set_default_wrap(workspace.fonts.wrap, cx)
        });
        workspace.restore_project_list(cx);
        workspace.refresh_project_identities(cx);
        workspace.schedule_project_refresh(cx);
        workspace.start_pull_lifecycle(cx);
        workspace.monitor_provider_capacity(cx);
        workspace.refresh_thread_models(cx);
        workspace.monitor_power(cx);
        workspace.schedule_health_checks(cx);
        workspace.schedule_log_cleanup(cx);
        workspace.reveal_selected_task_page();
        workspace.stamp_run_prefs_on_threads(cx);
        if untrusted_workspace_state {
            workspace.quota_recoveries.clear();
        } else {
            workspace.restore_quota_recoveries(cx);
            if let Some(state) = persisted.as_mut() {
                workspace.restore_interrupted_runs(std::mem::take(&mut state.interrupted_runs), cx);
            }
        }
        workspace.resume_title_requests(cx);
        if !untrusted_workspace_state && workspace.custom_themes.migrated() {
            workspace.write_migrated_themes_back_once_through_the_atomic_writer(cx);
        }
        #[cfg(debug_assertions)]
        if let (Some(prompt), Some(thread)) = (
            crate::views::chat::desktop_smoke_prompt(),
            workspace.active_thread(),
        ) {
            thread
                .chat
                .update(cx, |chat, cx| chat.submit_prompt(prompt, cx));
        }
        // Return to the view the app closed on, as the web does from its URL.
        if let Some(view) = reopen_view {
            cx.defer_in(window, move |this, window, cx| {
                this.reopen_view_after_start(view, window, cx);
            });
        }
        workspace.sync_keybindings(cx);
        workspace.load_generators(cx);
        workspace.refresh_keymap_file(cx);
        #[cfg(not(test))]
        workspace.watch_project_names(cx);
        workspace.apply_device_appearance(window, cx);
        workspace.apply_zoom(window, cx);
        workspace.refresh_linked_projects(false, cx);
        // With nothing focused, gpui dispatches keys from the window root,
        // past every workspace action: Tab and the shortcuts would do
        // nothing until a click. Start in the workspace, as a web page
        // starts with the document focused.
        cx.defer_in(window, |this, window, cx| {
            if window.focused(cx).is_none() {
                this.workspace_focus_handle.focus(window, cx);
            }
        });
        workspace.start_meeting_suggestions(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(IDLE_POLL).await;
            if this
                .update(cx, |this, cx| {
                    this.summarize_if_warm_due(cx);
                    if matches!(this.active_view, AppView::Calendar) {
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        #[cfg(all(unix, not(test)))]
        if !untrusted_workspace_state {
            workspace.restore_bridge(cx);
        }
        workspace.show_update_receipt(cx);
        workspace
    }
}
