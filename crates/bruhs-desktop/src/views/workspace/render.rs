use super::*;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let prompt_open = window.has_active_prompt();
        self.reconcile_linked_task_editor(window, cx);
        self.reconcile_linked_thread(window, cx);
        self.reconcile_linked_project_thread(window, cx);
        self.reconcile_linked_delivery_dialog(window, cx);
        self.restore_theme_preview(window, cx);
        if self.settings_visible() && self.settings_section == SettingsSection::SourceControl {
            self.sync_writer_editor(window, cx);
        }
        if self.settings_visible()
            && self.settings_section == SettingsSection::Worktrees
            && self.branch_editor_scope != self.settings_project_scope
        {
            self.commit_branch_fields(window, cx);
            self.load_branch_fields(window, cx);
        }
        #[cfg(target_os = "macos")]
        {
            let focused = window.focused(cx);
            if self.last_embedded_shell_focus != focused {
                crate::views::preview_panel::focus_native_shell(window);
                self.last_embedded_shell_focus = focused;
            }
        }
        let title = (self.screen_reader.window_title && self.active_view == AppView::Chat)
            .then(|| {
                self.active_thread()
                    .map(|thread| thread.chat.read(cx).reader_title())
            })
            .flatten();
        if self.last_reader_title != title {
            window.set_window_title(title.as_deref().unwrap_or(crate::DESKTOP_WINDOW_TITLE));
            self.last_reader_title = title;
        }
        self.sync_api_client_visibility(window, cx);
        self.sync_mobile_offer();
        // As on the web, a dry run belongs to Agent workflows: once another
        // page shows, a dry run still waiting is reviewed in its own card.
        if self.active_view != AppView::Automations {
            self.dry_run_workflow_id = None;
        }
        // The web mounts its time grid afresh whenever it appears.
        if self.active_view != AppView::Calendar || self.calendar_mode == DesktopCalendarMode::Month
        {
            self.calendar_timegrid_autoscroll.set(true);
        }
        if !self.settings_visible() || self.settings_section != SettingsSection::Vault {
            let sources = self.vault_settings.read(cx).secret_sources();
            if sources.read(cx).needs_reset() {
                sources.update(cx, |view, _| view.leave_settings());
            }
        }
        if !self.settings_visible() && self.vault_settings.read(cx).holds_visit(cx) {
            self.vault_settings
                .update(cx, |view, cx| view.left(window, cx));
        }
        if !self.settings_visible() && self.apps_settings.read(cx).holds_visit(cx) {
            self.apps_settings
                .update(cx, |view, cx| view.left(window, cx));
        }
        if !self.settings_visible() && self.backup_settings.read(cx).holds_text(cx) {
            self.backup_settings
                .update(cx, |view, cx| view.clear_fields(window, cx));
        }
        for thread in &self.threads {
            let visible = self.active_view == AppView::Chat
                && self.active_thread_id.as_deref() == Some(thread.id.as_str());
            thread.chat.update(cx, |chat, cx| {
                let details_open = visible && self.thread_details_visible(&thread.id);
                if chat.details_open != details_open {
                    chat.details_open = details_open;
                    cx.notify();
                }
                chat.set_rich_response_shown(visible && !self.overlay_open() && !prompt_open, cx);
                if !visible {
                    chat.cancel_dictation(cx);
                }
            });
            if !visible && thread.chat.read(cx).has_private_input() {
                thread.chat.update(cx, |chat, _| chat.clear_private_input());
            }
        }
        self.page_history.visit(&page_key(&self.active_view));
        self.forget_left_people_return();
        self.sync_thread_catalog(cx);
        self.sync_create_bruh(cx);
        self.sync_room_dialog(cx);
        self.sync_bruh_page(cx);
        self.schedule_modal_first_control(window, cx);
        self.restore_theme_dialog_focus(window, cx);
        // A removed modal's input still owns its FocusHandle. Restore focus
        // before it leaves the dispatch tree, or global shortcuts go nowhere.
        if !self.overlay_open() {
            let previous_focus = self.palette_return_focus.take();
            if self.modal_start_focus_handle.contains_focused(window, cx) {
                let return_focus = previous_focus
                    .filter(|(view, _)| *view == self.active_view)
                    .map_or_else(|| self.workspace_focus_handle.clone(), |(_, focus)| focus);
                return_focus.focus(window, cx);
            }
        }
        let sidebar_drawer = Self::sidebar_drawer_layout(window);
        let right_panel_drawer = Self::right_panel_drawer_layout(window);
        // The thread menu draws with its card and lives while focus is in
        // it. When its card goes (the sidebar hid, a fold closed, a filter
        // changed) or focus left it (a shortcut opened another surface), it
        // closes, so its backdrop cannot swallow the next click.
        let menu_focused = self.thread_menu_has_focus(window);
        if self.thread_menu_id.is_some()
            && (!menu_focused || !self.thread_menu_card_shown(sidebar_drawer, cx))
        {
            self.thread_menu_id = None;
        }
        // A focused item that no longer draws strands the keyboard: GPUI
        // would dispatch from the window root, past every workspace action.
        if self.thread_menu_id.is_none() && menu_focused {
            cx.defer_in(window, |this, window, cx| {
                if this.thread_menu_id.is_none() && this.thread_menu_has_focus(window) {
                    this.workspace_focus_handle.focus(window, cx);
                }
            });
        }
        let sidebar_shown = if sidebar_drawer {
            self.compact_sidebar_open
        } else {
            self.sidebar_visible
        };
        let apps_menu_focused = self.sidebar_apps_menu_has_focus(window);
        if !sidebar_shown {
            self.sidebar_apps_open = false;
        }
        if !self.sidebar_apps_open && apps_menu_focused {
            cx.defer_in(window, |this, window, cx| {
                if !this.sidebar_apps_open && this.sidebar_apps_menu_has_focus(window) {
                    this.workspace_focus_handle.focus(window, cx);
                }
            });
        }
        // Keep the palette's scrim uniform even when it covers another dialog.
        self.blur_scrim.set_suppressed(
            self.command_bar_visible() || self.project_picker_visible() || self.has_palette_back(),
        );
        // Retain filters while the same dialog is open. On close, remove them
        // from the native layers so the Metal-backed workspace stays crisp.
        if self.top_layer.is_none()
            && matches!(self.overlay, None | Some(Overlay::UpdateConfirm { .. }))
        {
            self.blur_scrim.hide();
        }
        let terminal_mode = if self.active_view == AppView::Terminal {
            TerminalPanelMode::Page
        } else if self.side_terminal_visible {
            TerminalPanelMode::Side
        } else {
            TerminalPanelMode::Drawer
        };
        self.terminal_panel
            .update(cx, |panel, _| panel.set_mode(terminal_mode));
        self.sync_terminal_context(cx);
        // The preview's native view sits above everything gpui draws, so it
        // only shows while its surface is on screen with nothing over it.
        let preview_shown = self.preview_panel_visible
            && self.active_view == AppView::Chat
            && !self.overlay_open()
            && !prompt_open;
        self.preview_panel
            .update(cx, |panel, _| panel.set_shown(preview_shown));
        if self.active_view == AppView::Workbench && self.workbench_panel.is_none() {
            let panel = cx.new(|cx| crate::views::workbench::WorkbenchPanel::new(window, cx));
            // Verification's "Use draft" fills the composer, as on the web.
            self._subscriptions.push(cx.subscribe_in(
                &panel,
                window,
                |this, _panel, event: &crate::views::workbench::WorkbenchEvent, window, cx| {
                    let crate::views::workbench::WorkbenchEvent::DictationDraft(text) = event;
                    this.receive_dictation_draft(text, window, cx);
                },
            ));
            self.workbench_panel = Some(panel);
        }
        if self.active_view == AppView::Workbench {
            if let Some(panel) = self.workbench_panel.as_ref() {
                let handoff = self.work_item_handoff.open.take();
                let project = self
                    .selected_project_id
                    .as_deref()
                    .and_then(|id| self.project_list.project_path(id));
                panel.update(cx, |panel, cx| {
                    panel.follow_project(project, handoff.as_ref(), window, cx)
                });
            }
        }
        self.schedule_inbox_snooze_wake(cx);
        if let AppView::Whiteboards { board_id } = self.active_view.clone() {
            let project = self.whiteboard_project(cx);
            let panel = self.whiteboard_library(project, window, cx);
            if self
                .whiteboard_panel
                .as_ref()
                .is_none_or(|current| current.entity_id() != panel.entity_id())
            {
                if let Some(id) = board_id {
                    panel.update(cx, |panel, cx| panel.open(id, window, cx));
                }
            }
            self.whiteboard_panel = Some(panel);
        }
        for panel in self.whiteboard_panels.values() {
            let shown = !prompt_open
                && matches!(self.active_view, AppView::Whiteboards { .. })
                && self
                    .whiteboard_panel
                    .as_ref()
                    .is_some_and(|active| active.entity_id() == panel.entity_id());
            panel.update(cx, |panel, _| panel.set_shown(shown));
        }
        let workbench_shown =
            self.active_view == AppView::Workbench && !self.overlay_open() && !prompt_open;
        if let Some(panel) = self.workbench_panel.as_ref() {
            panel.update(cx, |panel, cx| panel.set_shown(workbench_shown, cx));
        }
        self.modal_focus.update_sidebar_bounds.set(None);
        let booking = matches!(self.active_view, AppView::Booking { .. });
        let sidebar_docked = !sidebar_drawer && self.sidebar_visible && !booking;
        let sidebar_drawer_open = sidebar_drawer && self.compact_sidebar_open && !booking;
        let chat_panel_open = self.right_panel_open() && self.active_view == AppView::Chat;
        let right_drawer_width = (bruhs_ui::zoom::css_px(window.viewport_size().width)
            * RIGHT_PANEL_DRAWER_MAX_WINDOW_SHARE)
            .min(RIGHT_PANEL_DRAWER_WIDTH_PX);
        let now = std::time::Instant::now();
        let duration = if crate::motion::reduce_motion(cx) {
            0
        } else {
            self.appearance.panel_duration_ms
        };
        let sidebar_fraction = self.sidebar_motion.sample(
            sidebar_docked || sidebar_drawer_open,
            now,
            if booking { 0 } else { duration },
        );
        let docked_sidebar_width = if sidebar_drawer {
            gpui::px(0.0)
        } else {
            px(WORKSPACE_SIDE_PANEL_WIDTH_PX * sidebar_fraction)
        };
        let panel_fraction = self.right_panel_motion.sample(
            chat_panel_open,
            now,
            if self.active_view == AppView::Chat {
                duration
            } else {
                0
            },
        );
        if self.sidebar_motion.running() || self.right_panel_motion.running() {
            window.request_animation_frame();
        }
        let body = div()
            .id("workspace-body")
            .role(Role::Main)
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_row()
            // Like web, the booking page is a page of its own.
            .when(
                !sidebar_drawer && (sidebar_docked || sidebar_fraction > 0.0),
                |el| {
                    el.child(
                        div()
                            .w(docked_sidebar_width)
                            .min_w(px(WORKSPACE_SIDE_PANEL_MIN_WIDTH_PX * sidebar_fraction))
                            .overflow_hidden()
                            .h_full()
                            .flex_shrink_0()
                            .child(self.render_sidebar(docked_sidebar_width, window, cx)),
                    )
                },
            )
            .child({
                // The page first: its header goes up into the navigation bar.
                self.page_bar.borrow_mut().take();
                self.sidebar_docked_now.set(sidebar_docked);
                self.page_width_css.set(
                    bruhs_ui::zoom::css_px(window.viewport_size().width)
                        - if sidebar_drawer {
                            0.0
                        } else {
                            WORKSPACE_SIDE_PANEL_WIDTH_PX * sidebar_fraction
                        },
                );
                let main_surface = self.render_main_surface(window, cx);
                let workspace_nav = (!booking).then(|| {
                    self.render_workspace_navigation(
                        sidebar_drawer,
                        docked_sidebar_width,
                        window,
                        cx,
                    )
                });
                let main_column = div()
                    .track_focus(self.area_focus.handle(workspace_focus::Area::Content))
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .children(workspace_nav)
                    // Under the navigation, above the page, as the web places
                    // its notices: never under the macOS window buttons.
                    .when_some(self.render_save_status(cx), |el, status| el.child(status))
                    .when_some(self.persistence_error.clone(), |el, error| {
                        el.child(self.render_persistence_error(error, cx))
                    })
                    .when_some(self.render_workflow_status(cx), |el, status| {
                        el.child(status)
                    })
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(main_surface)
                            // Notices float over the view (no layout shift).
                            .when(!self.settings_has_notice(cx), |el| {
                                el.children(self.render_hub_notice(window, cx))
                            }),
                    );
                if !right_panel_drawer && (chat_panel_open || panel_fraction > 0.0) {
                    // Web: the panel's left edge drags and the width is
                    // remembered, clamped, and gives way to the chat's 360px
                    // minimum. A window resize never changes the remembered
                    // width, so the panel holds it unless its edge is dragged.
                    let viewport_width = bruhs_ui::zoom::css_px(window.viewport_size().width);
                    let sidebar_width = if sidebar_docked {
                        WORKSPACE_SIDE_PANEL_WIDTH_PX
                    } else {
                        0.0
                    };
                    let width = docked_right_panel_width(
                        self.right_panel_width,
                        viewport_width,
                        sidebar_width,
                    );
                    let (min_width, max_width) =
                        if self.right_panel_split_state.read(cx).is_resizing() {
                            docked_right_panel_range(viewport_width, sidebar_width)
                        } else {
                            (width * panel_fraction, width * panel_fraction)
                        };
                    div()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .min_h_0()
                        .child(
                            h_resizable("chat-panel-split")
                                .with_handle_appearance(
                                    bruhs_ui::resize_handle::handle_appearance(),
                                )
                                .with_state(&self.right_panel_split_state)
                                .child(resizable_panel().child(main_column))
                                .child(
                                    resizable_panel()
                                        .size(px(width*panel_fraction))
                                        .size_range(px(min_width)..px(max_width))
                                        .child(self.render_right_panel(cx)),
                                ),
                        )
                        .into_any_element()
                } else {
                    main_column.into_any_element()
                }
            })
            .children(self.render_live_meeting_pill(cx))
            .children(self.render_auto_record_prompt(cx))
            .when(
                sidebar_drawer && (sidebar_drawer_open || sidebar_fraction > 0.0),
                |el| {
                    el.child(
                        div()
                            .id("compact-sidebar-backdrop")
                            .debug_selector(|| "desktop-compact-sidebar-backdrop".to_string())
                            .absolute()
                            .size_full()
                            .bg(theme::longan_950()
                                .opacity(DRAWER_SCRIM_OPACITY * sidebar_fraction))
                            .occlude()
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                cx.stop_propagation();
                                this.compact_sidebar_open = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("compact-sidebar-drawer")
                            .debug_selector(|| "desktop-compact-sidebar-drawer".to_string())
                            .role(Role::Complementary)
                            .aria_label("Threads")
                            .absolute()
                            .left(px(-WORKSPACE_SIDE_PANEL_WIDTH_PX * (1.0 - sidebar_fraction)))
                            .top_0()
                            .w(px(WORKSPACE_SIDE_PANEL_WIDTH_PX))
                            .max_w_full()
                            .h_full()
                            .occlude()
                            .child(self.render_sidebar(
                                px(WORKSPACE_SIDE_PANEL_WIDTH_PX).min(window.viewport_size().width),
                                window,
                                cx,
                            )),
                    )
                },
            )
            .when(
                right_panel_drawer && (chat_panel_open || panel_fraction > 0.0),
                |el| {
                    el.child(
                        div()
                            .id("compact-right-panel-backdrop")
                            .debug_selector(|| "desktop-compact-right-panel-backdrop".to_string())
                            .absolute()
                            .size_full()
                            .bg(theme::longan_950().opacity(DRAWER_SCRIM_OPACITY * panel_fraction))
                            .occlude()
                            .on_click(cx.listener(|this, _event, window, cx| {
                                cx.stop_propagation();
                                this.close_panel(&ClosePanel, window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("compact-tasks-panel")
                            .debug_selector(|| "desktop-compact-tasks-panel".to_string())
                            .role(Role::Complementary)
                            .aria_label("Right panel")
                            .absolute()
                            .right(px(-right_drawer_width * (1.0 - panel_fraction)))
                            .top_0()
                            .w(px(right_drawer_width))
                            .h_full()
                            .occlude()
                            .child(self.render_right_panel(cx)),
                    )
                },
            );

        div()
            .key_context("Workspace")
            .capture_key_down(cx.listener(Self::cancel_sidebar_drag_on_escape))
            .capture_key_up(cx.listener(|this, event, _, cx| {
                this.voice_shortcut_key_up(event, cx);
            }))
            .on_modifiers_changed(cx.listener(|this, event, _, cx| {
                this.voice_shortcut_modifiers(event, cx);
            }))
            .text_size(px(theme::APP_INPUT_TEXT_SIZE_PX))
            .track_focus(&self.workspace_focus_handle)
            .capture_any_mouse_down(|_, window, _| {
                crate::views::preview_panel::focus_native_shell(window);
            })
            .capture_action(|_: &bruhs_ui::input::Undo, window, cx| {
                #[cfg(target_os = "macos")]
                if crate::views::preview_panel::edit_native_history(false) {
                    cx.stop_propagation();
                    return;
                }
                let _ = window;
                cx.propagate();
            })
            .capture_action(|_: &bruhs_ui::input::Redo, window, cx| {
                #[cfg(target_os = "macos")]
                if crate::views::preview_panel::edit_native_history(true) {
                    cx.stop_propagation();
                    return;
                }
                let _ = window;
                cx.propagate();
            })
            // Tab in a multi-line field moves focus, as it leaves a web
            // textarea: nothing traps the keyboard. The composer indents its
            // list items and code first (`composer_edit`), and accepts a
            // suggestion, before this runs.
            .capture_action(
                cx.listener(|this, _: &bruhs_ui::input::IndentInline, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if this.overlay_open() && this.modal_contains_focus(window, cx) {
                        this.step_modal_focus(false, window, cx);
                    } else {
                        window.focus_next(cx);
                    }
                }),
            )
            .capture_action(
                cx.listener(|this, _: &bruhs_ui::input::OutdentInline, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if this.overlay_open() && this.modal_contains_focus(window, cx) {
                        this.step_modal_focus(true, window, cx);
                    } else {
                        window.focus_prev(cx);
                    }
                }),
            )
            // Every bruhs type role is `line-height: 1.5`; gpui defaults to φ
            // (1.618), which made every row ~2px taller than the web's.
            .line_height(relative(WORKSPACE_LINE_HEIGHT))
            .on_action(cx.listener(Self::new_thread))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.set_zoom(crate::zoom::zoom_in(this.zoom), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.set_zoom(crate::zoom::zoom_out(this.zoom), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetZoom, window, cx| {
                this.set_zoom(crate::zoom::DEFAULT, window, cx);
            }))
            .on_action(cx.listener(Self::toggle_tasks))
            .on_action(cx.listener(Self::focus_command_bar))
            .on_action(cx.listener(Self::focus_chat_input))
            .on_action(cx.listener(Self::focus_crew))
            .on_action(cx.listener(Self::stop_all))
            .on_action(cx.listener(Self::open_task_create_shortcut))
            .on_action(cx.listener(Self::open_capture_dialog))
            .on_action(cx.listener(Self::close_overlays))
            .on_action(cx.listener(Self::open_chat_view))
            .on_action(cx.listener(Self::plan_my_day_action))
            .on_action(cx.listener(Self::open_inbox_view_action))
            .on_action(cx.listener(Self::open_knowledge_view_action))
            .on_action(cx.listener(Self::save_knowledge_document_action))
            .on_action(cx.listener(Self::open_tasks_view))
            .on_action(cx.listener(Self::open_calendar_view))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::capture_window))
            .on_action(cx.listener(Self::open_project_picker))
            .on_action(cx.listener(Self::cycle_permission_mode))
            .on_action(cx.listener(Self::pin_thread))
            .on_action(cx.listener(Self::settle_thread))
            .on_action(cx.listener(Self::copy_thread_link))
            .on_action(cx.listener(Self::copy_pull_link))
            .on_action(cx.listener(Self::copy_pull_number))
            .on_action(cx.listener(Self::toggle_diff))
            .on_action(cx.listener(Self::toggle_panel))
            .on_action(cx.listener(Self::close_panel))
            .on_action(cx.listener(Self::toggle_model_picker))
            .on_action(cx.listener(Self::toggle_workspace_menu))
            .on_action(cx.listener(Self::toggle_branch_menu))
            .on_action(cx.listener(Self::toggle_effort_menu))
            .on_action(cx.listener(Self::use_previous_worktree))
            .on_action(cx.listener(Self::prev_thread))
            .on_action(cx.listener(Self::next_thread))
            .on_action(cx.listener(Self::navigate_back))
            .on_action(cx.listener(Self::navigate_forward))
            .on_action(cx.listener(Self::jump_thread_action))
            .on_action(cx.listener(Self::mention_file))
            .on_action(cx.listener(Self::open_terminal))
            .on_action(cx.listener(Self::toggle_terminal))
            .on_action(cx.listener(Self::open_terminal_view))
            .on_action(cx.listener(Self::toggle_preview))
            .on_action(cx.listener(Self::open_web_link))
            .on_action(cx.listener(Self::open_local_servers))
            .on_action(cx.listener(Self::search_threads))
            .on_action(cx.listener(Self::undo_sidebar_action))
            .on_action(cx.listener(Self::open_project_in_editor_action))
            .on_action(cx.listener(Self::open_import_thread))
            .on_action(cx.listener(Self::copy_resume_command_action))
            .on_action(cx.listener(Self::copy_thread_markdown_action))
            .on_action(cx.listener(Self::continue_in_workbench_action))
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .flex()
            .flex_col()
            .children(crate::views::workspace::appearance::background_layer(
                "Root", cx,
            ))
            .children(self.inspection_frame(true, cx))
            .child(body)
            .when(
                matches!(
                    self.overlay,
                    Some(
                        Overlay::ThemeEditor(_)
                            | Overlay::RemoveThemeVariants(_)
                            | Overlay::UpdateConfirm {
                                from_settings: true,
                                ..
                            }
                    )
                ),
                |el| el.child(self.render_settings(window, cx)),
            )
            .children(self.inspection_frame(false, cx))
            .when_some(self.overlay.clone(), |el, overlay| {
                el.child(match overlay {
                    Overlay::Capture => self.render_capture_dialog(window, cx),
                    Overlay::OpenWith { editors, .. } => {
                        self.render_open_with(&editors, window, cx)
                    }
                    Overlay::Usage { .. } => self.render_usage_overlay(window, cx),
                    Overlay::Welcome => self.render_welcome(window, cx),
                    Overlay::Settings { .. } => self.render_settings(window, cx),
                    Overlay::TaskCreate { .. } => self.render_task_create_dialog(window, cx),
                    Overlay::EventCreate { .. } => self.render_event_create_dialog(window, cx),
                    Overlay::CalendarDay { date } => {
                        self.render_calendar_day_list(date, window, cx)
                    }
                    Overlay::ProjectDeleteConfirm { .. } => {
                        self.render_project_delete_confirm(window, cx)
                    }
                    Overlay::TaskDeleteConfirm { ref item_id } => {
                        self.render_task_delete_confirm(item_id, window, cx)
                    }
                    Overlay::TaskProjects => self.render_task_projects(window, cx),
                    Overlay::RecordDeleteConfirm { ref target } => {
                        self.render_record_delete_confirm(target, window, cx)
                    }
                    Overlay::UpdateConfirm {
                        details_open,
                        expanded_commands,
                        toggled,
                        ..
                    } => self.render_update_confirm(
                        window,
                        cx,
                        details_open,
                        &expanded_commands,
                        &toggled,
                    ),
                    Overlay::ThemeEditor(editor) => self.render_theme_editor(editor, window, cx),
                    Overlay::RemoveThemeVariants(removal) => {
                        self.render_variant_removal(removal, window, cx)
                    }
                    Overlay::RestartConfirm { .. } => self.render_restart_confirm(window, cx),
                    Overlay::SnoozeCustom { .. } => self.render_snooze_custom(window, cx),
                    Overlay::CreateBruh => self.render_create_bruh(window, cx),
                    Overlay::RoomDialog => self.render_room_dialog(window, cx),
                })
            })
            // Drawn after the form dialog so it sits on top of it.
            .when(
                matches!(self.overlay, Some(Overlay::Settings { .. })),
                |el| el.children(self.render_theme_import_notice()),
            )
            .when_some(self.top_layer, |el, top_layer| {
                el.child(match top_layer {
                    TopLayer::CommandBar => self.render_command_bar(window, cx),
                    TopLayer::ProjectPicker { .. } => self.render_project_picker(window, cx),
                    TopLayer::ImportThread => self.render_import_thread(window, cx),
                    TopLayer::MoveIn => self.render_move_in(window, cx),
                    TopLayer::PromptTarget => self.render_prompt_target(window, cx),
                    TopLayer::RecordPicker {
                        target,
                        highlighted,
                    } => self.render_record_picker(target, highlighted, window, cx),
                })
            })
            // Web: a transparent full-window layer under the thread menu
            // closes it, so that click does nothing else.
            .when(self.thread_menu_id.is_some(), |el| {
                el.child(
                    div()
                        .id("desktop-thread-menu-backdrop")
                        .debug_selector(|| "desktop-thread-menu-backdrop".to_string())
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, window, cx| {
                                cx.stop_propagation();
                                this.close_thread_menu(window, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _event, window, cx| {
                                cx.stop_propagation();
                                this.close_thread_menu(window, cx);
                            }),
                        ),
                )
            })
            .when(self.sidebar_apps_open, |el| {
                el.child(
                    div()
                        .id("desktop-sidebar-apps-backdrop")
                        .debug_selector(|| "desktop-sidebar-apps-backdrop".to_string())
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, window, cx| {
                                cx.stop_propagation();
                                this.close_sidebar_apps_menu(window, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _event, window, cx| {
                                cx.stop_propagation();
                                this.close_sidebar_apps_menu(window, cx);
                            }),
                        ),
                )
            })
            .when(
                !self.settings_visible()
                    && ((!sidebar_docked && !sidebar_drawer_open) || self.overlay_open()),
                |el| el.children(self.floating_update_progress(cx)),
            )
    }
}
