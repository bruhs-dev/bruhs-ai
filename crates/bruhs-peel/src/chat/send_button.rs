use super::{action, invalid, Action, ComposerCommand, Conversation, Live, Thread};
use crate::{appearance, icons};
use bruhs_models::logic::follow_up::{action_label, action_title, ComposerAction};
use peel::{button, ControlStyle, Rgb, TextStyle, View};

pub(crate) const STOP_GAP: u16 = if cfg!(target_os = "macos") { 6 } else { 4 };
const ACTION_WIDTH: u16 = 72;
const STOP_GLYPH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12"><rect width="12" height="12" rx="3" fill="black"/></svg>"#;

pub(crate) fn stop_control(
    control: View<Action>,
    height: u16,
    icon_only: bool,
) -> (View<Action>, u16) {
    let width = if icon_only {
        height
    } else {
        bruhs_ui::tokens::CONTROL_HEIGHT + STOP_GAP + ACTION_WIDTH
    };
    let surface = appearance::composer().fill;
    let tint = appearance::danger_menu();
    let ink = appearance::danger_text();
    let radius = height / 2;
    let control = control
        .width(width)
        .height(height)
        .background(appearance::overlay(surface, tint, 12))
        .hover_background(appearance::overlay(surface, tint, 22))
        .corner_radius(radius)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(ink),
                ..appearance::small_action()
            },
            radius,
            border: Some(appearance::overlay(surface, tint, 30)),
            svg: Some(STOP_GLYPH),
            svg_size: Some(12),
            icon_only,
            leading: !icon_only,
            text_padding: (!icon_only).then_some((11, 0)),
            svg_spacing: bruhs_ui::controls::SMALL_SVG_SPACING,
            ..Default::default()
        });
    (control, width)
}

fn primary_button(
    label: &str,
    height: u16,
    enabled: bool,
    style: ControlStyle,
) -> (View<Action>, u16) {
    let width = if style.icon_only {
        height
    } else {
        ACTION_WIDTH
    };
    let palette = appearance::prose().palette;
    let surface = appearance::composer().fill;
    let fill = Rgb::from_hex(palette.accent[4]);
    let ink = appearance::theme().window;
    let (fill, ink) = if enabled {
        (fill, ink)
    } else {
        (
            appearance::overlay(surface, fill, 30),
            appearance::composer().placeholder,
        )
    };
    let control = button("send", label, Action::Submit)
        .enabled(enabled)
        .width(width)
        .height(height)
        .background(fill)
        .hover_background(Rgb::from_hex(palette.accent[3]))
        .corner_radius(height / 2)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(ink),
                ..appearance::small_action()
            },
            ..style
        });
    (control, width)
}

fn send_button(height: u16, enabled: bool) -> (View<Action>, u16) {
    primary_button(
        action_label(ComposerAction::Send),
        height,
        enabled,
        ControlStyle {
            icon_only: true,
            svg: Some(appearance::icon(icons::ARROW_UP, "").bytes),
            svg_size: Some(16),
            accessibility_label: Some("Send message".into()),
            ..Default::default()
        },
    )
}

pub(crate) fn disabled_send_button(height: u16) -> View<Action> {
    send_button(height, false).0
}

pub(super) fn text_button(
    label: &str,
    title: &str,
    height: u16,
    enabled: bool,
    fallback_width: u16,
) -> (View<Action>, u16) {
    if !cfg!(target_os = "macos") {
        let control = button("send", label, Action::Submit)
            .enabled(enabled)
            .width(fallback_width)
            .height(height);
        return (control, fallback_width);
    }
    primary_button(
        label,
        height,
        enabled,
        ControlStyle {
            accessibility_label: Some(title.into()),
            ..Default::default()
        },
    )
}

impl Live {
    pub(crate) fn stop_button(&self, thread: &Thread, height: u16) -> Option<View<Action>> {
        let state = self.conversations.get(&thread.key)?;
        if state.running.is_none() || thread.draft.trim().is_empty() {
            return None;
        }
        let control = button("stop", "Stop", Action::Composer(ComposerCommand::Stop));
        let control = if cfg!(target_os = "macos") {
            stop_control(control, height, true).0
        } else {
            control.width(72).height(height)
        };
        Some(control.accessibility("Stop generation"))
    }

    pub fn button(&self, thread: &Thread, height: u16, tight: bool) -> (View<Action>, u16) {
        let state = self.conversations.get(&thread.key);
        let fallback_width = if tight { 86 } else { 105 };
        if state.is_some_and(Conversation::editing) {
            let enabled = !thread.draft.trim().is_empty() && invalid(thread).is_none();
            return text_button(
                "Save",
                "Save queued message",
                height,
                enabled,
                fallback_width,
            );
        }
        let follow_up = super::steer::follow_up(self.follow_up_steer, thread);
        let (command, available) = action(state, thread, follow_up, false);
        let enabled = available
            && invalid(thread).is_none()
            && (command == ComposerAction::Interrupt || self.can_send(thread));
        let label = action_label(command);
        let title = action_title(command);
        match command {
            ComposerAction::Send if cfg!(target_os = "macos") => send_button(height, enabled),
            ComposerAction::Interrupt if cfg!(target_os = "macos") => {
                let control = button("send", label, Action::Submit).enabled(enabled);
                let (control, width) = stop_control(control, height, tight);
                (control.accessibility(title), width)
            }
            _ => text_button(label, title, height, enabled, fallback_width),
        }
    }
}
