//! Phone navigation, search and project selection for the paired computer.
use super::directory::Filter;
use super::navigation::{host_title, icon_button};
use super::render::{activate_control, section};
use super::tools::glyph;
use super::*;
use bruhs_ui::{button::Control, icons, zoom::px as scaled};

#[derive(Default)]
pub(super) struct Inbox {
    pub search_open: bool,
    pub choosing_project: bool,
    pub project: Option<String>,
    pub working_collapsed: bool,
}

fn project_name(name: &str) -> &str {
    if name.is_empty() {
        "Without project"
    } else {
        name
    }
}

// At accessibility sizes a row of two filters leaves neither label readable.
pub(super) fn large_type() -> bool {
    bruhs_ui::zoom::zoom() >= 1.5
}

fn chip(id: &'static str, title: &str, dot: Option<Hsla>, open: bool) -> Control {
    web_button(
        id,
        WebButtonVariant::Ghost,
        WebButtonSize::Default,
        ButtonState::Enabled,
    )
    .min_h(px(44.))
    .min_w_0()
    .p_0()
    .rounded_full()
    .child(
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .min_h(px(32.))
            .px(px(11.))
            .border_1()
            .border_color(theme::ring_modal())
            .bg(theme::longan_900())
            .text_color(theme::rambutan_300())
            .when_some(dot, |r, color| {
                r.child(div().flex_none().rounded_full().size(px(7.)).bg(color))
            })
            .child(
                div()
                    .min_w_0()
                    .text_ellipsis()
                    .text_size(scaled(14.).min(px(23.)))
                    .child(title.to_owned()),
            )
            .child(glyph(
                if open {
                    icons::CHEVRON_RIGHT
                } else {
                    icons::CHEVRON_DOWN
                },
                14.,
                theme::rambutan_400(),
            )),
    )
}

impl Companion {
    fn reset_list(&mut self) {
        self.directory_scroll.set_offset(Point::default());
        self.thread_limit = PAGE_SIZE;
    }

