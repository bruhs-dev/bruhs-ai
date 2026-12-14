//! Phone navigation, search and project selection for the paired computer.
use super::directory::Filter;
use super::navigation::{host_title, icon_button};
use super::render::{activate_control, section};
use super::tools::glyph;
use super::*;
use bruhs_ui::{button::Control, icons, zoom::px as scaled};

#[derive(Default)]
pub(super) struct Inbox {
    pub disconnected: bool,
    pub retry_at: Option<std::time::Instant>,
    pub waiting_for_retry: bool,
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

fn selector(id: &'static str, title: &str, icon: Option<&'static str>, open: bool) -> Control {
    web_button(
        id,
        WebButtonVariant::Ghost,
        WebButtonSize::Default,
        ButtonState::Enabled,
    )
    .min_h(px(theme::TOUCH_TARGET_PT))
    .min_w_0()
    .px_0()
    .gap_1()
    .text_color(theme::rambutan_300())
    .when_some(icon, |el, icon| {
        el.child(glyph(icon, theme::ICON_PX, theme::rambutan_400()))
    })
    .child(div().min_w_0().truncate().child(title.to_owned()))
    .child(glyph(
        if open {
            icons::CHEVRON_RIGHT
        } else {
            icons::CHEVRON_DOWN
        },
        theme::ICON_PX,
        theme::rambutan_400(),
    ))
}

impl Companion {
    pub(super) fn reset_list(&mut self) {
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
        let name = self.selected.as_ref().map(host_title).unwrap_or_default();
        if self.waiting_for_computer() {
            let title = if self.filter == Filter::Usage {
                "Usage"
            } else {
                "Threads"
            };
            let computer = selector("connected", name, Some(icons::MONITOR), false)
                .aria_label(format!("Switch computer, {name}"))
                .max_w(relative(if large_type() { 1. } else { 0.58 }))
                .text_color(theme::rambutan_400());
            return header.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .min_h(px(theme::TOUCH_TARGET_PT))
                    .when(large_type(), |row| row.flex_col().items_start())
                    .child(super::navigation::mobile_title(title))
                    .child(activate_control(computer, true, cx, Self::back)),
            );
        }
        if self.filter == Filter::Usage {
            return self.usage_header(header, cx);
        }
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
                        .rounded(scaled(bruhs_ui::button::WEB_BUTTON_RADIUS_PX))
                        .bg(theme::fill())
                        .border_1()
                        .border_color(theme::ring_modal())
                        .child(glyph(icons::SEARCH, theme::ICON_PX, theme::rambutan_400()))
                        .child(
                            div().flex_1().min_w_0().child(
                                self.search
                                    .element("Search threads or projects", false)
                                    .bg(transparent_black())
                                    .border_0()
                                    .text_size(scaled(16.).min(px(24.)))
                                    .min_h(px(theme::TOUCH_TARGET_PT)),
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
                    .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX).min(px(21.)))
                    .py_0()
                    .min_h(px(theme::TOUCH_TARGET_PT))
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
                Filter::Context => "Context",
                Filter::Projects => "Projects",
                Filter::Active => "Active",
            };
            row = row
                .child(super::navigation::mobile_title(title).flex_1().min_w_0())
                .child(activate_control(
                    icon_button(
                        "search-inbox",
                        "Search threads",
                        icons::SEARCH,
                        WebButtonVariant::Ghost,
                        true,
                    ),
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
        if !self.inbox.search_open && self.has_scope(MobileScope::LinkedDrafts) {
            let enabled = self.allowed(MobileScope::LinkedDrafts);
            row = row.child(activate_control(
                icon_button(
                    "new-thread-action",
                    "New thread",
                    icons::SQUARE_PEN,
                    WebButtonVariant::Primary,
                    enabled,
                )
                .rounded_full(),
                enabled,
                cx,
                Self::begin_creation,
            ));
        }
        let status = self.connection_status();
        let host = if status == "Read only" { status } else { name };
        let project = self
            .inbox
            .project
            .as_deref()
            .map_or("All projects", project_name);
        let filters = div()
            .flex()
            .when(large_type(), |f| f.flex_col().items_start())
            .when(!large_type(), |f| {
                f.items_center().justify_between().gap(px(16.))
            })
            .child(activate_control(
                selector("connected", host, Some(icons::MONITOR), false)
                    .aria_label(format!("{name}, {status}")),
                true,
                cx,
                Self::back,
            ))
            .child(activate_control(
                selector("filter-project", project, None, self.inbox.choosing_project)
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
        header
            .child(row)
            .child(filters)
            .when(self.inbox.disconnected, |el| {
                el.child(self.offline_line(cx))
            })
    }

    pub(super) fn project_choices(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        if self.filter != Filter::Usage {
            pane = pane.child(section("view-section", "Thread view"));
            for (name, mode, icon) in [
                ("Recent", Filter::Recent, icons::CLOCK),
                ("Active", Filter::Active, icons::ACTIVITY),
                ("Context", Filter::Context, icons::GAUGE),
                ("Group by project", Filter::Projects, icons::FOLDER_TREE),
            ] {
                let item =
                    bruhs_ui::touch::choice_row(name, name, "", Some(icon), self.filter == mode);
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
            let count_label = if count == 1 {
                "1 thread".into()
            } else {
                format!("{count} threads")
            };
            let item = bruhs_ui::touch::choice_row(
                ("project-choice", i),
                title,
                &count_label,
                Some(icons::FOLDER),
                selected,
            )
            .aria_label(format!("Show {title}"));
            pane = pane.child(activate_control(item, true, cx, move |s, _, cx| {
                s.inbox.project.clone_from(&name);
                s.inbox.choosing_project = false;
                s.reset_list();
                cx.notify();
            }));
        }
        pane
    }

    pub(super) fn active_tab(&self) -> usize {
        if self.access {
            2
        } else if !self.creating && self.filter == Filter::Usage {
            1
        } else {
            0
        }
    }

    pub(super) fn directory_controls(&self, cx: &Context<'_, Self>) -> Div {
        use bruhs_ui::tabs::{TabItem, TabStyle, Tabs};
        let destinations = [
            ("Threads", icons::MESSAGE_SQUARE, Some(Filter::Recent)),
            ("Usage", icons::GAUGE, Some(Filter::Usage)),
            ("Settings", icons::SETTINGS, None),
        ];
        let selected = self.active_tab();
        let view = cx.entity().downgrade();
        let dock = Tabs::new(
            "mobile-navigation",
            "Main navigation",
            TabStyle::Navigation,
            selected,
        )
        .touch_targets()
        .fill()
        .w_full()
        .max_w(px(240.))
        .items(
            destinations
                .iter()
                .enumerate()
                .map(|(i, &(name, icon, _))| {
                    let color = if i == selected {
                        theme::rambutan_100()
                    } else {
                        theme::rambutan_400()
                    };
                    TabItem::new(("mobile-tab", i), name).child(glyph(icon, 23., color))
                }),
        )
        .on_select(move |i, w, cx| {
            let _ = view.update(cx, |s, cx| s.switch_tab(destinations[i].2, w, cx));
        });
        div()
            .flex()
            .justify_center()
            .px_3()
            .pt(px(10.))
            .pb(px(12.))
            .child(dock)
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
    let edge = scaled(32.).min(px(40.));
    let mark = div()
        .flex_none()
        .size(edge)
        .flex()
        .items_center()
        .justify_center()
        .rounded(scaled(bruhs_ui::card::MENU_ROW_RADIUS_PX))
        .line_height(edge)
        .text_size(edge * 0.41)
        .font_weight(FontWeight::SEMIBOLD);
    if project.is_empty() {
        mark.bg(theme::longan_900()).child(glyph(
            icons::MESSAGE_SQUARE,
            theme::ICON_PX,
            theme::rambutan_400(),
        ))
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

pub(super) fn status(t: &MobileThread, now: i64, age: &str) -> Div {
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
        Status::Done | Status::Idle => {
            return div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX))
                .text_color(theme::rambutan_400())
                .when(matches!(status, Status::Done), |el| {
                    el.child(glyph(icons::CHECK, 14., theme::pandan_300()))
                })
                .child(age.to_owned());
        }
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
    };
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
        .line_height(scaled(21.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(glyph(icon, theme::ICON_PX, color))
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
