use super::render::activate_control;
use super::*;
use bruhs_ui::{button::Control, icons, zoom::px as scaled};

pub(super) fn icon_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: &'static str,
    variant: WebButtonVariant,
    enabled: bool,
) -> Control {
    web_button(
        id,
        variant,
        WebButtonSize::IconDefault,
        ButtonState::disabled_if(!enabled),
    )
    .aria_label(label.into())
    .min_w(px(theme::TOUCH_TARGET_PT))
    .min_h(px(theme::TOUCH_TARGET_PT))
    .size(px(theme::TOUCH_TARGET_PT))
    .flex_none()
    .p_0()
    .rounded(px(12.))
    .child(svg().path(icon).size(px(20.)).text_color(match variant {
        WebButtonVariant::Primary => theme::longan_950(),
        WebButtonVariant::Soft => theme::accent_soft_text(),
        _ => theme::rambutan_300(),
    }))
}

pub(super) fn host_title(host: &Host) -> &str {
    if host.name != host.origin && !host.name.is_empty() {
        return &host.name;
    }
    let address = host.origin.trim_end_matches('/');
    let address = address.split_once("://").map_or(address, |(_, host)| host);
    if host.pin.is_some() {
        let host = address.strip_suffix(":7411").unwrap_or(address);
        host.strip_suffix(".local").unwrap_or(host)
    } else {
        address
    }
}

pub(super) fn list_item(
    id: SharedString,
    title: &str,
    detail: &str,
    icon: &'static str,
    enabled: bool,
) -> Control {
    web_button(
        id,
        WebButtonVariant::Ghost,
        WebButtonSize::Default,
        ButtonState::disabled_if(!enabled),
    )
    .aria_label(format!("{title}, {detail}"))
    .w_full()
    .min_h(px(theme::TOUCH_TARGET_PT))
    .px_3()
    .py_3()
    .gap_3()
    .rounded(px(12.))
    .bg(theme::longan_900())
    .h_auto()
    .child(
        svg()
            .path(icon)
            .size(px(19.))
            .flex_none()
            .text_color(theme::rambutan_300()),
    )
    .child(
        div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(scaled(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_normal()
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .text_size(scaled(13.))
                    .text_color(theme::rambutan_400())
                    .whitespace_normal()
                    .child(detail.to_owned()),
            ),
    )
    .child(
        svg()
            .path(icons::CHEVRON_RIGHT)
            .size(px(16.))
            .flex_none()
            .text_color(theme::rambutan_400()),
    )
}

impl Companion {
    pub(super) fn is_directory(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|h| h.authority == Authority::Desktop)
            && !self.creating
            && !self.access
            && self.linked.is_none()
            && self.text.is_none()
            && self.thread.is_none()
    }

    pub(super) fn show_access(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        w.blur(cx);
        self.tray = None;
        self.speech.cancel();
        self.access = true;
        self.removal = None;
        cx.notify();
    }

    pub(super) fn connection_status(&self) -> &'static str {
        if !self.online {
            if self.status.is_none() && self.catalog_at.is_none() {
                "Connecting"
            } else {
                "Offline"
            }
        } else if self.session.as_ref().is_some_and(|s| {
            s.device.scopes.len() == 1 && s.device.scopes.contains(&MobileScope::Read)
        }) {
            "Read only"
        } else {
            "Connected"
        }
    }
    pub(super) fn navigation(&self, cx: &Context<'_, Self>) -> Div {
        if self.is_directory() {
            return self.directory_header(cx);
        }
        let tasks = self
            .selected
            .as_ref()
            .is_some_and(|h| h.authority == Authority::Tasks)
            && !self.access
            && self.task_id.is_none()
            && self.task_form.is_none();
        let mut bar = div()
            .flex()
            .items_center()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .gap_2()
            .px(px(14.))
            .py_1()
            .flex_shrink_0()
            .child(activate_control(
                icon_button(
                    "back",
                    if tasks { "Connections" } else { "Back" },
                    if tasks {
                        icons::MONITOR
                    } else {
                        icons::CHEVRON_LEFT
                    },
                    WebButtonVariant::Ghost,
                    true,
                )
                .rounded_full()
                .bg(theme::longan_900()),
                true,
                cx,
                Self::back,
            ));
        if tasks {
            let name = self.selected.as_ref().map(host_title).unwrap_or_default();
            let status = self.connection_status();
            let subtitle = div()
                .id("connected")
                .role(Role::Label)
                .aria_label(format!("{name}, {status}"))
                .flex()
                .items_center()
                .gap_2()
                .text_size(scaled(12.))
                .text_color(theme::rambutan_400())
                .child(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .flex_none()
                        .bg(if self.online {
                            theme::pandan_300()
                        } else {
                            theme::durian_300()
                        }),
                )
                .child(div().min_w_0().text_ellipsis().child(name.to_owned()))
                .when(status != "Connected", |row| {
                    row.child(div().flex_none().child(status))
                });
            bar = bar
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(page_title("Tasks").text_size(scaled(20.)))
                        .child(subtitle),
                )
                .child(activate_control(
                    icon_button(
                        "access",
                        "Connection details",
                        icons::SETTINGS,
                        WebButtonVariant::Ghost,
                        true,
                    ),
                    true,
                    cx,
                    Self::show_access,
                ));
        } else if let Some(s) = self
            .thread
            .as_ref()
            .filter(|_| !self.access && self.text.is_none() && self.linked.is_none())
        {
            let t = &s.thread;
            bar = bar.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("thread-title")
                            .role(Role::Heading)
                            .aria_label(t.title.clone())
                            .text_ellipsis()
                            .text_size(scaled(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t.title.clone()),
                    )
                    .child(
                        div()
                            .text_ellipsis()
                            .text_size(scaled(12.))
                            .text_color(theme::rambutan_400())
                            .child(if !self.online {
                                "Offline".to_owned()
                            } else if t.state != MobileThreadState::Idle || t.needs_answer {
                                Self::thread_state(t).to_owned()
                            } else if t.project.is_empty() {
                                "Thread".to_owned()
                            } else {
                                t.project.clone()
                            }),
                    ),
            );
            let mut actions = div()
                .flex()
                .items_center()
                .flex_none()
                .rounded_full()
                .bg(theme::longan_900())
                .child(self.pin_button(&t.id, cx));
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.device.scopes.contains(&MobileScope::Diff))
            {
                actions = actions.child(activate_control(
                    icon_button(
                        "view-diff",
                        "View diff",
                        icons::FILE_DIFF,
                        WebButtonVariant::Ghost,
                        true,
                    ),
                    true,
                    cx,
                    |s, _, cx| s.read_page(Source::Diff, 0, None, vec![], cx),
                ));
            }
            bar = bar.child(actions);
        } else {
            let title = if self.access {
                "Connection details"
            } else if self.creating {
                "New thread"
            } else if let Some(r) = &self.text {
                match r.source {
                    Source::Diff => "Changes",
                    Source::Message(..) => "Full message",
                    Source::QuestionLink(..) => "Preview",
                }
            } else if self.task_form.is_some() {
                "New task"
            } else if self.task_id.is_some() {
                "Task"
            } else if self.linked.as_ref().is_some_and(|l| l.from_new_thread) {
                "New thread"
            } else {
                "Review linked draft"
            };
            bar = bar.child(page_title(title).text_size(scaled(17.)).min_w_0());
        }
        div()
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme::longan_800())
            .child(bar)
    }
}
