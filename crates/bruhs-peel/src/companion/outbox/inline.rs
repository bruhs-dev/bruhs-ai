use super::*;
use crate::appearance::{outline, theme_for};

fn notice(theme: Theme, message: &'static str, error: bool) -> View<Action> {
    let (icon, title, height) = if error {
        ("delivery-error-icon", "delivery-error", 80)
    } else {
        ("delivery-info-icon", "delivery-state", 40)
    };
    conversation::notice(
        theme,
        message,
        error,
        (icon, title),
        theme.body.size,
        height,
    )
}

impl Inbox {
    pub(in crate::companion) fn thread_outbox(&self, bounds: Rect) -> Option<View<Action>> {
        if !self.phone_layout()
            || bounds.height < 625.
            || bounds.width < 360.
            || !matches!(&self.history,Some(History::Ready(page)) if page.source().question.is_none() && page.source().permission.is_none())
        {
            return self.queue_summary();
        }
        let queue = self.outbox.as_ref()?;
        let thread = self.opened()?;
        let entries = queue.visible(Some(&thread.id));
        let [item] = entries.as_slice() else {
            return self.queue_summary();
        };
        if item.reserved
            || item.status != "Queued"
            || item.text.contains('\n')
            || item.text.chars().count() > 34
            || queue.state.pending.is_some()
            || queue.notice.is_some() && !queue.offline
        {
            return self.queue_summary();
        }
        let theme = theme_for(self.mode);
        let mut content = vec![
            spacer().height(4),
            heading("outbox-title", "Outbox")
                .height(28)
                .control_style(ControlStyle {
                    text: theme.heading,
                    ..Default::default()
                }),
            spacer().height(14),
            label("queued-thread", &thread.title)
                .height(24)
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                }),
            notice(theme, "Queued", false),
            label("queued-text", item.text)
                .height(28)
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                }),
            spacer().height(12),
            button(
                "remove-queued",
                "Remove from outbox",
                Action::Outbox(Event::Remove(item.id)),
            )
            .height(44)
            .enabled(self.foreground && !self.commands.busy())
            .control_style(outline(&theme, theme.window)),
            spacer().height(20),
        ];
        let mut height = 214;
        if queue.offline {
            content.push(notice(
                theme,
                "Couldn’t reach this computer. Reconnect and check the current state.",
                true,
            ));
            height += 80;
            if self
                .pages
                .connection
                .as_ref()
                .and_then(|c| c.drafts.as_ref())
                .and_then(|d| d.values.get(&thread.id))
                .is_some_and(|d| !d.trim().is_empty())
            {
                content.push(spacer().height(12));
                content.push(
                    label(
                        "queue-note",
                        "Queued replies send when the connection is ready.",
                    )
                    .height(48)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: 13,
                            ..theme.secondary
                        },
                        ..Default::default()
                    }),
                );
                height += 60;
            }
        }
        Some(
            row([
                spacer().width(16),
                column(content).gap(0),
                spacer().width(16),
            ])
            .gap(0)
            .height(height),
        )
    }
}

#[test]
fn outbox_warning_has_room_for_three_lines_on_a_phone() {
    struct Banner;
    impl App for Banner {
        type Action = Action;
        fn view(&self) -> View<Action> {
            notice(
                theme_for(ThemeMode::Light),
                "Couldn’t reach this computer. Reconnect and check the current state.",
                true,
            )
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }
    let ui = Session::new(Banner, 328., 80.);
    let warning = ui.node("delivery-error").unwrap().bounds;
    assert!(warning.height >= 60., "warning height {}", warning.height);
    assert!(warning.y >= 0. && warning.y + warning.height <= 80.);
}