    pub(super) fn directory_header(&self, cx: &Context<'_, Self>) -> Div {
        let header = div()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .flex_none()
            .px(px(16.))
            .pt(px(4.))
            .flex()
            .flex_col()
            .gap(px(4.));
        let mut row = div().flex().items_center().gap(px(8.));
        if self.inbox.search_open {
            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .pl(px(12.))
                        .rounded_full()
                        .bg(theme::longan_900())
                        .border_1()
                        .border_color(theme::ring_modal())
                        .child(glyph(icons::SEARCH, 18., theme::rambutan_400()))
                        .child(
                            div().flex_1().min_w_0().child(
                                self.search
                                    .element("Search threads or projects", false)
                                    .bg(transparent_black())
                                    .border_0()
                                    .text_size(scaled(16.).min(px(24.)))
                                    .min_h(px(44.)),
                            ),
                        )
                        .when(!self.search.value(cx).is_empty(), |r| {
                            r.child(activate_control(
                                icon_button(
                                    "clear-search",
                                    "Clear search",
                                    icons::CLOSE,
                                    WebButtonVariant::Ghost,
                                    true,
                                ),
                                true,
                                cx,
                                |s, w, cx| {
                                    s.search.set_value("", w, cx);
                                    s.search.focus(w, cx);
                                    cx.notify();
                                },
                            ))
                        }),
                )
                .child(activate_control(
                    web_button(
                        "cancel-search",
                        WebButtonVariant::Ghost,
                        WebButtonSize::Default,
                        ButtonState::Enabled,
                    )
                    .aria_label("Cancel search")
                    .text_size(scaled(15.).min(px(21.)))
                    .py_0()
                    .min_h(px(44.))
                    .flex_none()
                    .px_1()
                    .text_color(theme::persimmon_400())
                    .child("Cancel"),
                    true,
                    cx,
                    |s, w, cx| {
                        w.blur(cx);
                        s.search.set_value("", w, cx);
                        s.inbox.search_open = false;
                        s.reset_list();
                        cx.notify();
                    },
                ));
        } else {
            let title = match self.filter {
                Filter::Recent => "Threads",
                Filter::Usage => "Usage",
                Filter::Projects => "Projects",
                Filter::Active => "Active",
            };
            row = row
                .child(
                    page_title(title)
                        .flex_1()
                        .min_w_0()
                        .text_size(scaled(24.).min(px(36.))),
                )
                .child(activate_control(
                    icon_button(
                        "search-inbox",
                        "Search threads",
                        icons::SEARCH,
                        WebButtonVariant::Ghost,
                        true,
                    )
                    .rounded_full()
                    .bg(theme::longan_900())
                    .border_1()
                    .border_color(theme::ring_modal()),
                    true,
                    cx,
                    |s, w, cx| {
                        s.inbox.search_open = true;
                        s.inbox.choosing_project = false;
                        s.reset_list();
                        s.search.focus(w, cx);
                        cx.notify();
                    },
                ));
        }
        let name = self.selected.as_ref().map(host_title).unwrap_or_default();
        let status = self.connection_status();
        let host = if status == "Connected" { name } else { status };
        let project = self
            .inbox
            .project
            .as_deref()
            .map_or("All projects", project_name);
        let filters = div()
            .flex()
            .when(large_type(), |f| f.flex_col().items_start())
            .when(!large_type(), |f| f.items_center().gap(px(8.)))
            .child(activate_control(
                chip(
                    "connected",
                    host,
                    Some(if self.online {
                        theme::pandan_300()
                    } else {
                        theme::durian_300()
                    }),
                    false,
                )
                .aria_label(format!("{name}, {status}")),
                true,
                cx,
                Self::back,
            ))
            .child(activate_control(
                chip("filter-project", project, None, self.inbox.choosing_project)
                    .when(!large_type() && self.inbox.project.is_none(), |b| {
                        b.flex_shrink_0().max_w(relative(0.56))
                    })
                    .aria_label(format!("Filter projects, {project}"))
                    .aria_expanded(self.inbox.choosing_project),
                true,
                cx,
                |s, w, cx| {
                    w.blur(cx);
                    s.inbox.choosing_project = !s.inbox.choosing_project;
                    s.reset_list();
                    cx.notify();
                },
            ));
        header.child(row).child(filters)
    }

    pub(super) fn project_choices(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        if self.filter != Filter::Usage {
            pane = pane.child(section("view-section", "Thread view"));
            for (name, mode, icon) in [
                ("Recent", Filter::Recent, icons::CLOCK),
                ("Active", Filter::Active, icons::ACTIVITY),
                ("Group by project", Filter::Projects, icons::FOLDER_TREE),
            ] {
                let item = web_button(
                    name,
                    WebButtonVariant::Ghost,
                    WebButtonSize::Default,
                    ButtonState::Enabled,
                )
                .aria_label(name)
                .min_h(px(48.))
                .w_full()
                .px_2()
                .gap_2()
                .justify_start()
                .child(glyph(icon, 17., theme::rambutan_400()))
                .child(div().min_w_0().flex_1().whitespace_normal().child(name))
                .when(self.filter == mode, |r| {
                    r.child(glyph(icons::CHECK, 18., theme::persimmon_400()))
                });
                pane = pane.child(activate_control(item, true, cx, move |s, _, cx| {
                    s.filter = mode;
                    s.inbox.choosing_project = false;
                    s.reset_list();
                    cx.notify();
                }));
            }
        }
        pane = pane.child(section("project-section", "Projects"));
        let mut projects = std::collections::BTreeMap::new();
        for t in &self.threads {
            *projects.entry(&t.project).or_insert(0usize) += 1;
        }
        for (i, (name, count)) in std::iter::once((None, self.threads.len()))
            .chain(
                projects
                    .into_iter()
                    .map(|(name, n)| (Some(name.clone()), n)),
            )
            .enumerate()
        {
            let title = name.as_deref().map_or("All projects", project_name);
            let selected = self.inbox.project == name;
            let item = web_button(
                ("project-choice", i),
                WebButtonVariant::Ghost,
                WebButtonSize::Default,
                ButtonState::Enabled,
            )
            .aria_label(format!("Show {title}"))
            .w_full()
            .min_h(px(48.))
            .justify_start()
            .px_2()
            .gap_2()
            .child(glyph(icons::FOLDER, 17., theme::rambutan_400()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis()
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .text_color(theme::rambutan_400())
                    .child(count.to_string()),
            )
            .when(selected, |r| {
                r.child(glyph(icons::CHECK, 18., theme::persimmon_400()))
            });
            pane = pane.child(activate_control(item, true, cx, move |s, _, cx| {
                s.inbox.project.clone_from(&name);
                s.inbox.choosing_project = false;
                s.reset_list();
                cx.notify();
            }));
        }
        pane
    }

    pub(super) fn directory_controls(&self, cx: &Context<'_, Self>) -> Div {
        let mut dock = div()
            .flex()
            .flex_1()
            .min_w_0()
            .max_w(px(264.))
            .rounded_full()
            .p(px(4.))
            .bg(theme::longan_900())
            .border_1()
            .border_color(theme::ring_modal());
        for (label, icon, tab) in [
            ("Threads", icons::MESSAGE_SQUARE, Some(Filter::Recent)),
            ("Usage", icons::GAUGE, Some(Filter::Usage)),
            ("Connection details", icons::SETTINGS, None),
        ] {
            let selected = match tab {
                Some(Filter::Recent) => self.filter != Filter::Usage,
                Some(mode) => self.filter == mode,
                None => false,
            };
            let action = web_button(
                label,
                WebButtonVariant::Ghost,
                WebButtonSize::IconDefault,
                ButtonState::Enabled,
            )
            .aria_label(label)
            .when(tab.is_some(), |b| b.role(Role::Tab).aria_selected(selected))
            .flex_1()
            .min_w(px(44.))
            .min_h(px(44.))
            .h(px(48.))
            .p_0()
            .rounded_full()
            .when(selected, |b| b.bg(theme::longan_950()))
            .child(glyph(
                icon,
                24.,
                if selected {
                    theme::persimmon_400()
                } else {
                    theme::rambutan_200()
                },
            ));
            dock = dock.child(activate_control(action, true, cx, move |s, w, cx| {
                w.blur(cx);
                s.inbox.choosing_project = false;
                if let Some(filter) = tab {
                    s.filter = filter;
                    s.reset_list();
                    cx.notify();
                } else {
                    s.show_access(w, cx);
                }
            }));
        }
        let mut row = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .px(px(20.))
            .py(px(8.))
            .child(dock);
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.device.scopes.contains(&MobileScope::LinkedDrafts))
        {
            let enabled = self.allowed(MobileScope::LinkedDrafts);
            row = row.child(activate_control(
                web_button(
                    "new-thread-action",
                    WebButtonVariant::Primary,
                    WebButtonSize::IconDefault,
                    ButtonState::disabled_if(!enabled),
                )
                .aria_label("New thread")
                .rounded_full()
                .p_0()
                .flex_none()
                .min_w(px(56.))
                .min_h(px(56.))
                .size(px(56.))
                .child(glyph(icons::SQUARE_PEN, 24., theme::longan_950())),
                enabled,
                cx,
                |s, w, cx| {
                    w.blur(cx);
                    s.inbox.choosing_project = false;
                    s.new_agent = None;
                    s.creating = true;
                    s.status = None;
                    s.repository.set_value("", w, cx);
                    cx.notify();
                },
            ));
        }
        row
    }
}

