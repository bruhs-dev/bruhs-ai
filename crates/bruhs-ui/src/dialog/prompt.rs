use super::{centered_dialog_backdrop, dialog_panel};
use crate::actions::CloseOverlays;
use crate::button::{web_button, ButtonState, WebButtonSize, WebButtonVariant};
use crate::press::on_press_view;
use crate::theme::{self, ActiveTheme};
use crate::zoom::px;
use gpui::prelude::*;
use gpui::{
    div, relative, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement,
    KeyDownEvent, PromptButton, PromptHandle, PromptLevel, PromptResponse, Render,
    RenderablePromptHandle, Role, SharedString, Window,
};

pub(crate) fn render_prompt(
    level: PromptLevel,
    title: &str,
    detail: Option<&str>,
    answers: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let prompt = cx.new(|cx| PromptDialog {
        level,
        title: title.to_owned().into(),
        detail: detail.map(|detail| detail.to_owned().into()),
        buttons: answers
            .iter()
            .cloned()
            .map(|answer| (answer, cx.focus_handle()))
            .collect(),
        cancel: answers.iter().position(PromptButton::is_cancel),
        focus: cx.focus_handle(),
    });
    handle.with_view(prompt, window, cx)
}

struct PromptDialog {
    level: PromptLevel,
    title: SharedString,
    detail: Option<SharedString>,
    buttons: Vec<(PromptButton, FocusHandle)>,
    cancel: Option<usize>,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for PromptDialog {}

impl Focusable for PromptDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.buttons
            .get(self.cancel.unwrap_or(0))
            .map_or(&self.focus, |(_, focus)| focus)
            .clone()
    }
}

impl PromptDialog {
    fn respond(index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.refresh();
        cx.emit(PromptResponse(index));
    }

    fn dismiss(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // An alert with one button can be dismissed with Escape. For a
        // choice with no Cancel button, return an out-of-range index.
        let dismiss = if self.buttons.len() == 1 {
            0
        } else {
            usize::MAX
        };
        Self::respond(self.cancel.unwrap_or(dismiss), window, cx);
    }

    fn handle_key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt || modifiers.control || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.dismiss(window, cx),
            "tab" => {
                let count = self.buttons.len();
                if count > 0 {
                    let step = if modifiers.shift { count - 1 } else { 1 };
                    let next = self
                        .buttons
                        .iter()
                        .position(|(_, focus)| focus.is_focused(window))
                        .map_or(0, |index| (index + step) % count);
                    self.buttons[next].1.focus(window, cx);
                }
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn button_variant(&self, answer: &PromptButton) -> WebButtonVariant {
        if answer.is_cancel() {
            WebButtonVariant::Ghost
        } else if self.cancel.is_some() && self.level != PromptLevel::Info {
            WebButtonVariant::Destructive
        } else {
            WebButtonVariant::Primary
        }
    }
}

impl Render for PromptDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let role = if self.level == PromptLevel::Info {
            Role::Dialog
        } else {
            Role::AlertDialog
        };
        let card = dialog_panel("bruhs-prompt", self.title.clone(), role, cx)
            .debug_selector(|| "bruhs-prompt".into())
            .when_some(self.detail.clone(), |card, detail| {
                card.aria_description(detail)
            })
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseOverlays, window, cx| {
                this.dismiss(window, cx);
            }))
            .on_key_down(cx.listener(|this, event, window, cx| this.handle_key(event, window, cx)))
            .w(px(384.0))
            .max_h(relative(1.0))
            .p(px(super::DIALOG_PADDING_PX))
            .gap(px(16.0))
            .child(
                div()
                    .id("prompt-message")
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.title.clone()),
                    )
                    .when_some(self.detail.clone(), |el, detail| {
                        el.child(
                            div()
                                .text_size(px(13.0))
                                .text_color(theme::rambutan_300())
                                .child(detail),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(8.0))
                    .children(
                        self.buttons
                            .iter()
                            .enumerate()
                            .map(|(index, (answer, focus))| {
                                let label = answer.label().clone();
                                on_press_view(
                                    web_button(
                                        ("prompt-button", index),
                                        self.button_variant(answer),
                                        WebButtonSize::Small,
                                        ButtonState::Enabled,
                                    )
                                    .debug_selector(move || format!("bruhs-prompt-button-{index}"))
                                    .track_focus(focus)
                                    .aria_label(label.clone())
                                    .child(label),
                                    cx,
                                    move |_, window, cx| Self::respond(index, window, cx),
                                )
                            }),
                    ),
            );
        centered_dialog_backdrop("bruhs-prompt-backdrop")
            .text_color(cx.theme().popover_foreground)
            .font_family(cx.theme().font_family.clone())
            .child(card)
    }
}

#[cfg(test)]
mod tests;
