use super::*;
use crate::appearance::overlay;
use bruhs_models::{
    agent::{model_label, AgentProvider},
    mobile::{MobileScope, MobileThreadState},
};
use commands::Command;
use outbox::SendState;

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

    fn icon_action(&self, id: Key, title: &str, icon: Raster, action: Action) -> View<Action> {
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
                ..Default::default()
            })
    }

    pub(super) fn phone_header(&self, thread: &MobileThread) -> Vec<View<Action>> {
        let p = crate::appearance::prose_for(self.mode);
        let theme = crate::appearance::theme_for(self.mode);
        let offline = self.outbox.as_ref().is_some_and(|q| q.offline);
        let subtitle = if offline {
            "Offline"
        } else if thread.state != MobileThreadState::Idle || thread.needs_answer {
            Status::of(thread).label()
        } else if thread.project.is_empty() {
            "Thread"
        } else {
            &thread.project
        };
        let mut header = vec![
            spacer().width(10),
            self.icon_action("back", "Back", asset!("chevron-left"), Action::Back),
            column([
                heading("title", &thread.title)
                    .height(21)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            font: p.strong,
                            ..p.body
                        },
                        ..Default::default()
                    }),
                label("status", subtitle)
                    .height(19)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(p.palette.text[3])),
                            ..theme.secondary
                        },
                        ..Default::default()
                    }),
            ])
            .gap(0)
            .padding(4),
        ];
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
            row(header).gap(4).height(48),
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
    ) -> View<Action> {
        let p = crate::appearance::prose_for(self.mode);
        let theme = crate::appearance::theme_for(self.mode);
        let editor = editor(
            "message",
            "Message Bruhs",
            self.keys[&thread.id],
            value,
            Action::Draft,
        )
        .control_style(ControlStyle {
            text: TextStyle { size: 16, ..p.body },
            ..Default::default()
        });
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
            let model_width =
                u16::try_from(name.chars().count().min(18)).expect("bounded title") * 8 + 36;
            actions.push(
                row([
                    button("thread-model", &name, Action::Command(Command::Models))
                        .width(model_width)
                        .height(44)
                        .enabled(ready && thread.state == MobileThreadState::Idle)
                        .control_style(ControlStyle {
                            text: p.body,
                            image: provider_mark(model),
                            accessibility_label: Some(format!("Thread model, {name}")),
                            radius: 22,
                            fill: Some(overlay(
                                theme.surface,
                                Rgb::from_hex(p.palette.text[0]),
                                if theme.dark { 5 } else { 4 },
                            )),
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
        actions.push(self.icon_action(
            "thread-options",
            "Thread options",
            asset!("ellipsis"),
            Action::Prompts(prompts::Edit::Options),
        ));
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
        let body = column([editor, row(actions).gap(4).height(44)])
            .gap(0)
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
            .height(96)
    }
}

impl Inbox {
    pub(super) fn has_read_only_footer(&self) -> bool {
        self.pages.connection.is_some() && !self.pages.allowed(MobileScope::Prompt)
    }

    pub(super) fn access_footer(&self, key: u64) -> View<Action> {
        let p = crate::appearance::prose_for(self.mode);
        let details = button("reply-access", "Read only", Action::ThreadAccess(key))
            .height(44)
            .control_style(ControlStyle {
                text: TextStyle { size: 14, ..p.body },
                image: Some(asset!("lock-keyhole")),
                leading: true,
                trailing_caption: Some((
                    "Details".into(),
                    TextStyle {
                        size: 13,
                        foreground: Some(Rgb::from_hex(p.palette.text[3])),
                        ..p.body
                    },
                )),
                accessory: cfg!(target_os = "ios").then_some((asset!("chevron-right").png, 16)),
                accessibility_label: Some("Read only. View connection details".into()),
                ..Default::default()
            });
        column([
            spacer()
                .height(1)
                .background(Rgb::from_hex(p.palette.surface[2])),
            spacer().height(8),
            row([spacer().width(24), details, spacer().width(24)])
                .gap(0)
                .height(44),
        ])
        .gap(0)
        .height(53)
    }

    pub(super) fn thread_access_view(&self) -> View<Action> {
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
