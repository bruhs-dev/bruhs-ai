//! Composer tools that act on the current pairing. Existing threads keep the
//! model chosen on the computer, even when another provider is selected for a new one.
use super::navigation::icon_button;
use super::render::{activate_control, button};
use super::*;
use bruhs_models::agent::{model_label, AgentProvider};
use bruhs_ui::{composer, icons, zoom::px as scaled};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tray {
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
            let mut items = div()
                .id("saved-list")
                .overflow_y_scroll()
                .max_h(px(180.))
                .flex()
                .flex_col();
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
                    .min_h(px(44.))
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
            panel = panel.child(items);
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

    fn tray_panel(&self, tray: Tray, model: &str, cx: &Context<'_, Self>) -> Div {
        let title = match tray {
            Tray::Saved => "Saved prompts",
            Tray::Model => "Thread model",
        };
        let panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(16.))
            .border_1()
            .border_color(theme::ring_modal())
            .bg(theme::longan_900())
            .px_3()
            .pb_3()
            .text_size(scaled(14.))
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
        if tray == Tray::Saved {
            return self.saved_prompts(panel, cx);
        }
        let mut panel = panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(provider_mark(model, 20.))
                    .child(div().flex_1().min_w_0().child(if model.is_empty() {
                        "Computer default".to_owned()
                    } else {
                        model_name(model)
                    })),
            )
            .child(
                div()
                    .text_color(theme::rambutan_400())
                    .child("To change this thread’s model, open it on your computer."),
            );
        if self.allowed(MobileScope::LinkedDrafts) {
            panel = panel.child(button(
                "New thread with another agent",
                false,
                true,
                cx,
                |s, w, cx| {
                    s.tray = None;
                    s.back(w, cx);
                    s.creating = true;
                    s.new_agent = None;
                    s.repository.set_value("", w, cx);
                    cx.notify();
                },
            ));
        }
        panel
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
            icon_button(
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
        let saved = activate_control(
            icon_button(
                "bookmarks",
                "Saved prompts",
                icons::BOOKMARK,
                WebButtonVariant::Ghost,
                true,
            )
            .aria_expanded(self.tray == Some(Tray::Saved))
            .when(self.tray == Some(Tray::Saved), |el| {
                el.bg(theme::fill_hover())
            }),
            true,
            cx,
            |s, w, cx| s.toggle_tray(Tray::Saved, w, cx),
        );
        let chip = activate_control(
            web_button(
                "model",
                WebButtonVariant::Ghost,
                WebButtonSize::Default,
                ButtonState::Enabled,
            )
            .aria_label(format!("Thread model, {label}"))
            .aria_expanded(self.tray == Some(Tray::Model))
            .min_w_0()
            .px_1()
            .gap(px(6.))
            .min_h(px(44.))
            .rounded(px(8.))
            .child(provider_mark(model, 16.))
            .child(
                div()
                    .min_w_0()
                    .text_ellipsis()
                    .font_family(theme::UI_SMALL_FONT_FAMILY)
                    .text_size(scaled(12.))
                    .text_color(theme::rambutan_300())
                    .child(label),
            ),
            true,
            cx,
            |s, w, cx| s.toggle_tray(Tray::Model, w, cx),
        );
        let tools = div()
            .flex()
            .items_center()
            .px(px(5.))
            .pb(px(4.))
            .child(attach)
            .child(saved)
            .child(div().flex_1().min_w_0().flex().justify_end().child(chip))
            .child(self.dictate_button(cx))
            .child(self.prompt_control(cx));
        let focused = self.draft.focus_handle(cx).is_focused(window);
        let field = match &self.draft {
            TextField::Area(state) => composer::composer_textarea(state, "Message Bruhs")
                .text_size(scaled(16.))
                .min_h(px(44.))
                .into_any_element(),
            TextField::Line(_) => self
                .draft
                .element("Message Bruhs", false)
                .into_any_element(),
        };
        if let Some(tray) = self.tray {
            footer = footer.child(self.tray_panel(tray, model, cx));
        }
        if !self.can_send_now() && self.pending.is_none() && !self.draft.value(cx).trim().is_empty()
        {
            footer = footer.child(
                div()
                    .text_size(scaled(13.))
                    .text_color(theme::rambutan_400())
                    .child("Queued replies send when the connection is ready."),
            );
        }
        footer.child(
            composer::composer_surface(focused)
                .child(field)
                .child(tools),
        )
    }
}
