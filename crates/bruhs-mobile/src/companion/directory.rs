use super::navigation::icon_button;
use super::render::{activate_control, button, label};
use super::*;
use bruhs_models::logic::app_link::PromptRepository;
use bruhs_ui::{icons, zoom::px as scaled};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Filter {
    Recent,
    Active,
    Projects,
    Usage,
}
impl Companion {
    fn matches_project(&self, t: &MobileThread) -> bool {
        self.inbox
            .project
            .as_ref()
            .is_none_or(|name| *name == t.project)
    }

    fn in_working_section(&self, t: &MobileThread) -> bool {
        self.filter == Filter::Recent
            && !self.inbox.search_open
            && !self.inbox.choosing_project
            && matches!(super::inbox::Status::of(t), super::inbox::Status::Working)
            && self.matches_project(t)
    }

    pub(super) fn working_section(
        &self,
        max_height: Option<Pixels>,
        cx: &Context<'_, Self>,
    ) -> Option<Div> {
        let mut rows: Vec<_> = self
            .threads
            .iter()
            .filter(|t| self.in_working_section(t))
            .collect();
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|t| {
            (
                !self.workspace.pinned.contains(&t.id),
                std::cmp::Reverse(t.updated_at_ms),
                &t.id,
            )
        });
        let collapsed = self.inbox.working_collapsed;
        let header = web_button(
            "working",
            WebButtonVariant::Ghost,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .aria_label(format!("Working, {}", rows.len()))
        .aria_expanded(!collapsed)
        .min_h(px(44.))
        .px_0()
        .w_full()
        .justify_start()
        .gap_2()
        .text_color(theme::rambutan_400())
        .text_size(scaled(14.))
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
        let usage = self.filter == Filter::Usage;
        if usage {
            pane = pane.child(super::render::section("context-section", "Context window"));
        }
        let mut has_working = false;
        let query = self.search.value(cx).trim().to_lowercase();
        let mut groups = BTreeMap::new();
        for t in &self.threads {
            if !self.matches_project(t) {
                continue;
            }
            if self.in_working_section(t) {
                has_working = true;
                continue;
            }
            if active_only && t.state == MobileThreadState::Idle && !t.needs_answer {
                continue;
            }
            let pinned = self.workspace.pinned.contains(&t.id);
            let state = Self::thread_state(t);
            if !query.split_whitespace().all(|word| {
                [
                    t.title.as_str(),
                    t.project.as_str(),
                    t.model.as_str(),
                    if t.model.is_empty() {
                        ""
                    } else {
                        bruhs_models::agent::AgentProvider::for_model(&t.model).label()
                    },
                    t.branch.as_str(),
                    state,
                    if pinned { "pinned" } else { "" },
                ]
                .iter()
                .any(|part| part.to_lowercase().contains(word))
            }) {
                continue;
            }
            let group = if pinned {
                (0, "Pinned")
            } else if !by_project {
                (1, "Recent")
            } else if t.project.is_empty() {
                (2, "Without project")
            } else {
                (1, t.project.as_str())
            };
            groups.entry(group).or_insert_with(Vec::new).push(t);
        }
        let mut shown = 0;
        let mut list = div().flex().flex_col();
        let mut total: usize = groups.values().map(Vec::len).sum();
        let groups_empty = groups.is_empty();
        let mut groups: Vec<_> = groups.into_iter().collect();
        // Within the project section, keep the most recently used projects first.
        groups.sort_by_key(|((order, _), rows)| {
            (
                *order,
                std::cmp::Reverse(rows.iter().map(|t| t.updated_at_ms).max()),
            )
        });
        for ((order, group), mut rows) in groups {
            if shown >= self.thread_limit {
                break;
            }
            rows.sort_by_key(|t| (std::cmp::Reverse(t.updated_at_ms), &t.id));
            if !by_project {
                for t in rows.into_iter().take(self.thread_limit - shown) {
                    if usage {
                        list = list.child(self.usage_row(t, shown, cx));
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
                    .size(px(17.))
                    .flex_none()
                    .text_color(theme::rambutan_400()),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_ellipsis()
                    .text_size(scaled(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(group.to_owned()),
            )
            .child(
                div()
                    .text_color(theme::rambutan_400())
                    .text_size(scaled(12.))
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
                if self.inbox.project.is_some() || !query.is_empty() {
                    "No matching threads."
                } else if active_only {
                    "No active threads."
                } else {
                    "No threads yet."
                },
            ));
        } else if !self.online && self.catalog_at.is_none() && self.status.is_none() {
            pane = pane.child(super::render::feedback(
                "connecting",
                BannerTone::Info,
                "Connecting to your computer…",
            ));
        }
        // Full-size titles can be taller than the pinned panel. Scroll the two sections together.
        if has_working && super::inbox::large_type() {
            if let Some(section) = self.working_section(None, cx) {
                pane = pane.child(section);
            }
        }
        self.outbox_list(pane, cx)
    }

    fn usage_row(&self, thread: &MobileThread, index: usize, cx: &Context<'_, Self>) -> Div {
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
                    .text_size(scaled(13.))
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
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(scaled(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{:.0}%", meter.percent()))
                        .child(bruhs_ui::composer::context_ring(meter, 23.)),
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
        .child(row);
        super::render::thread_container(index).child(activate_control(
            button,
            true,
            cx,
            move |s, w, cx| s.open_thread(id.clone(), w, cx),
        ))
    }

    pub(super) fn creation_page(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        use bruhs_models::agent::AgentProvider;
        let mut choices = div().flex().flex_col().gap_2();
        for agents in [
            [None, Some(AgentProvider::Codex)],
            [Some(AgentProvider::Claude), Some(AgentProvider::Cursor)],
        ] {
            let mut pair = div().flex().gap_2();
            for agent in agents {
                let name = agent.map_or("Computer default", AgentProvider::label);
                let selected = self.new_agent == agent;
                let mark = agent.map_or(icons::MONITOR, bruhs_ui::composer::provider_logo_path);
                let tint = if selected {
                    theme::persimmon_400()
                } else {
                    theme::rambutan_300()
                };
                let tile = web_button(
                    name,
                    WebButtonVariant::Ghost,
                    WebButtonSize::Default,
                    ButtonState::Enabled,
                )
                .aria_label(name)
                .aria_selected(selected)
                .flex_1()
                .min_w_0()
                .h_auto()
                .p_3()
                .rounded(px(14.))
                .border_1()
                .border_color(if selected { tint } else { theme::longan_800() })
                .bg(if selected {
                    theme::accent_soft()
                } else {
                    theme::longan_900()
                })
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(super::tools::glyph(mark, 22., tint))
                                .when(selected, |r| {
                                    r.child(super::tools::glyph(icons::CHECK, 18., tint))
                                }),
                        )
                        .child(
                            div()
                                .whitespace_normal()
                                .text_size(scaled(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if agent.is_some() { name } else { "Default" }),
                        ),
                );
                pair = pair.child(activate_control(tile, true, cx, move |s, w, cx| {
                    w.blur(cx);
                    s.new_agent = agent;
                    cx.notify();
                }));
            }
            choices = choices.child(pair);
        }
        let host = self
            .selected
            .as_ref()
            .map(super::navigation::host_title)
            .unwrap_or_default();
        pane = pane
            .child(super::render::section("agent-choice", "Choose an agent"))
            .child(choices)
            .child(
                div()
                    .text_size(scaled(13.))
                    .text_color(theme::rambutan_400())
                    .child(format!("Runs on {host}")),
            )
            .child(super::render::section(
                "repository-heading",
                "GitHub repository",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_3()
                    .rounded(px(12.))
                    .bg(theme::longan_900())
                    .border_1()
                    .border_color(theme::ring_modal())
                    .child(super::tools::glyph(
                        icons::FOLDER,
                        18.,
                        theme::rambutan_400(),
                    ))
                    .child(
                        div().flex_1().min_w_0().child(
                            self.repository
                                .element("GitHub repository", false)
                                .bg(transparent_black())
                                .border_0()
                                .min_h(px(theme::TOUCH_TARGET_PT)),
                        ),
                    ),
            )
            .child(
                div()
                    .text_color(theme::rambutan_400())
                    .text_size(scaled(13.))
                    .line_height(relative(1.5))
                    .child(label(
                        "repository-hint",
                        "Leave blank to start without a project.",
                    )),
            );
        if self
            .session
            .as_ref()
            .is_some_and(|s| !s.device.scopes.contains(&MobileScope::LinkedDrafts))
        {
            pane = pane.child(label(
                "create-access",
                "Pair again with Create threads and open linked drafts enabled.",
            ));
        }
        pane
    }
    pub(super) fn create_action(&self, cx: &Context<'_, Self>) -> Div {
        div().px_4().py_2().flex().flex_col().child(button(
            "Create thread",
            true,
            self.allowed(MobileScope::LinkedDrafts),
            cx,
            |s, w, cx| {
                w.blur(cx);
                let raw = s.repository.value(cx);
                let repository = if raw.trim().is_empty() {
                    None
                } else if let Some(repo) = PromptRepository::parse(&raw) {
                    Some(repo)
                } else {
                    s.status = Some((
                        BannerTone::Error,
                        "Enter a GitHub URL or owner/repository.".into(),
                    ));
                    cx.notify();
                    return;
                };
                let link = links::Linked::new_thread(repository, s.new_agent);
                let target = link.target();
                s.linked = Some(link);
                s.creating = false;
                s.catalog_at = None;
                s.status = None;
                s.send(MobileAction::OpenLinkedDraft { target }, cx);
            },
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
