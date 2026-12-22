use super::{action, invalid, Action, Conversation, Live, Thread};
use bruhs_models::logic::follow_up::{action_label, ComposerAction};
use peel::{button, View};

pub(crate) fn disabled_send_button(height: u16) -> View<Action> {
    use crate::{appearance, icons};
    use peel::{ControlStyle, Rgb, TextStyle};
    let theme = appearance::theme();
    let fill = Rgb::from_hex(appearance::prose().palette.accent[4]);
    button("send", action_label(ComposerAction::Send), Action::Submit)
        .enabled(false)
        .width(height)
        .height(height)
        .background(appearance::overlay(theme.surface, fill, 30))
        .corner_radius(height / 2)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(appearance::overlay(theme.surface, theme.window, 30)),
                ..appearance::small_action()
            },
            icon_only: true,
            svg: Some(appearance::icon(icons::ARROW_UP, "").bytes),
            svg_size: Some(16),
            accessibility_label: Some("Send message".into()),
            ..Default::default()
        })
}

impl Live {
    pub fn button(&self, thread: &Thread, height: u16, tight: bool) -> (View<Action>, u16) {
        let text_width = if !tight {
            105
        } else if cfg!(target_os = "macos") {
            72
        } else {
            86
        };
        let state = self.conversations.get(&thread.key);
        if state.is_some_and(Conversation::editing) {
            let enabled = !thread.draft.trim().is_empty() && invalid(thread).is_none();
            return (
                button("send", "Save", Action::Submit)
                    .enabled(enabled)
                    .width(text_width)
                    .height(height),
                text_width,
            );
        }
        let follow_up = super::steer::follow_up(self.follow_up_steer, thread);
        let (command, available) = action(state, thread, follow_up, false);
        let enabled = available
            && invalid(thread).is_none()
            && (command == ComposerAction::Interrupt || self.can_send(thread));
        if !cfg!(target_os = "macos") {
            let control = button("send", action_label(command), Action::Submit)
                .enabled(enabled)
                .height(height);
            return (control.width(text_width), text_width);
        }
        mac_composer_button("send", Action::Submit, command, enabled, height, tight)
    }
}

pub(crate) fn mac_composer_button(
    key: peel::Key,
    action: Action,
    command: ComposerAction,
    enabled: bool,
    height: u16,
    tight: bool,
) -> (View<Action>, u16) {
    let control = button(key, action_label(command), action)
        .enabled(enabled)
        .height(height);
    use crate::{appearance, icons};
    use peel::{ControlStyle, Rgb, TextStyle};
    let theme = appearance::theme();
    let interrupt = command == ComposerAction::Interrupt;
    let send = command == ComposerAction::Send;
    let (icon, width) = match command {
        ComposerAction::Send => (Some(icons::ARROW_UP), height),
        ComposerAction::Interrupt => (Some(icons::SQUARE), if tight { height } else { 114 }),
        ComposerAction::Resume => (None, 72),
        _ => (None, 65),
    };
    let (fill, ink) = if interrupt {
        (Rgb::from_hex(0xdf3f37), Rgb::from_hex(0xfef2f2))
    } else {
        (
            Rgb::from_hex(appearance::prose().palette.accent[4]),
            theme.window,
        )
    };
    let (background, ink) = if enabled {
        (fill, ink)
    } else {
        (
            appearance::overlay(theme.surface, fill, 30),
            appearance::overlay(theme.surface, ink, 30),
        )
    };
    let name = if send {
        "Send message"
    } else {
        bruhs_models::logic::follow_up::action_title(command)
    };
    let control = control
        .width(width)
        .background(background)
        .corner_radius(height / 2)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(ink),
                ..appearance::small_action()
            },
            icon_only: send || (interrupt && tight),
            svg: icon.map(|path| appearance::icon(path, "").bytes),
            svg_size: Some(if interrupt { 12 } else { 16 }),
            accessibility_label: Some(name.into()),
            ..Default::default()
        });
    (control, width)
}
