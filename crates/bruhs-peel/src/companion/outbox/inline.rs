use super::*;
use crate::appearance::{outline, theme_for};
use bruhs_models::num::ToIntSaturating;
use phone::display;

fn notice(theme: Theme, message: &'static str, error: bool, width: f64) -> View<Action> {
    let (icon, title, height) = if error {
        ("delivery-error-icon", "delivery-error", 80)
    } else {
        ("delivery-info-icon", "delivery-state", 40)
    };
    let size = display(14);
    let lines = conversation::review_lines(message, width - 52., size, 14);
    conversation::notice(
        theme,
        message,
        error,
        (icon, title),
        size,
        height.max(display(20) * lines + 18),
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
        let width = (bounds.width - 32.).max(1.);
        let text = TextStyle {
            size: display(14),
            ..theme.body
        };
        let line = |key, value: &str, style: TextStyle| {
            let lines = conversation::review_lines(value, width, style.size, 6);
            label(key, value)
                .height(lines * display(20))
                .control_style(ControlStyle {
                    text: style,
                    wrap_label: true,
                    ..Default::default()
                })
        };
        let mut style = outline(&theme, theme.window);
        style.text = TextStyle {
            size: display(13),
            ..text
        };
        style.wrap_label = true;
        let action = "Remove from outbox";
        let lines = conversation::review_lines(action, width - 20., style.text.size, 4);
        let mut content = vec![
            heading("outbox-title", "Outbox")
                .height(display(26))
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: display(16),
                        ..theme.heading
                    },
                    ..Default::default()
                }),
            line("queued-thread", &thread.title, text),
            notice(theme, "Queued", false, width),
            line("queued-text", item.text, text),
            button(
                "remove-queued",
                action,
                Action::Outbox(Event::RemoveInline(item.id)),
            )
            .height((display(20) * lines + 14).max(44))
            .enabled(self.foreground && !self.commands.busy())
            .control_style(style),
        ];
        if queue.offline {
            content.push(notice(
                theme,
                "Couldn’t reach this computer. Reconnect and check the current state.",
                true,
                width,
            ));
            if self
                .pages
                .connection
                .as_ref()
                .and_then(|c| c.drafts.as_ref())
                .and_then(|d| d.values.get(&thread.id))
                .is_some_and(|d| !d.trim().is_empty())
            {
                content.push(line(
                    "queue-note",
                    "Queued replies send when the connection is ready.",
                    TextStyle {
                        size: display(13),
                        ..theme.secondary
                    },
                ));
            }
        }
        let body = column(content).gap(10).padding_xy(16, 6);
        let h = body
            .natural_height()
            .min(bounds.height * 0.45)
            .to_u16_saturating();
        Some(
            body.scroll_y_fit("inline-outbox")
                .scroll_label("Outbox")
                .height(h),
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
                328.,
            )
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }
    let ui = Session::new(Banner, 328., 80.);
    let warning = ui.node("delivery-error").unwrap().bounds;
    assert!(warning.height >= 60., "warning height {}", warning.height);
    assert!(warning.y >= 0. && warning.y + warning.height <= 80.);
}
