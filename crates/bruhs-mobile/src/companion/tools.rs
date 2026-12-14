//! Composer tools for the selected conversation.
use super::navigation::icon_button;
use super::render::{activate_control, button};
use super::*;
use bruhs_models::agent::{model_label, AgentProvider};
use bruhs_ui::{composer, icons, scroll::ScrollableElement, zoom::px as scaled};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tray {
    Options,
    Saved,
    Model,
}

pub(super) fn glyph(path: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub(super) fn provider_mark(model: &str, size: f32) -> Svg {
    let path = if model.is_empty() {
        icons::BOT
    } else {
        composer::provider_logo_path(AgentProvider::for_model(model))
    };
    glyph(path, size, theme::rambutan_300())
}

pub(super) fn model_name(model: &str) -> String {
    if model.is_empty() {
        return String::new();
    }
    let provider = AgentProvider::for_model(model);
    if provider.model_id(model) == "default" {
        return provider.label().to_owned();
    }
    model_label(model)
}

impl Companion {
    fn toggle_tray(&mut self, tray: Tray, w: &mut Window, cx: &mut Context<'_, Self>) {
        w.blur(cx);
        self.tray = (self.tray != Some(tray)).then_some(tray);
        if self.tray == Some(Tray::Model) {
            self.load_models(cx);
        }
        cx.notify();
    }

    fn saved_prompts(&self, mut panel: Div, cx: &Context<'_, Self>) -> Div {
        let draft = self.draft.value(cx);
        let saved = &self.workspace.saved_prompts;
        let present = saved.iter().any(|s| s == draft.trim());
        if saved.is_empty() {
            panel = panel.child(
                div()
                    .text_color(theme::rambutan_400())
                    .child("Save a draft to reuse it in chats on this computer."),
            );
        } else {
            let mut items = div().max_h(px(180.)).flex().flex_col();
            for (i, prompt) in saved.iter().enumerate() {
                let text = prompt.clone();
                let insert = activate_control(
                    web_button(
                        ("insert-saved", i),
                        WebButtonVariant::Ghost,
                        WebButtonSize::Default,
                        ButtonState::Enabled,
                    )
                    .flex_1()
                    .min_w_0()
                    .min_h(px(theme::TOUCH_TARGET_PT))
                    .justify_start()
                    .px_1()
                    .aria_label(format!(
                        "Insert {}",
                        text.chars().take(80).collect::<String>()
                    ))
                    .child(
                        div()
                            .text_ellipsis()
                            .min_w_0()
                            .child(text.lines().next().unwrap_or_default().to_owned()),
                    ),
                    true,
                    cx,
                    move |s, w, cx| {
                        s.tray = None;
                        s.append_context(&text, w, cx);
                        s.draft.focus(w, cx);
                    },
                );
                let remove = activate_control(
                    icon_button(
                        ("remove-saved", i),
                        "Remove saved prompt",
                        icons::CLOSE,
                        WebButtonVariant::Ghost,
                        true,
                    ),
                    true,
                    cx,
                    move |s, _, cx| {
                        s.edit_workspace(
                            |ws| {
                                if i < ws.saved_prompts.len() {
                                    ws.saved_prompts.remove(i);
                                }
                            },
                            cx,
                        );
                    },
                );
                items = items.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .child(insert)
                        .child(remove),
                );
            }
            panel = panel.child(items.overflow_y_scrollbar().id("saved-list"));
        }
        panel.child(button(
            if present {
                "Draft saved"
            } else {
                "Save current draft"
            },
            false,
            !present && !draft.trim().is_empty(),
            cx,
            |s, _, cx| {
                let value = s.draft.value(cx).trim().to_owned();
                if !value.is_empty() && !s.workspace.saved_prompts.contains(&value) {
                    s.edit_workspace(|ws| ws.saved_prompts.insert(0, value), cx);
                }
            },
        ))
    }

    fn tray_panel(&self, tray: Tray, cx: &Context<'_, Self>) -> Div {
        let title = match tray {
            Tray::Options => "Thread options",
            Tray::Saved => "Saved prompts",
            Tray::Model => "Thread model",
        };
        let panel = bruhs_ui::card::card(bruhs_ui::card::CardVariant::Subtle)
            .p_2()
            .pt_0()
            .flex()
            .flex_col()
            .gap_1()
            .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(activate_control(
                        icon_button(
                            "close-tray",
                            "Close panel",
                            icons::CLOSE,
                            WebButtonVariant::Ghost,
                            true,
                        ),
                        true,
                        cx,
                        |s, _, cx| {
                            s.tray = None;
                            cx.notify();
                        },
                    )),
            );
        if tray == Tray::Options {
            return panel
                .child(activate_control(
                    bruhs_ui::touch::menu_row("saved-prompts", icons::BOOKMARK, "Saved prompts"),
                    true,
                    cx,
                    |s, w, cx| s.toggle_tray(Tray::Saved, w, cx),
                ))
                .when(self.allowed(MobileScope::Terminal), |el| {
                    el.child(activate_control(
                        bruhs_ui::touch::menu_row(
                            "terminal",
                            icons::SQUARE_TERMINAL,
                            "View active terminal",
                        ),
                        true,
                        cx,
                        |s, w, cx| {
                            s.tray = None;
                            s.cancel();
                            s.watch_terminal(w, cx);
                        },
                    ))
                });
        }
        if tray == Tray::Saved {
            return self.saved_prompts(panel, cx);
        }
        panel.child(
            self.model_picker(div().flex().flex_col(), cx)
                .max_h(px(230.))
                .overflow_y_scrollbar()
                .id("thread-models"),
        )
    }
    pub(super) fn compose_panel(
        &self,
        mut footer: Div,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let model = self
            .thread
            .as_ref()
            .map(|t| t.model.as_str())
            .unwrap_or_default();
        let label = if model.is_empty() {
            "Bruhs".to_owned()
        } else {
            model_name(model)
        };
        let attach = activate_control(
            bruhs_ui::touch::round_button(
                "add-text",
                "Add text file",
                icons::PAPERCLIP,
                WebButtonVariant::Ghost,
                true,
            ),
            true,
            cx,
            |s, _, cx| {
                s.tray = None;
                s.attach_text(cx)
            },
        );
        let options = activate_control(
            bruhs_ui::touch::round_button(
                "options",
                "Thread options",
                icons::ELLIPSIS,
                WebButtonVariant::Ghost,
                true,
            )
            .aria_expanded(self.tray == Some(Tray::Options))
            .when(self.tray == Some(Tray::Options), |el| {
                el.bg(theme::selection())
            }),
            true,
            cx,
            |s, w, cx| s.toggle_tray(Tray::Options, w, cx),
        );
        let logo = if model.is_empty() {
            icons::BOT
        } else {
            composer::provider_logo_path(AgentProvider::for_model(model))
        };
        let chip = activate_control(
            bruhs_ui::touch::model_button(
                "model",
                format!("Thread model, {label}"),
                &label,
                logo,
                self.tray == Some(Tray::Model),
            ),
            true,
            cx,
            |s, w, cx| s.toggle_tray(Tray::Model, w, cx),
        );
        if let Some(tray) = self.tray {
            footer = footer.child(self.tray_panel(tray, cx));
        }
        if !self.can_send_now() && self.pending.is_none() && !self.draft.value(cx).trim().is_empty()
        {
            footer = footer.child(
                div()
                    .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                    .text_color(theme::rambutan_400())
                    .child("Queued replies send when the connection is ready."),
            );
        }
        footer.child(bruhs_ui::touch::composer_surface(
            self.draft.focus_handle(cx).is_focused(window),
            self.composer_field("Message Bruhs", false),
            attach,
            chip,
            Some(options),
            self.dictate_button(cx),
            self.prompt_control(cx),
        ))
    }

    pub(super) fn composer_field(&self, label: &'static str, compact: bool) -> AnyElement {
        match &self.draft {
            TextField::Area(state) => composer::composer_textarea(state, label)
                .text_size(scaled(16.))
                .when(compact, |field| {
                    field.editor_padding(Edges {
                        top: px(10.),
                        right: px(2.),
                        bottom: px(10.),
                        left: px(6.),
                    })
                })
                .min_h(px(theme::TOUCH_TARGET_PT))
                .into_any_element(),
            TextField::Line(_) => self.draft.element(label, false).into_any_element(),
        }
    }
}