pub(super) fn project_mark(project: &str) -> Div {
    let colors = [
        theme::persimmon_400(),
        theme::pandan_300(),
        theme::blueberry_300(),
        theme::durian_300(),
        theme::lychee_300(),
    ];
    let hash = project
        .bytes()
        .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
    let color = colors[hash % colors.len()];
    let edge = scaled(21.).min(px(32.));
    let mark = div()
        .flex_none()
        .size(edge)
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .line_height(edge)
        .text_size(edge * 0.55)
        .font_weight(FontWeight::SEMIBOLD);
    if project.is_empty() {
        mark.bg(theme::longan_900())
            .child(glyph(icons::MESSAGE_SQUARE, 13., theme::rambutan_400()))
    } else {
        mark.bg(color.opacity(0.15))
            .text_color(color)
            .child(bruhs_models::logic::text::project_initials("", project))
    }
}

fn elapsed(start: i64, now: i64) -> String {
    let secs = now.saturating_sub(start).max(0) / 1000;
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs / 60 % 60),
    }
}

// Catalog state takes precedence over the last turn. A previous successful
// reply must never hide a new request for approval or an answer.
pub(super) enum Status {
    Approval,
    Reply,
    Desktop,
    Working,
    Done,
    Failed,
    Stopped,
    Idle,
}

