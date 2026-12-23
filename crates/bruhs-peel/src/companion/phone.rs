use super::*;
use crate::appearance::overlay;
use bruhs_models::{
    agent::{model_label, AgentProvider},
    mobile::{MobileScope, MobileThreadState},
};
use commands::Command;
use outbox::SendState;

pub(super) fn text_scale() -> f64 {
    #[cfg(target_os = "ios")]
    {
        peel::ios_text_scale()
    }
    #[cfg(not(target_os = "ios"))]
    {
        1.
    }
}

pub(super) fn scaled(value: u16) -> u16 {
    scaled_up_to(value, 1.8)
}

pub(super) fn display(value: u16) -> u16 {
    scaled_up_to(value, 2.2)
}

fn scaled_up_to(value: u16, limit: f64) -> u16 {
    use bruhs_models::num::ToIntSaturating;
    (f64::from(value) * text_scale().clamp(1., limit))
        .round()
        .to_u16_saturating()
}

pub(super) fn inline_composer(bounds: Rect) -> bool {
    bounds.height < 280. && bounds.width >= 480.
}

pub(super) fn model_name(model: &str) -> String {
    if model.is_empty() {
        return "Bruhs".into();
    }
    let provider = AgentProvider::for_model(model);
    if provider.model_id(model) == "default" {
        provider.label().to_owned()
    } else {
        model_label(model)
    }
}

fn provider_mark(model: &str) -> Option<Raster> {
    if model.is_empty() {
        Some(asset!("bot"))
    } else {
        rows::logo(AgentProvider::for_model(model))
    }
}

impl Inbox {
    pub(super) fn composer_model(&self) -> (&str, String) {
        let model = match &self.history {
            Some(History::Ready(page)) => page.model(),
            _ => "",
        };
        (model, model_name(model))
    }

    pub(super) fn phone_layout(&self) -> bool {
        cfg!(target_os = "ios") && self.pages.connection.is_some()
    }

