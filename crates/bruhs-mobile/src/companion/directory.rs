use super::navigation::icon_button;
use super::render::{activate_control, button};
use super::*;
pub(super) use bruhs_models::logic::mobile_directory::Filter;
use bruhs_models::logic::mobile_directory::{Directory, Section};
use bruhs_ui::{icons, zoom::px as scaled};

impl Companion {
    fn directory_options(&self) -> Directory<'_> {
        Directory {
            filter: self.filter,
            pinned: &self.workspace.pinned,
            project: self.inbox.project.as_deref(),
            search_open: self.inbox.search_open,
            choosing_project: self.inbox.choosing_project,
        }
    }

    pub(super) fn working_section(
        &self,
        max_height: Option<Pixels>,
        cx: &Context<'_, Self>,
    ) -> Option<Div> {
        let rows = self.directory_options().working(&self.threads);
        if rows.is_empty() {
            return None;
        }
        let collapsed = self.inbox.working_collapsed;
        let header = web_button(
            "working",
            WebButtonVariant::Ghost,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .aria_label(format!("Working, {}", rows.len()))
        .aria_expanded(!collapsed)
        .min_h(px(theme::TOUCH_TARGET_PT))
        .px_0()
        .w_full()
        .justify_start()
        .gap_2()
        .text_color(theme::rambutan_400())
        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
        .child(div().flex_1().child("Working"))
        .child(rows.len().to_string())
        .child(super::tools::glyph(
            if collapsed {
                icons::CHEVRON_RIGHT
            } else {
                icons::CHEVRON_DOWN
            },
            16.,
            theme::rambutan_400(),
        ));
        let mut section = div()
            .flex()
            .flex_col()
            .when(max_height.is_some(), |r| r.px(px(16.)))
            .child(activate_control(header, true, cx, |s, _, cx| {
                s.inbox.working_collapsed = !s.inbox.working_collapsed;
                cx.notify();
            }));
        if !collapsed {
            let mut list = div()
                .id("working-list")
                .when_some(max_height, |r, h| r.overflow_y_scroll().max_h(h));
            for (index, t) in rows.into_iter().enumerate() {
                list = list.child(self.thread_row(t, index, true, cx));
            }
            section = section.child(list);
        }
        Some(section)
    }

    pub(super) fn directory(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        let searching = !self.search.value(cx).trim().is_empty();
        let active_only = self.filter == Filter::Active;
        let by_project = self.filter == Filter::Projects;
        pane = pane.pt_0().gap_1();
        if self.inbox.choosing_project {
            return self.project_choices(pane, cx);
        }
        if self.filter == Filter::Usage {
            return self.usage_page(pane, cx);
        }
        let context = self.filter == Filter::Context;
        if context {
            pane = pane.child(super::render::section("context-section", "Context window"));
        }
        let groups = self
            .directory_options()
            .groups(&self.threads, &self.search.value(cx));
        let has_working = groups.has_working;
        let mut shown = 0;
        let mut list = div().flex().flex_col();
        let mut total: usize = groups
            .sections
            .iter()
            .map(|section| section.rows.len())
            .sum();
        let groups_empty = groups.sections.is_empty();
        for Section {
            order,
            name: group,
            rows,
        } in groups.sections
        {
            if shown >= self.thread_limit {
                break;
            }
            if !by_project {
                for t in rows.into_iter().take(self.thread_limit - shown) {
                    if context {
                        list = list.child(self.context_row(t, shown, cx));
                    } else {
                        list = list.child(self.thread_row(t, shown, true, cx));
                    }
                    shown += 1;
                }
                continue;
            }
            let key = (order, group.to_owned());
            let collapsed = !searching && self.collapsed.contains(&key);
            let count = rows.len();
            let noun = if count == 1 { "thread" } else { "threads" };
            let heading = web_button(
                SharedString::from(format!("group-{order}-{group}")),
                WebButtonVariant::Ghost,
                WebButtonSize::Default,
                ButtonState::Enabled,
            )
            .aria_label(format!("{group}, {count} {noun}"))
            .when(searching, |h| h.role(Role::Heading))
            .when(!searching, |h| h.aria_expanded(!collapsed))
            .min_h(px(theme::TOUCH_TARGET_PT))
            .px_1()
            .gap_2()
            .justify_start()
            .child(
                svg()
                    .path(match order {
                        0 => icons::PIN,
                        1 => icons::FOLDER,
                        _ => icons::MESSAGE_SQUARE,
                    })
                    .size(px(theme::ICON_PX))
                    .flex_none()
                    .text_color(theme::rambutan_400()),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_ellipsis()
                    .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(group.to_owned()),
            )
            .child(
                div()
                    .text_color(theme::rambutan_400())
                    .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX))
                    .child(rows.len().to_string()),
            )
            .when(!searching, |h| {
                h.child(
                    svg()
                        .path(if collapsed {
                            icons::CHEVRON_RIGHT
                        } else {
                            icons::CHEVRON_DOWN
                        })
                        .size(px(15.))
                        .flex_none()
                        .text_color(theme::rambutan_400()),
                )
            });
            list = list.child(activate_control(
                heading,
                !searching,
                cx,
                move |s, _, cx| {
                    if !s.collapsed.remove(&key) {
                        s.collapsed.insert(key.clone());
                    }
                    cx.notify();
                },
            ));
            if collapsed {
                total -= rows.len();
                continue;
            }
            for (index, t) in rows.into_iter().take(self.thread_limit - shown).enumerate() {
                list = list.child(self.thread_row(t, index, order == 0, cx));
                shown += 1;
            }
        }
        if !groups_empty {
            pane = pane.child(list);
        }
        if total > shown {
            pane = pane.child(button("More threads", false, true, cx, |s, _, cx| {
                s.thread_limit = s.thread_limit.saturating_add(PAGE_SIZE);
                cx.notify();
            }));
        } else if self.online && groups_empty && !has_working {
            pane = pane.child(super::render::empty_state("empty-list").heading(
                if self.inbox.project.is_some() || searching {
                    "No matching threads."
                } else if active_only {
                    "No active threads."
                } else {
                    "No threads yet."
                },
            ));
        }
        // Full-size titles can be taller than the pinned panel. Scroll the two sections together.
        if has_working && super::inbox::large_type() {
            if let Some(section) = self.working_section(None, cx) {
                pane = pane.child(section);
            }
        }
        if context {
            pane
        } else {
            self.outbox_list(pane, cx)
        }
    }

    fn context_row(&self, thread: &MobileThread, index: usize, cx: &Context<'_, Self>) -> Div {
        use bruhs_models::logic::context_meter::format_tokens;
        let reading = thread.context.filter(|r| r.window > 0);
        let detail = reading.map_or_else(
            || "No reading yet".to_owned(),
            |r| {
                format!(
                    "{} of {} tokens",
                    format_tokens(r.used),
                    format_tokens(r.window)
                )
            },
        );
        let id = thread.id.clone();
        let title = div()
            .when(!super::inbox::large_type(), |r| r.flex_1())
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .text_size(scaled(16.))
                    .whitespace_normal()
                    .line_height(relative(1.35))
                    .child(thread.title.clone()),
            )
            .child(
                div()
                    .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                    .whitespace_normal()
                    .text_color(theme::rambutan_400())
                    .child(detail.clone()),
            );
        let row = div()
            .w_full()
            .min_w_0()
            .flex()
            .gap(px(10.))
            .items_center()
            .when(super::inbox::large_type(), |r| r.flex_col().items_start())
            .child(super::inbox::project_mark(&thread.project))
            .child(title)
            .when_some(reading, |r, meter| {
                r.child(
                    div()
                        .flex_none()
                        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{:.0}%", meter.percent())),
                )
            });
        let button = web_button(
            SharedString::from(format!("usage-{id}")),
            WebButtonVariant::Ghost,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .aria_label(format!(
            "{}, {}, {}",
            thread.title,
            thread.project,
            reading.map_or(detail, |r| r.label())
        ))
        .w_full()
        .min_h(px(52.))
        .h_auto()
        .px_0()
        .py(px(12.))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .child(row)
                .when_some(reading, |row, meter| {
                    row.child(super::pages::meter_bar(meter.percent()))
                }),
        );
        super::render::thread_container(index).child(activate_control(
            button,
            true,
            cx,
            move |s, w, cx| s.open_thread(id.clone(), w, cx),
        ))
    }

    pub(super) fn edit_workspace(
        &mut self,
        edit: impl FnOnce(&mut ThreadWorkspace),
        cx: &mut Context<'_, Self>,
    ) {
        let Some(host) = &self.selected else { return };
        let mut next = self.workspace.clone();
        edit(&mut next);
        match self.vault.save_workspace(host, &next) {
            Ok(()) => self.workspace = next,
            Err(e) => self.status = Some((BannerTone::Error, e.message)),
        }
        cx.notify();
    }

    pub(super) fn pin_button(&self, id: &str, cx: &Context<'_, Self>) -> impl IntoElement {
        let pinned = self.workspace.pinned.contains(id);
        let id = id.to_owned();
        activate_control(
            icon_button(
                "pin-thread",
                if pinned { "Unpin" } else { "Pin" },
                icons::PIN,
                if pinned {
                    WebButtonVariant::Soft
                } else {
                    WebButtonVariant::Ghost
                },
                true,
            ),
            true,
            cx,
            move |s, _, cx| {
                s.edit_workspace(
                    |prefs| {
                        if pinned {
                            prefs.pinned.remove(&id);
                        } else {
                            prefs.pinned.insert(id.clone());
                        }
                    },
                    cx,
                );
            },
        )
    }
}