impl Status {
    pub(super) fn of(t: &MobileThread) -> Self {
        match (&t.state, t.needs_answer) {
            (MobileThreadState::NeedsApproval, _) => Self::Approval,
            (_, true) => Self::Reply,
            (MobileThreadState::LaptopAction, _) => Self::Desktop,
            (MobileThreadState::Running, _) => Self::Working,
            (MobileThreadState::Idle, _) => match t.last_turn {
                Some(MobileTurn::Finished) => Self::Done,
                Some(MobileTurn::Failed) => Self::Failed,
                Some(MobileTurn::Stopped) => Self::Stopped,
                _ => Self::Idle,
            },
        }
    }

    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Approval => "Needs approval",
            Self::Reply => "Needs an answer",
            Self::Desktop => "Open on computer",
            Self::Working => "Working",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Idle => "Idle",
        }
    }
}

pub(super) fn status(t: &MobileThread, now: i64) -> Div {
    let status = Status::of(t);
    let (label, color, icon) = match status {
        Status::Approval => ("Approve".into(), theme::durian_300(), icons::SHIELD_CHECK),
        Status::Reply => ("Reply".into(), theme::durian_300(), icons::MESSAGE_QUESTION),
        Status::Desktop => ("Desktop".into(), theme::durian_300(), icons::MONITOR),
        Status::Working => {
            let text = match t.last_turn {
                Some(MobileTurn::Running { started_at_ms })
                    if started_at_ms > 0 && started_at_ms <= now =>
                {
                    format!("Working {}", elapsed(started_at_ms, now))
                }
                _ => status.label().to_owned(),
            };
            (text, theme::blueberry_300(), icons::LOADER)
        }
        Status::Done => (status.label().into(), theme::pandan_300(), icons::CHECK),
        Status::Failed => (
            status.label().into(),
            theme::lychee_300(),
            icons::CIRCLE_ALERT,
        ),
        Status::Stopped => (
            status.label().into(),
            theme::rambutan_400(),
            icons::CIRCLE_ALERT,
        ),
        Status::Idle => (status.label().into(), theme::rambutan_400(), icons::CLOCK),
    };
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(scaled(13.))
        .line_height(scaled(21.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(if icon == icons::CHECK {
            div()
                .size(px(13.))
                .rounded_full()
                .border_1()
                .border_color(color)
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(icon, 10., color))
        } else {
            div().flex().child(glyph(icon, 14., color))
        })
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::elapsed;
    #[test]
    fn working_time_uses_the_current_turn() {
        assert_eq!(elapsed(5000, 14000), "9s");
        assert_eq!(elapsed(5000, 65000), "1m");
        assert_eq!(elapsed(5000, 36_185_000), "10h 3m");
    }
}