    pub(super) fn empty_thread(&self, page: &transcript::Transcript) -> View<Action> {
        let model = page.model();
        let p = crate::appearance::prose_for(self.mode);
        let title = if self.pages.allowed(MobileScope::Prompt) {
            bruhs_ui::tokens::CHAT_HERO_GENERAL
        } else {
            "No messages yet"
        };
        let mut content = vec![
            spacer().height(28),
            label("empty-provider", "")
                .width(34)
                .height(34)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(p.palette.text[2])),
                        ..p.body
                    },
                    image: provider_mark(model),
                    ..Default::default()
                }),
            heading("empty-title", title)
                .height(27)
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: p.heading,
                        size: 19,
                        ..p.body
                    },
                    centered: true,
                    ..Default::default()
                }),
        ];
        if !model.is_empty() {
            let name = model_name(model);
            content.push(
                label("empty-model", name)
                    .height(19)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(p.palette.text[3])),
                            ..p.body
                        },
                        centered: true,
                        ..Default::default()
                    }),
            );
        }
        if let Some(queued) = page.queue_caption() {
            content.push(
                label("computer-queue", queued)
                    .height(24)
                    .control_style(ControlStyle {
                        centered: true,
                        text: crate::appearance::theme_for(self.mode).secondary,
                        ..Default::default()
                    }),
            );
        }
        column(content).gap(12).center_items()
    }

    pub(super) fn icon_action(
        &self,
        id: Key,
        title: &str,
        icon: Raster,
        action: Action,
    ) -> View<Action> {
        let p = crate::appearance::prose_for(self.mode);
        button(id, title, action)
            .height(44)
            .width(44)
            .enabled(!self.commands.busy())
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(p.palette.text[2])),
                    ..p.body
                },
                image: Some(icon),
                icon_only: true,
                svg_size: (text_scale() > 1. && matches!(id, "back" | "refresh"))
                    .then(|| display(16)),
                ..Default::default()
            })
    }

    pub(super) fn phone_header(&self, thread: &MobileThread, bounds: Rect) -> Vec<View<Action>> {
        let p = crate::appearance::prose_for(self.mode);
        let theme = crate::appearance::theme_for(self.mode);
        let offline = self.thread_offline();
        let subtitle = if offline {
            "Offline"
        } else if thread.state != MobileThreadState::Idle || thread.needs_answer {
            Status::of(thread).label()
        } else if thread.project.is_empty() {
            "Thread"
        } else {
            &thread.project
        };
        let inline = inline_composer(bounds);
        let large = self.has_read_only_footer() && !inline && text_scale() > 1.;
        let size = if large { display } else { scaled };
        let labels = [
            heading("title", &thread.title)
                .height(size(21))
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: size(p.body.size),
                        font: p.strong,
                        ..p.body
                    },
                    ..Default::default()
                }),
            label("status", subtitle)
                .height(size(19))
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(p.palette.text[3])),
                        size: size(theme.secondary.size),
                        ..theme.secondary
                    },
                    ..Default::default()
                }),
        ];
        let mut header = vec![
            spacer().width(10),
            self.icon_action("back", "Back", asset!("chevron-left"), Action::Back),
            if inline {
                row(labels).gap(12).center_items()
            } else {
                column(labels)
                    .gap(0)
                    .padding_xy(if large { 0 } else { 4 }, 4)
            },
        ];
        let height = if inline { 44 } else { 8 + size(21) + size(19) };
        if self
            .pages
            .connection
            .as_ref()
            .is_some_and(|c| c.save_pin.is_some())
        {
            let pinned = self.pinned.contains(&thread.id);
            header.push(
                button("pin", if pinned { "Unpin" } else { "Pin" }, Action::Pin)
                    .width(44)
                    .height(44)
                    .enabled(!self.commands.busy())
                    .control_style(ControlStyle {
                        text: p.body,
                        image: Some(asset!("pin")),
                        svg_size: Some(display(16)),
                        icon_only: true,
                        fill: pinned.then_some(theme.selection),
                        radius: 22,
                        ..Default::default()
                    }),
            );
        }
        if self.offers_terminal() && !self.terminal_in_options() {
            header.push(self.icon_action(
                "view-terminal",
                "View active terminal",
                asset!("monitor"),
                Action::Terminal(pages::terminal::Edit::Open),
            ));
        }
        if !offline && self.pages.allowed(MobileScope::Diff) {
            header.push(self.icon_action(
                "view-diff",
                "View diff",
                asset!("file-diff"),
                Action::Changes(changes::Change::Show),
            ));
        }
        if !self.pages.allowed(MobileScope::Prompt)
            || !matches!(self.history, Some(History::Ready(_)))
        {
            header.push(
                self.icon_action("refresh", "Refresh", asset!("refresh-cw"), Action::Refresh)
                    .enabled(!self.reading),
            );
        }
        header.push(spacer().width(10));
        vec![
            spacer().height(2),
            row(header).gap(4).height(height),
            spacer().height(2),
            spacer()
                .height(1)
                .background(Rgb::from_hex(p.palette.surface[2])),
        ]
    }

    pub(super) fn phone_composer(
        &self,
        thread: &MobileThread,
        value: &str,
        writable: bool,
        bounds: Rect,
    ) -> View<Action> {
        use bruhs_models::num::ToIntSaturating;
        let inline = inline_composer(bounds);
        let p = crate::appearance::prose_for(self.mode);
        let theme = crate::appearance::theme_for(self.mode);
        let editor = editor(
            "message",
            "Message Bruhs",
            self.keys[&thread.id],
            value,
            Action::Draft,
        )
        .control_style(self.composer_style(bounds));
        let ready = !self.commands.busy()
            && !self.commands.review
            && !self.commands.loading
            && !self.reading
            && !self.capture.active();
        let device = self
            .pages
            .connection
            .as_ref()
            .is_some_and(|c| c.device_inputs.is_some());
        let mut actions_width = 44 + 48 + 48 * u16::from(device) + 48 * u16::from(writable);
        let mut actions = vec![if device {
            self.icon_action(
                "add-text",
                "Add text file",
                asset!("paperclip"),
                Action::Media(media::Edit::Document),
            )
            .enabled(!self.commands.busy() && !self.capture.active() && !self.commands.loading)
        } else {
            self.icon_action("refresh", "Refresh", asset!("refresh-cw"), Action::Refresh)
                .enabled(!self.commands.busy() && !self.reading)
        }];
        if writable {
            let (model, name) = self.composer_model();
            let picker = self.commands.models_open();
            let model_width =
                u16::try_from(name.chars().count().min(18)).expect("bounded title") * 8 + 36;
            let model_size = scaled(p.body.size).min(18);
            let fallback_width = if model.is_empty() {
                34 + crate::appearance::small_action_width(&format!(" {name}"), model_size)
            } else {
                0
            };
            let preferred = if model.is_empty() {
                fallback_width + 12
            } else if model_size > p.body.size {
                crate::appearance::small_action_width(&name, model_size) + 36
            } else {
                model_width
            };
            let reserved = actions_width + 42 + if inline { 144 } else { 0 };
            let available = bounds.width.to_u16_saturating().saturating_sub(reserved);
            let model_width = preferred.min(available.max(44));
            actions_width += model_width + 4;
            actions.push(
                row([
                    button(
                        "thread-model",
                        &name,
                        Action::Command(if picker {
                            Command::Cancel
                        } else {
                            Command::Models
                        }),
                    )
                    .expanded(picker)
                    .width(model_width)
                    .height(44)
                    .enabled(ready || picker)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: model_size,
                            ..p.body
                        },
                        image: provider_mark(model),
                        icon_only: model_width < fallback_width,
                        accessibility_label: Some(format!("Thread model, {name}")),
                        radius: 22,
                        fill: Some(if picker {
                            theme.selection
                        } else {
                            overlay(
                                theme.surface,
                                Rgb::from_hex(p.palette.text[0]),
                                if theme.dark { 5 } else { 4 },
                            )
                        }),
                        ..Default::default()
                    }),
                    spacer(),
                ])
                .gap(0)
                .height(44),
            );
        } else {
            actions.push(spacer());
        }
        let options = self
            .icon_action(
                "thread-options",
                "Thread options",
                asset!("ellipsis"),
                Action::Prompts(prompts::Edit::Options),
            )
            .expanded(self.options_open());
        actions.push(if self.options_open() {
            options
                .background(overlay(
                    theme.surface,
                    Rgb::from_hex(p.palette.accent[4]),
                    15,
                ))
                .corner_radius(22)
        } else {
            options
        });
        if device {
            let (title, image) = self.capture.control();
            actions.push(
                self.icon_action(
                    "dictation",
                    title,
                    image,
                    Action::Media(media::Edit::Dictate),
                )
                .enabled(
                    !self.commands.busy()
                        && !self.commands.loading
                        && !matches!(
                            self.capture,
                            media::Capture::Picking | media::Capture::Finishing
                        ),
                ),
            );
        }
        if writable {
            let accent = Rgb::from_hex(p.palette.accent[4]);
            let state = self.send_state(&thread.id, value);
            let can_send = self.send_enabled(state, value);
            actions.push(
                button("send", state.label(), Action::Command(Command::Send))
                    .enabled(can_send)
                    .width(44)
                    .height(44)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(theme.surface),
                            ..p.body
                        },
                        image: Some(match state {
                            SendState::Sending => asset!("loader"),
                            SendState::Queued => asset!("check"),
                            SendState::Queue => asset!("clock"),
                            SendState::Send => asset!("arrow-up"),
                        }),
                        icon_only: true,
                        fill: Some(if can_send {
                            accent
                        } else {
                            overlay(theme.surface, accent, 60)
                        }),
                        radius: 22,
                        ..Default::default()
                    }),
            );
        }
        self.composer_surface(bounds, value, editor, actions, actions_width)
    }

    pub(super) fn composer_style(&self, bounds: Rect) -> ControlStyle {
        use bruhs_models::num::ToIntSaturating;
        let font_size = (16. * text_scale()).round().to_u16_saturating();
        let inline = inline_composer(bounds);
        let p = crate::appearance::prose_for(self.mode);
        ControlStyle {
            text: TextStyle {
                size: font_size,
                ..p.body
            },
            text_padding: inline.then_some((5, 22u16.saturating_sub((font_size * 3).div_ceil(5)))),
            ..Default::default()
        }
    }

    pub(super) fn composer_surface(
        &self,
        bounds: Rect,
        value: &str,
        editor: View<Action>,
        actions: Vec<View<Action>>,
        actions_width: u16,
    ) -> View<Action> {
        use bruhs_models::num::ToIntSaturating;
        let style = self.composer_style(bounds);
        let font_size = style.text.size;
        let inline = inline_composer(bounds);
        let (editor, height) = if inline {
            let room = bounds.height.to_u16_saturating().saturating_sub(101);
            let line = (font_size * 11).div_ceil(8);
            (editor, (14 + line).min(room).max(58))
        } else {
            let creation = self.pages.tab == pages::Tab::Create;
            let expanded = bounds.height >= 480. || (creation && bounds.height >= 360.);
            let minimum = if font_size > 20 && expanded { 2 } else { 1 };
            let line_height = (font_size * 5).div_ceil(4).max(1);
            let chrome = 74;
            let reserve = if creation { 210 } else { 190 };
            let room = bounds
                .height
                .to_u16_saturating()
                .saturating_sub(chrome + reserve);
            let limit = (room / line_height).clamp(minimum, 5);
            let width = bounds.width.min(760.) - 48.;
            let lines = if value.len() > 4096 || limit == minimum {
                limit
            } else {
                style
                    .text
                    .wrapped_lines(value, width, usize::from(limit))
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or_else(|| {
                        super::conversation::review_lines(value, width, font_size, limit)
                    })
                    .max(minimum)
            };
            let base = (font_size * 11).div_ceil(8) * minimum;
            let height = chrome + (line_height * lines).max(base).max(22);
            let editor = if lines == limit && lines > minimum {
                let field = editor.control_style(ControlStyle {
                    text_padding: Some((5, 1)),
                    ..style
                });
                column([spacer().height(7), field, spacer().height(7)]).gap(0)
            } else {
                editor
            };
            (editor, height)
        };
        let theme = crate::appearance::theme_for(self.mode);
        let actions = row(actions).gap(4).height(44);
        let body = if inline {
            row([editor, actions.width(actions_width)])
                .center_items()
                .gap(4)
        } else {
            column([editor, actions]).gap(0)
        }
        .padding(6)
        .background(theme.surface)
        .corner_radius(23);
        let ring = if theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let body = column([body])
            .padding(1)
            .background(overlay(theme.surface, ring, 15))
            .corner_radius(24);
        row([spacer().width(12), body, spacer().width(12)])
            .gap(0)
            .height(height)
    }
}

