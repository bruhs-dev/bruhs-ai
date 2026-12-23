use super::*;
use bruhs_models::{DELETE_CONVERSATION_DETAIL, DELETE_CONVERSATION_TITLE};

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Read,
    Snooze,
    Important,
    Delete,
    Confirm,
    Cancel,
}

impl Local {
    pub(super) fn triaging(&self) -> bool {
        matches!(self.menu, Menu::Actions | Menu::Delete)
    }

    pub(super) fn inline_menu(&self) -> Menu {
        if cfg!(target_os = "macos") && self.triaging() {
            Menu::None
        } else {
            self.menu
        }
    }

    pub(super) fn open_menu(&mut self, menu: Menu, cx: &mut Context<Action>) {
        self.menu = menu;
        self.menu_token = Default::default();
        cx.focus(if menu == Menu::Delete {
            "local-keep"
        } else {
            "local-read"
        });
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Action>) {
        cx.focus(if self.menu == Menu::Person {
            "local-person"
        } else {
            "local-more"
        });
        self.menu = Menu::None;
        self.menu_anchor = None;
    }

    pub(super) fn choice(&self, choice: Choice) -> Command {
        Command::Choose(choice, self.menu_token.clone())
    }

    fn choices(&self, item: &Conversation) -> View<Action> {
        let snoozed = item.snoozed_until_ms.is_some_and(|ms| ms > now());
        let important = item.labels.iter().any(|label| label == "important");
        let option = |key, title: &'static str, choice, icon| {
            let mut text = appearance::theme().body;
            if matches!(choice, Choice::Delete) {
                text.foreground = Some(appearance::fruit(0xf77c72, 0xb82219));
            }
            button(key, title, command(self.choice(choice)))
                .button_binding(&self.menu_token)
                .focus_group("local-actions")
                .control_style(ControlStyle {
                    text,
                    svg: Some(appearance::icon(icon, "").bytes),
                    svg_spacing: 8,
                    leading: true,
                    text_padding: Some((10, 0)),
                    ..Default::default()
                })
                .accessibility(title)
        };
        column([
            option(
                "local-read",
                if item.unread {
                    "Mark read"
                } else {
                    "Mark unread"
                },
                Choice::Read,
                icons::MESSAGE_SQUARE,
            ),
            option(
                "local-snooze",
                if snoozed {
                    "Unsnooze"
                } else {
                    "Snooze for 24 hours"
                },
                Choice::Snooze,
                icons::CALENDAR,
            ),
            option(
                "local-important",
                if important {
                    "Remove importance"
                } else {
                    "Mark important"
                },
                Choice::Important,
                icons::BOOKMARK,
            ),
            spacer()
                .height(1)
                .background(appearance::card_ring(appearance::theme().surface)),
            option(
                "local-delete",
                "Delete",
                Choice::Delete,
                bruhs_ui::icons::IconName::Trash.path(),
            ),
        ])
        .gap(2)
        .padding(6)
    }

    fn confirm_delete(&self) -> View<Action> {
        let cancel = command(self.choice(Choice::Cancel));
        let theme = appearance::theme();
        let header = row([
            heading("local-delete-title", DELETE_CONVERSATION_TITLE).control_style(ControlStyle {
                text: peel::TextStyle {
                    size: 16,
                    ..theme.heading
                },
                ..Default::default()
            }),
            button("local-delete-close", "Close", cancel.clone())
                .button_binding(&self.menu_token)
                .icon(appearance::icon(icons::CLOSE, "").bytes)
                .accessibility("Close dialog")
                .width(28),
        ])
        .height(48)
        .center_items()
        .padding_xy(16, 10);
        let actions = row([
            spacer(),
            button("local-keep", "Cancel", cancel)
                .button_binding(&self.menu_token)
                .control_style(ControlStyle {
                    text: theme.body,
                    centered: true,
                    ..Default::default()
                })
                .accessibility("Cancel deletion")
                .width(78),
            appearance::destructive(
                "local-confirm",
                "Delete",
                command(self.choice(Choice::Confirm)),
            )
            .button_binding(&self.menu_token)
            .accessibility(DELETE_CONVERSATION_TITLE)
            .width(78),
        ])
        .height(28)
        .gap(8);
        column([
            header,
            spacer()
                .height(1)
                .background(appearance::card_ring(theme.surface)),
            column([
                message("local-delete-text", DELETE_CONVERSATION_DETAIL).fill_height(),
                actions,
            ])
            .gap(16)
            .padding(16),
        ])
        .gap(0)
    }
}

impl Inbox {
    pub(in crate::dock) fn local_dialog_open(&self) -> bool {
        cfg!(target_os = "macos") && self.local.as_ref().is_some_and(Local::triaging)
    }

    pub(crate) fn local_menu_open(&self) -> bool {
        cfg!(target_os = "macos") && self.local.as_ref().is_some_and(|l| l.menu == Menu::Actions)
    }

    pub(crate) fn menu_anchor(&self) -> Option<peel::ButtonBinding> {
        Some(self.local.as_ref()?.more_button.clone())
    }

    pub(crate) fn reanchor_menu(&mut self, opener: Option<(Key, Rect)>) {
        if let Some(local) = self.local.as_mut().filter(|l| l.menu == Menu::Actions) {
            local.menu_anchor = opener.map(|(_, bounds)| bounds);
        }
    }

    pub(in crate::dock) fn local_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if !self.local_dialog_open() {
            return None;
        }
        let local = self.local.as_ref()?;
        let centered = |width: f64, height: f64| {
            let width = (bounds.width - 16.).clamp(0., width);
            let height = (bounds.height - 16.).clamp(0., height);
            Rect {
                x: bounds.x + (bounds.width - width) * 0.5,
                y: bounds.y + (bounds.height - height) * 0.5,
                width,
                height,
            }
        };
        let (bounds, body) = if local.menu == Menu::Actions {
            let rect = local.menu_anchor.map_or_else(
                || centered(264., 148.),
                |mut anchor| {
                    anchor.x += anchor.width - 264.;
                    anchor.popover_below(bounds, (264., 148.), 4., 8.)
                },
            );
            (rect, local.choices(local.current()?))
        } else {
            let lines = appearance::wrapped_lines(
                DELETE_CONVERSATION_DETAIL,
                bounds.width.min(464.) - 50.,
                8.5,
            )
            .clamp(2, 5);
            (
                centered(448., 127. + f64::from(lines) * 21.),
                local.confirm_delete(),
            )
        };
        Some(Dialog {
            bounds,
            body: appearance::modal_panel(body),
            dismiss: command(local.choice(Choice::Cancel)),
        })
    }
}
