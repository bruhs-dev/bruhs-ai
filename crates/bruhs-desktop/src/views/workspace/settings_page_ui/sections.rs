use super::*;

impl Workspace {
    /// One stacked section: heading + card, sized to the cards column.
    pub(in super::super) fn render_settings_section(
        &self,
        section: SettingsSection,
        width: f32,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let id = section.id();
        let container = div()
            .debug_selector(move || format!("desktop-settings-section-{id}"))
            .w(px(width))
            .flex_shrink_0();
        let rows = match section {
            SettingsSection::Vault => vec![self.vault_settings.clone().into_any_element()],
            // Its rows sit on the page itself, with no card around them.
            SettingsSection::Apps => {
                return container
                    .child(self.apps_settings.clone())
                    .into_any_element()
            }
            SettingsSection::Inbox => {
                return container
                    .child(self.inbox_settings.clone())
                    .into_any_element()
            }
            // Backup draws its own cards: Make a backup, Restore, Kept.
            SettingsSection::Backup => {
                return container
                    .child(self.backup_settings.clone())
                    .into_any_element()
            }
            SettingsSection::Notifications => {
                return container
                    .child(self.render_settings_notifications(cx))
                    .into_any_element()
            }
            SettingsSection::Updates => {
                return container
                    .flex()
                    .flex_col()
                    .gap(px(24.0))
                    .child(self.provider_health_card(width, cx))
                    // Provider updates beyond this computer's: linked hosts,
                    // the ACP registry and Update all.
                    .map(|page| {
                        let rows = self.render_settings_updates_rows(cx);
                        if rows.is_empty() {
                            page
                        } else {
                            page.child(self.settings_card("Updates", "", rows))
                        }
                    })
                    // No heading: the card's first row is already "Roles".
                    .child(self.settings_card("", "", self.render_role_settings_rows(cx)))
                    .into_any_element();
            }
            SettingsSection::Archived => {
                return container
                    .child(self.render_archived_threads(cx))
                    .into_any_element();
            }
            SettingsSection::Projects => {
                return container
                    .child(self.render_project_actions(cx))
                    .into_any_element()
            }
            SettingsSection::SourceControl => {
                return container
                    .child(self.render_source_control(cx))
                    .into_any_element()
            }
            SettingsSection::Maintenance => {
                return container
                    .child(self.render_maintenance(cx))
                    .into_any_element()
            }
            SettingsSection::Worktrees => {
                return container
                    .child(self.worktree_settings(cx))
                    .into_any_element();
            }
            SettingsSection::ScheduledTasks => self.scheduled_task_settings_rows(width, cx),
            SettingsSection::Diagnostics => {
                return container
                    .child(self.render_diagnostics(cx))
                    .into_any_element();
            }
            SettingsSection::Environments => {
                return container
                    .child(self.render_environments(cx))
                    .into_any_element();
            }
            SettingsSection::Devices => {
                return container
                    .child(self.render_device_settings(cx))
                    .into_any_element()
            }
            SettingsSection::Labs => {
                return container
                    .child(self.settings_card("Experimental features", "", self.labs_rows(cx)))
                    .into_any_element();
            }
            SettingsSection::Access => {
                return container
                    .child(self.render_sharing_access(cx))
                    .into_any_element();
            }
            SettingsSection::Browser => {
                return container
                    .child(self.render_browser_settings(cx))
                    .into_any_element()
            }
            SettingsSection::Voice => {
                return container
                    .child(self.render_voice_settings(cx))
                    .into_any_element()
            }
            SettingsSection::Appearance => {
                return container
                    .child(self.render_appearance(width, cx))
                    .into_any_element()
            }
            SettingsSection::Meetings => {
                return container
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(24.0))
                            .child(self.settings_card(
                                "Transcription",
                                "",
                                self.render_settings_transcription_rows(cx),
                            ))
                            .child(self.settings_card(
                                "Recording",
                                "",
                                self.render_settings_recording_rows(cx),
                            ))
                            .child(self.settings_card(
                                "Speakers",
                                "",
                                self.render_settings_speakers_rows(cx),
                            )),
                    )
                    .into_any_element()
            }
            SettingsSection::Keyboard => {
                return container
                    .child(self.render_keybinding_settings(cx))
                    .into_any_element()
            }
            SettingsSection::About => {
                return container.child(self.render_about(cx)).into_any_element();
            }
        };
        container
            .child(self.settings_card("", "", rows))
            .into_any_element()
    }

    /// A centered settings dialog with its own navigation, header, and scrolling pane.
    pub(in super::super) fn render_settings(
        &self,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let section_label = self.ui_language().text(self.settings_section.label());
        // A percentage width inside the vertical scroll container measures as
        // indefinite and collapses the row labels, so size the column here.
        let width = bruhs_ui::zoom::css_px(window.viewport_size().width);
        let inset = settings_inset(width);
        // The native traffic lights sit above the GPUI overlay in a windowed Mac app.
        let vertical_inset = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            inset.max(theme::APP_HEADER_HEIGHT_PX)
        } else {
            inset
        };
        let radius = px(bruhs_ui::dialog::DIALOG_RADIUS_PX);
        let cards_width = settings_cards_width(width);
        bruhs_ui::dialog::dialog_backdrop("desktop-settings-overlay")
            .debug_selector(|| "desktop-settings-overlay".to_string())
            .py(px(vertical_inset))
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_transient_surfaces();
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                this.continue_settings_slider_drag(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, _window, _cx| this.end_settings_slider_drag()),
            )
            .child(
                div()
                    .id("desktop-settings-dialog")
                    .role(Role::Dialog)
                    .aria_label(self.ui_language().text("Settings"))
                    .debug_selector(|| "desktop-settings-dialog".to_string())
                    .theme_dialog(ThemeRole::Canvas, cx)
                    .rounded(radius)
                    .when(!matches!(self.overlay, Some(Overlay::UpdateConfirm { .. })), |card| {
                        card.child(bruhs_ui::dialog::dialog_blur(&self.blur_scrim))
                    })
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .border_1()
                    .border_color(theme::ring_modal())
                    .bg(theme::glass_surface(
                        cx.theme()
                            .role(ThemeRole::Canvas)
                            .unwrap_or_else(theme::longan_950),
                    ))
                    .h(px((bruhs_ui::zoom::css_px(window.viewport_size().height)
                        - 2.0 * vertical_inset)
                        .clamp(1.0, 960.0)))
                    .w(px((width - 2.0 * inset).clamp(1.0, 1280.0)))
                    .min_h_0()
                    .min_w_0()
                    .text_color(cx.theme().popover_foreground)
                    .font_family(theme::UI_FONT_FAMILY)
                    .flex()
                    .overflow_hidden()
                    .when(self.settings_visible(), |dialog| {
                        dialog
                            .track_focus(&self.modal_start_focus_handle)
                            .tab_group()
                    })
                    .capture_action(cx.listener(|this, _: &FocusChatInput, window, cx| {
                        if window.has_focused_input(cx) || !this.settings_find_available(window, cx)
                        {
                            cx.propagate();
                        } else {
                            this.focus_settings_search(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let query_focused =
                            this.settings_search.focus_handle(cx).is_focused(window);
                        if !this.settings_find_available(window, cx)
                            || (query_focused && this.settings_search.read(cx).is_composing())
                        {
                            return;
                        }
                        let mods = event.keystroke.modifiers;
                        let handled = match event.keystroke.key.as_str() {
                            "f" if (mods.platform || mods.control) && !mods.alt && !mods.shift => {
                                this.focus_settings_search(window, cx);
                                true
                            }
                            "/" if !event.keystroke.modifiers.modified()
                                && !bruhs_ui::input::WindowExt::has_focused_input(window, cx) =>
                            {
                                this.focus_settings_search(window, cx);
                                true
                            }
                            "escape" => this.clear_focused_settings_query(window, cx),
                            "up" | "down"
                                if query_focused
                                    && !this.settings_search_results.is_empty()
                                    && !this.settings_search.read(cx).value().is_empty() =>
                            {
                                if let Some(next) = bruhs_models::logic::menu::menu_step(
                                    Some(this.settings_search_index),
                                    this.settings_search_results.len(),
                                    event.keystroke.key.as_str(),
                                ) {
                                    this.settings_search_index = next;
                                    this.settings_nav_scroll.scroll_to_item(next);
                                }
                                cx.notify();
                                true
                            }
                            _ => false,
                        };
                        if handled {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        this.trap_modal_tab_focus(event, window, cx)
                    }))
                    .child(self.render_settings_nav(width, window, cx))
                    .when(width >= 768.0 || !self.settings_search_open, |dialog| {
                        dialog.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("desktop-settings-header")
                                        .debug_selector(|| "desktop-settings-header".to_string())
                                        .h(px(SETTINGS_PAGE_HEADER_HEIGHT_PX))
                                        .pl(px(SETTINGS_PAGE_X_PADDING_PX))
                                        .pr(px(SETTINGS_PAGE_HEADER_RIGHT_PADDING_PX))
                                        .flex_shrink_0()
                                        .border_b_1()
                                        .border_color(
                                            theme::longan_800()
                                                .opacity(WORKSPACE_SIDEBAR_BORDER_OPACITY),
                                        )
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child({
                                            let mut crumbs = vec![
                                                bruhs_ui::breadcrumb::BreadcrumbItem::root(
                                                    self.ui_language().text("Settings"),
                                                ),
                                            ];
                                            if self.license_browser.is_some() {
                                                let back_ws = cx.entity().downgrade();
                                                crumbs.push(
                                                    bruhs_ui::breadcrumb::BreadcrumbItem::action(
                                                        "license-back-about",
                                                        section_label,
                                                        self.ui_language().text("Back to About"),
                                                        std::rc::Rc::new(move |window, cx| {
                                                            let _ = back_ws.update(cx, |this, cx| {
                                                                this.return_to_about(window, cx);
                                                            });
                                                        }),
                                                    ),
                                                );
                                                crumbs.push(
                                                    bruhs_ui::breadcrumb::BreadcrumbItem::current_with_selector(
                                                        self.ui_language().text("Open source licenses"),
                                                        "desktop-settings-crumb",
                                                    ),
                                                );
                                            } else {
                                                crumbs.push(
                                                    bruhs_ui::breadcrumb::BreadcrumbItem::current_with_selector(
                                                        section_label,
                                                        "desktop-settings-crumb",
                                                    ),
                                                );
                                            }
                                            div().flex_1().min_w_0().child(
                                                bruhs_ui::breadcrumb::Breadcrumb::new(
                                                    "desktop-settings-breadcrumb",
                                                    crumbs,
                                                ),
                                            )
                                        })
                                        .when(
                                            self.settings_section == SettingsSection::Notifications,
                                            |el| {
                                                el.child(
                                                    web_button(
                                                        "desktop-settings-restore",
                                                        WebButtonVariant::Ghost,
                                                        WebButtonSize::Small,
                                                        ButtonState::disabled_if(
                                                            self.changed_device_settings(cx)
                                                                .is_empty(),
                                                        ),
                                                    )
                                                    .debug_selector(|| {
                                                        "desktop-settings-restore".to_owned()
                                                    })
                                                    .aria_label(
                                                        self.ui_language()
                                                            .text("Restore device defaults"),
                                                    )
                                                    .child(
                                                        svg()
                                                            .path(assets::ROTATE_CCW_ICON_PATH)
                                                            .size(px(14.))
                                                            .text_color(theme::rambutan_400()),
                                                    )
                                                    .when(width >= 768., |el| {
                                                        el.child(
                                                            self.ui_language()
                                                                .text("Restore device defaults"),
                                                        )
                                                    })
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.confirm_restore_device_settings(
                                                            window, cx,
                                                        )
                                                    })),
                                                )
                                            },
                                        )
                                        .child(
                                            div()
                                                .id("desktop-settings-close")
                                                .debug_selector(|| {
                                                    "desktop-settings-close".to_string()
                                                })
                                                .flex_shrink_0()
                                                .size(px(SETTINGS_CLOSE_BUTTON_SIZE_PX))
                                                .rounded(px(SETTINGS_CONTROL_RADIUS_PX))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_color(theme::rambutan_500())
                                                .tab_index(0)
                                                .role(Role::Button)
                                                .aria_label(
                                                    self.ui_language().text(SETTINGS_CLOSE_LABEL),
                                                )
                                                .border_1()
                                                .border_color(gpui::transparent_black())
                                                .focus_visible(|el| {
                                                    el.border_color(theme::persimmon_400())
                                                })
                                                .cursor_pointer()
                                                .hover(|el| {
                                                    el.bg(theme::fill_hover())
                                                        .text_color(theme::rambutan_100())
                                                })
                                                .tooltip(|window, cx| {
                                                    Tooltip::new(SETTINGS_CLOSE_LABEL)
                                                        .build(window, cx)
                                                })
                                                .map(|el| {
                                                    on_press_view(el, cx, |this, _window, cx| {
                                                        this.close_transient_surfaces();
                                                        cx.notify();
                                                    })
                                                })
                                                .child(
                                                    svg()
                                                        .path(assets::CLOSE_ICON_PATH)
                                                        .size(px(SETTINGS_PAGE_CLOSE_ICON_PX))
                                                        .text_color(theme::rambutan_500()),
                                                ),
                                        ),
                                )
                                .child(
                                    div().flex_1().min_h_0().flex().child(
                                        div()
                                            .id("desktop-settings-content")
                                            .track_focus(self.area_focus.handle(
                                                super::super::workspace_focus::Area::SettingsContent,
                                            ))
                                            .debug_selector(|| {
                                                "desktop-settings-content".to_string()
                                            })
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .when_some(
                                                self.license_browser.as_ref(),
                                                |body, browser| body.child(browser.clone()),
                                            )
                                            .when(self.license_browser.is_none(), |body| {
                                                body.child(
                                                    div()
                                                        .id("desktop-settings-scroll")
                                                        .relative()
                                                        .size_full()
                                                        .overflow_y_scroll()
                                                        .track_scroll(&self.settings_scroll)
                                                        .px(px(SETTINGS_BODY_X_PADDING_PX))
                                                        .py(px(SETTINGS_BODY_Y_PADDING_PX))
                                                        .flex()
                                                        .flex_col()
                                                        .items_center()
                                                        .gap(px(SETTINGS_BODY_GAP_PX))
                                                        .child(self.render_settings_section(
                                                            self.settings_section,
                                                            cards_width,
                                                            cx,
                                                        ))
                                                        .vertical_scrollbar(&self.settings_scroll),
                                                )
                                            }),
                                    ),
                                ),
                        )
                    })
                    .when(self.settings_visible(), |dialog| {
                        dialog
                            .when(self.settings_has_notice(cx), |el| {
                                el.children(self.render_hub_notice(window, cx))
                            })
                            .children(self.floating_update_progress(cx))
                            .child(self.render_modal_focus_sentinel())
                    }),
            )
            .when(
                self.settings_section == SettingsSection::ScheduledTasks
                    && self.scheduled_panel().read(cx).scheduled_editor_open(),
                |layer| {
                    layer.child(crate::views::reactive_automations::ScheduledTaskDialog {
                        panel: self.scheduled_panel().clone(),
                        host_field: self.scheduled_host_field(cx),
                        projects: self.scheduled_editor_projects(cx),
                        project_models: self.scheduled_editor_models(),
                        default_model: self.scheduled_default_model(),
                        favorites: self.favorite_models.clone(),
                        toggle_favorite: {
                            let ws = cx.weak_entity();
                            Rc::new(move |id, cx| {
                                let _ = ws.update(cx, |ws, cx| ws.toggle_favorite_model(id, cx));
                            })
                        },
                    })
                },
            )
            .when(self.secret_provider_dialog_visible(cx), |layer| {
                layer.child(
                    div()
                        .absolute()
                        .inset_0()
                        .on_key_down(cx.listener(Self::trap_modal_tab_focus))
                        .child(secret_source_settings::SecretProviderDialog(
                            self.vault_settings.read(cx).secret_sources(),
                        )),
                )
            })
            .children(self.render_generator_dialog(window, cx))
            .children(self.render_provider_editor(window, cx))
            .into_any_element()
    }
}