impl Inbox {
    pub(super) fn has_read_only_footer(&self) -> bool {
        self.pages.connection.is_some() && !self.pages.allowed(MobileScope::Prompt)
    }

    pub(super) fn access_footer(&self, key: u64, bounds: Rect) -> View<Action> {
        let p = crate::appearance::prose_for(self.mode);
        let unavailable = "Reply unavailable";
        let title = if self.offline() {
            unavailable
        } else {
            "Read only"
        };
        let size = display(14);
        let caption = display(13);
        let width = (bounds.width.min(760.) - 96.).max(1.);
        let stacked = self.phone_layout()
            && f64::from(
                crate::appearance::small_action_width(title, size)
                    + crate::appearance::small_action_width("Details", caption)
                    + 8,
            ) > width;
        let text = TextStyle { size, ..p.body };
        let height = if stacked {
            let lines = text
                .wrapped_lines(title, width, 3)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(2);
            lines * (size + 6) + caption + size / 2 + 14
        } else {
            (size + 12).max(44)
        };
        let details = button("reply-access", title, Action::ThreadAccess(key))
            .height(height)
            .control_style(ControlStyle {
                text,
                wrap_label: stacked,
                svg_spacing: 8,
                image: Some(asset!("lock-keyhole")),
                leading: true,
                trailing_caption: Some((
                    "Details".into(),
                    TextStyle {
                        size: caption,
                        foreground: Some(Rgb::from_hex(p.palette.text[3])),
                        ..p.body
                    },
                )),
                accessory: cfg!(target_os = "ios").then_some((asset!("chevron-right").png, 16)),
                accessibility_label: Some(format!("{title}. View connection details")),
                ..Default::default()
            });
        column([
            spacer()
                .height(1)
                .background(Rgb::from_hex(p.palette.surface[2])),
            spacer().height(8),
            row([spacer().width(24), details, spacer().width(24)])
                .gap(0)
                .height(height),
        ])
        .gap(0)
        .height(height + 9)
    }

    pub(super) fn reviewing_thread_access(&self) -> bool {
        self.thread_access
            && self.has_read_only_footer()
            && self.opened().is_some()
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.can_read_at(bruhs_models::EpochMs::now().as_millis()))
    }

    pub(super) fn thread_access_view(&self, bounds: Rect) -> View<Action> {
        if let Some(conn) = self
            .pages
            .connection
            .as_ref()
            .filter(|_| self.phone_layout())
        {
            return self.connection_details(bounds, conn);
        }
        let mut rows = Vec::new();
        self.pages.access_rows(&mut rows);
        let header = row([
            self.icon_action("back", "Back", asset!("chevron-left"), Action::Back),
            heading("access-title", "Connection details").height(44),
        ])
        .height(44);
        column([
            header,
            column(rows)
                .gap(6)
                .scroll_y_fit("thread-grants")
                .scroll_label("Connection permissions"),
        ])
        .padding(16)
    }
}
