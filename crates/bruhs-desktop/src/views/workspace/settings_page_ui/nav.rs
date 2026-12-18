use super::*;

impl Workspace {
    pub(in super::super) fn render_settings_nav(
        &self,
        width: f32,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let compact = width < 768.0;
        let expanded = compact && self.settings_search_open;
        let rail = compact && !expanded;
        let has_query = !self.settings_search.read(cx).value().trim().is_empty();
        let search_focused = self.settings_search.focus_handle(cx).is_focused(window);
        let search_header_border = theme::longan_800().opacity(WORKSPACE_SIDEBAR_BORDER_OPACITY);
        let search = if rail {
            div()
                .debug_selector(|| "desktop-settings-search-header".to_owned())
                .h(px(SETTINGS_PAGE_HEADER_HEIGHT_PX))
                .flex_shrink_0()
                .border_b_1()
                .border_color(search_header_border)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("desktop-settings-show-search")
                        .debug_selector(|| "desktop-settings-show-search".to_owned())
                        .tab_index(0)
                        .size(px(30.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .hover(|el| el.bg(theme::fill_hover()))
                        .focus_visible(|el| el.border_color(theme::persimmon_400()))
                        .role(Role::Button)
                        .aria_label(self.ui_language().text("Search settings"))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(assets::TOOL_SEARCH_ICON_PATH)
                                .size(px(theme::ICON_PX))
                                .text_color(theme::rambutan_400()),
                        )
                        .map(|el| {
                            on_press_view(el, cx, |this, window, cx| {
                                this.focus_settings_search(window, cx)
                            })
                        }),
                )
                .into_any_element()
        } else {
            div()
                .debug_selector(|| "desktop-settings-search-header".to_owned())
                .h(px(SETTINGS_PAGE_HEADER_HEIGHT_PX))
                .px(px(8.))
                .flex_shrink_0()
                .border_b_1()
                .border_color(search_header_border)
                .flex()
                .items_center()
                .child(
                    div()
                        .id("desktop-settings-search-box")
                        .debug_selector(|| "desktop-settings-search-box".to_owned())
                        .h(px(30.))
                        .w_full()
                        .min_w_0()
                        .px(px(8.))
                        .rounded(px(8.))
                        .bg(theme::longan_950().opacity(0.65))
                        .border_1()
                        .border_color(if search_focused {
                            theme::persimmon_400()
                        } else {
                            theme::longan_800().opacity(0.9)
                        })
                        .hover(|el| {
                            if search_focused {
                                el
                            } else {
                                el.bg(theme::longan_950().opacity(0.85))
                                    .border_color(theme::longan_700())
                            }
                        })
                        .cursor_text()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.focus_settings_search(window, cx);
                        }))
                        .child(
                            svg()
                                .path(assets::TOOL_SEARCH_ICON_PATH)
                                .size(px(14.))
                                .flex_shrink_0()
                                .text_color(if search_focused {
                                    theme::rambutan_300()
                                } else {
                                    theme::rambutan_500()
                                }),
                        )
                        .child(
                            div().min_w_0().flex_1().child(
                                Input::new(&self.settings_search)
                                    .appearance(false)
                                    .px_0()
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .cleanable(false)
                                    .text_size(px(13.))
                                    .role(Role::EditableComboBox)
                                    .aria_expanded(
                                        has_query && !self.settings_search_results.is_empty(),
                                    )
                                    .aria_label(self.ui_language().text("Search settings")),
                            ),
                        )
                        .when(!has_query && !search_focused, |el| {
                            el.child(bruhs_ui::kbd::kbd("/"))
                        })
                        .when(has_query, |el| {
                            let button = web_button(
                                "settings-clear-search",
                                WebButtonVariant::Ghost,
                                WebButtonSize::IconSmall,
                                ButtonState::Enabled,
                            )
                            .debug_selector(|| "settings-clear-search".to_owned())
                            .aria_label(self.ui_language().text("Clear settings search"))
                            .size(px(20.))
                            .min_w(px(20.))
                            .min_h(px(20.))
                            .flex_shrink_0()
                            .child(
                                svg()
                                    .path(assets::CLOSE_ICON_PATH)
                                    .size(px(12.))
                                    .text_color(theme::rambutan_400()),
                            );
                            el.child(on_press_view(button, cx, |this, window, cx| {
                                this.settings_search.update(cx, |input, cx| {
                                    input.set_value("", window, cx);
                                    input.focus(window, cx);
                                });
                                this.refresh_settings_search(cx);
                            }))
                        }),
                )
                .into_any_element()
        };
        let shell = div()
            .id("desktop-settings-nav")
            .track_focus(
                self.area_focus
                    .handle(super::super::workspace_focus::Area::SettingsNav),
            )
            .debug_selector(|| "desktop-settings-nav".to_owned())
            .when(expanded, |nav| nav.flex_1().min_w_0())
            .when(!expanded, |nav| nav.w(px(settings_nav_width(width))))
            .theme_background(ThemeRole::Sidebar, theme::longan_900(), cx)
            .flex_shrink_0()
            .border_r_1()
            .border_color(search_header_border)
            .flex()
            .flex_col()
            .child(search);
        let index = self.settings_section.nav_index();
        let show_sections = !has_query;
        let pending = self.settings_nav_reveal.clone();
        let scroll = self.settings_nav_scroll.clone();
        let view = cx.entity_id();
        let mut nav = div()
            .on_children_prepainted(move |_, _, cx| {
                if show_sections && pending.replace(false) {
                    let scroll = scroll.clone();
                    cx.defer(move |cx| {
                        scroll.scroll_to_item(index);
                        cx.notify(view);
                    });
                }
            })
            .id("desktop-settings-links")
            .debug_selector(|| "desktop-settings-links".to_owned())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.settings_nav_scroll)
            .px(px(8.))
            .py_2()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .when(show_sections, |nav| {
                nav.role(Role::TabList)
                    .aria_label(self.ui_language().text("Settings sections"))
            })
            .when(has_query, |nav| {
                nav.role(Role::ListBox)
                    .aria_label(self.ui_language().text("Settings search results"))
            });
        if has_query {
            for (index, hit) in self.settings_search_results.iter().enumerate() {
                nav = nav.child(
                    div()
                        .id(("settings-hit", index))
                        .debug_selector(move || format!("desktop-settings-hit-{index}"))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.settings_search_index != index {
                                this.settings_search_index = index;
                                cx.notify();
                            }
                        }))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .focus_visible(|el| el.border_color(theme::persimmon_400()))
                        .role(Role::ListBoxOption)
                        .aria_selected(index == self.settings_search_index)
                        .aria_label(format!(
                            "{} in {}",
                            hit.title,
                            self.ui_language().text(hit.section.label())
                        ))
                        .cursor_pointer()
                        .flex()
                        .items_start()
                        .gap_2()
                        .flex_shrink_0()
                        .p_2()
                        .rounded(px(8.0))
                        .when(index == self.settings_search_index, |el| {
                            el.bg(theme::fill_hover())
                        })
                        .hover(|el| el.bg(theme::fill_hover()))
                        .child(
                            svg()
                                .path(hit.section.icon_path())
                                .mt_1()
                                .size(px(theme::ICON_PX))
                                .flex_shrink_0()
                                .text_color(theme::rambutan_500()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(div().truncate().child(hit.title.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::rambutan_500())
                                        .child(self.ui_language().text(hit.section.label())),
                                ),
                        )
                        .map(|el| {
                            on_press_view(el, cx, move |this, window, cx| {
                                this.open_settings_hit(index, window, cx)
                            })
                        }),
                );
            }
            if self.settings_search_results.is_empty() {
                nav = nav.child(
                    div()
                        .id("settings-no-results")
                        .debug_selector(|| "desktop-settings-no-results".to_owned())
                        .px_2()
                        .text_xs()
                        .role(Role::Status)
                        .aria_label(self.ui_language().text("No settings found"))
                        .child(self.ui_language().text("No settings found")),
                );
            }
            return shell.child(nav).into_any_element();
        }
        for (position, section) in SettingsSection::ALL.into_iter().enumerate() {
            let group = section.group_heading();
            if let Some(group) = group {
                nav = if rail {
                    nav.child(div().my_2().border_t_1().border_color(theme::longan_800()))
                } else {
                    nav.child(
                        div()
                            .mt_3()
                            .px_2()
                            .text_xs()
                            .theme_foreground(ThemeRole::SidebarLabel, theme::rambutan_500(), cx)
                            .child(self.ui_language().text(group)),
                    )
                };
            }
            let active = section == self.settings_section;
            let target = cx.weak_entity();
            let section_label = self.ui_language().text(section.label());
            let selector = section.selector();
            nav = nav.child(
                div()
                    .id(selector)
                    .debug_selector(move || selector.to_string())
                    .h(px(36.0))
                    .flex_shrink_0()
                    .when(rail, |el| el.justify_center())
                    .tooltip(move |w, cx| Tooltip::new(section_label).build(w, cx))
                    .px_2()
                    .gap_2()
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .text_size(px(SETTINGS_ROW_TITLE_TEXT_SIZE_PX))
                    .text_color(if active {
                        theme::rambutan_100()
                    } else {
                        theme::rambutan_400()
                    })
                    .when(active, |el| {
                        el.theme_background(ThemeRole::SidebarSelection, theme::selection(), cx)
                    })
                    .when(!active, |el| {
                        el.hover(|el| el.bg(theme::fill_hover()).text_color(theme::rambutan_100()))
                    })
                    .track_focus(&self.settings_nav_focus[position])
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        let mods = event.keystroke.modifiers;
                        if mods.platform || mods.control || mods.alt {
                            return;
                        }
                        let last = SettingsSection::ALL.len() - 1;
                        let next = match event.keystroke.key.as_str() {
                            "up" => position.saturating_sub(1),
                            "down" => (position + 1).min(last),
                            "home" => 0,
                            "end" => last,
                            _ => return,
                        };
                        this.settings_nav_focus[next].focus(window, cx);
                        this.settings_nav_scroll
                            .scroll_to_item(SettingsSection::ALL[next].nav_index());
                        window.prevent_default();
                        cx.stop_propagation();
                    }))
                    .role(Role::Tab)
                    .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                        let _ =
                            target.update(cx, |this, cx| this.set_settings_section(section, cx));
                    })
                    .aria_label(section_label)
                    .aria_selected(active)
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(|el| el.border_color(theme::persimmon_400()))
                    .cursor_pointer()
                    .map(|el| {
                        on_press_view(el, cx, move |this, _window, cx| {
                            this.set_settings_section(section, cx);
                        })
                    })
                    .child(
                        svg()
                            .path(section.icon_path())
                            .size(px(theme::ICON_PX))
                            .text_color(theme::rambutan_500())
                            .flex_shrink_0(),
                    )
                    .when(!rail, |el| {
                        el.child(div().min_w_0().flex_1().truncate().child(section_label))
                    }),
            );
        }
        shell.child(nav).into_any_element()
    }
}