impl Companion {
    pub(super) fn watch_terminal(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.has_scope(MobileScope::Terminal) {
            self.text = None;
            return;
        }
        let Some(client) = self.client() else { return };
        let control = self.has_scope(MobileScope::TerminalInput);
        self.terminal_text.set_value("", w, cx);
        self.show_reader(
            Reader {
                source: Source::Terminal,
                previous: vec![],
                page: MobileTextPage {
                    text: "Connecting…".into(),
                    offset: 0,
                    next_offset: None,
                    revision: String::new(),
                    source_truncated: false,
                },
            },
            w,
            cx,
        );
        let generation = self.generation;
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        self.runtime.spawn(async move {
            client.watch_terminal(control, tx).await;
        });
        self.feed = Some(cx.spawn(async move |this, cx| loop {
            let update = rx.recv().await;
            let keep = this.update_in(cx, |this, w, cx| {
                if generation != this.generation {
                    return false;
                }
                let Some(Reader {
                    source: Source::Terminal,
                    page,
                    ..
                }) = &mut this.text
                else {
                    return false;
                };
                cx.notify();
                if let Some(Ok(screen)) = update {
                    use bruhs_mobile_client::client::TerminalDisplay;
                    let (id, text) = match screen {
                        Some(TerminalDisplay::Controller(v)) => (v.session.to_string(), v.text),
                        Some(TerminalDisplay::Observer(text)) => (String::new(), text),
                        None => (
                            String::new(),
                            "No active terminal fits the mobile screen limit.".into(),
                        ),
                    };
                    if page.revision != id {
                        this.terminal_text.set_value("", w, cx);
                    }
                    page.revision = id;
                    page.text = text;
                    return true;
                }
                page.revision.clear();
                this.terminal_text.set_value("", w, cx);
                page.text = "Terminal disconnected.".into();
                this.feed = None;
                this.retry_feed = Some(std::time::Instant::now());
                if matches!(
                    update,
                    Some(Err(bruhs_mobile_client::client::FeedError::Revoked))
                ) {
                    this.text = None;
                    this.refresh(w, cx);
                }
                false
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        }));
    }
}

impl Companion {
    pub(super) fn terminal_controls(&self, session: Uuid, cx: &Context<'_, Self>) -> Div {
        use TerminalInput as Key;
        let enabled = self.allowed(MobileScope::TerminalInput)
            && self.operation.is_none()
            && self.feed.is_some();
        let mut row = div().flex().flex_wrap().gap_2().child(button(
            "Send text",
            true,
            enabled,
            cx,
            move |s, w, cx| {
                let text = s.terminal_text.value(cx);
                s.terminal_key(session, Key::Text(text.to_string()), w, cx);
            },
        ));
        for (label, key) in [
            ("Enter", Key::Enter),
            ("Tab", Key::Tab),
            ("Backspace", Key::Backspace),
            ("Esc", Key::Escape),
            ("Ctrl+C", Key::Interrupt),
            ("↑", Key::Up),
            ("↓", Key::Down),
            ("←", Key::Left),
            ("→", Key::Right),
        ] {
            row = row.child(button(label, false, enabled, cx, move |s, w, cx| {
                s.terminal_key(session, key.clone(), w, cx)
            }));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.terminal_text.element("Terminal input", !enabled))
            .child(row)
    }
    fn terminal_key(
        &mut self,
        session: Uuid,
        input: TerminalInput,
        w: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.operation.is_some()
            || !self.allowed(MobileScope::TerminalInput)
            || self.feed.is_none()
            || !self.text.as_ref().is_some_and(|v| {
                matches!(v.source, Source::Terminal) && v.page.revision == session.to_string()
            })
        {
            return;
        }
        if !input.valid() {
            self.status = Some((
                BannerTone::Warning,
                "Enter up to 4096 bytes without control characters.".into(),
            ));
            cx.notify();
            return;
        }
        let Some(client) = self.client() else { return };
        let Some(info) = self.session.take() else {
            return;
        };
        if matches!(input, TerminalInput::Text(_)) {
            self.terminal_text.set_value("", w, cx);
        }
        let cmd = MobileCommand {
            id: Uuid::new_v4(),
            sequence: info.next_sequence,
            action: MobileAction::TerminalInput { session, input },
        };
        // Terminal input is transient. Never write command text to the vault or retry it.
        self.run(
            cx,
            async move { client.command(&cmd).await },
            |this, receipt, w, cx| {
                this.status = match receipt.outcome {
                    MobileCommandOutcome::Accepted { .. } => None,
                    MobileCommandOutcome::Rejected { reason } => Some((BannerTone::Error, reason)),
                    _ => Some((
                        BannerTone::Warning,
                        "Input delivery is uncertain. Check the terminal before continuing.".into(),
                    )),
                };
                this.refresh(w, cx);
            },
        );
    }
}
