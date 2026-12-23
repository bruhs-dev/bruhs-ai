use super::*;
use crate::appearance::{outline, theme_for};
use bruhs_models::num::ToIntSaturating;
use phone::display;

pub(super) struct Row<'a> {
    pub id: Uuid,
    thread: Option<&'a str>,
    pub(super) text: &'a str,
    pub(super) status: &'a str,
    pub(super) reserved: bool,
}

impl Outbox {
    pub(super) fn selected_row<'a, 'b>(&self, rows: &'a [Row<'b>]) -> Option<(usize, &'a Row<'b>)> {
        rows.iter()
            .enumerate()
            .find(|(_, row)| Some(row.id) == self.selected)
            .or_else(|| rows.first().map(|first| (0, first)))
    }

    pub(super) fn visible(&self, thread: Option<&str>) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        let pending = self.state.pending.as_ref();
        if let Some(cmd) = pending {
            if thread.is_none() && linked_id(cmd).is_some() {
                rows.push(Row {
                    id: cmd.id,
                    thread: None,
                    text: "Check the original request on the computer. No message will be sent.",
                    status: "Check delivery",
                    reserved: true,
                });
            }
            let detail = match &cmd.action {
                MobileAction::Prompt { thread_id, text } => Some((thread_id, text.as_str())),
                MobileAction::SetModel {
                    thread_id, model, ..
                } => Some((thread_id, model.as_str())),
                MobileAction::AnswerQuestion {
                    thread_id, reply, ..
                } => Some((
                    thread_id,
                    match reply {
                        MobileQuestionReply::Skip => "Skip question",
                        MobileQuestionReply::Answer { .. } => "Answer to a question",
                    },
                )),
                MobileAction::Permission {
                    thread_id,
                    decision,
                    ..
                } => Some((
                    thread_id,
                    match decision {
                        MobileDecision::Allow => "Allow request",
                        MobileDecision::Deny => "Deny request",
                    },
                )),
                _ => None,
            };
            if let Some((thread_id, text)) =
                detail.filter(|(id, _)| thread.is_none_or(|current| current == id.as_str()))
            {
                rows.push(Row {
                    id: cmd.id,
                    thread: Some(thread_id),
                    text,
                    status: if matches!(cmd.action, MobileAction::SetModel { .. }) {
                        "Change thread model"
                    } else {
                        "Check delivery"
                    },
                    reserved: true,
                });
            }
        }
        for item in &self.state.items {
            if thread.is_some_and(|current| current != item.thread_id)
                || pending.is_some_and(|cmd| cmd.id == item.id)
            {
                continue;
            }
            rows.push(Row {
                id: item.id,
                thread: Some(&item.thread_id),
                text: &item.text,
                status: item.issue.as_deref().unwrap_or("Queued"),
                reserved: false,
            });
        }
        rows
    }
}

impl Inbox {
    pub(in crate::companion) fn queue_summary(&self) -> Option<View<Action>> {
        let queue = self.outbox.as_ref()?;
        let rows = queue.visible(self.opened().map(|t| t.id.as_str()));
        if rows.is_empty() {
            return queue
                .notice
                .map(|notice| label("queue-notice", notice).height(48));
        }
        let status = if self.commands.delivery.is_some() {
            "Sending"
        } else if rows
            .iter()
            .any(|item| item.reserved || item.status != "Queued")
        {
            "Check delivery"
        } else {
            "Queued"
        };
        Some(
            button(
                "outbox",
                format!("Outbox ({}), {status}", rows.len()),
                Action::Outbox(Event::Show),
            )
            .height(44),
        )
    }

    pub(in crate::companion) fn queue_view(&self, bounds: Rect) -> Option<View<Action>> {
        let queue = self.outbox.as_ref().filter(|q| q.open)?;
        let rows = queue.visible(self.opened().map(|t| t.id.as_str()));
        let theme = theme_for(self.mode);
        let width = (bounds.width.min(760.) - 32.).max(1.);
        let title_height = display(24).max(52);
        let header = row([
            spacer().width(10),
            self.icon_action(
                "outbox-back",
                "Back",
                asset!("chevron-left"),
                Action::Outbox(Event::Back),
            )
            .enabled(true),
            heading("outbox-title", "Outbox")
                .height(title_height)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: display(16),
                        ..theme.heading
                    },
                    ..Default::default()
                }),
        ])
        .height(title_height)
        .gap(4)
        .center_items();
        let text = TextStyle {
            size: display(14),
            ..theme.body
        };
        let mut views = Vec::new();
        let described = |id, message: &str| {
            let lines = conversation::review_lines(message, width, text.size, 16);
            label(id, message)
                .height((display(20) * lines).max(44))
                .control_style(ControlStyle {
                    text,
                    wrap_label: true,
                    ..Default::default()
                })
        };
        let action = |id, name: &str, event, enabled| {
            let mut style = outline(&theme, theme.window);
            style.text = text;
            style.wrap_label = true;
            let lines = conversation::review_lines(name, width - 20., text.size, 4);
            button(id, name, Action::Outbox(event))
                .height((display(20) * lines + 14).max(44))
                .enabled(enabled)
                .control_style(style)
        };
        if let Some(message) = queue.notice {
            views.push(described("queue-notice", message));
        }
        let title = |id: Option<&str>| {
            let Some(id) = id else {
                return "New thread".to_owned();
            };
            self.threads
                .iter()
                .find(|t| t.id == id)
                .map_or_else(|| id.to_owned(), |thread| thread.title.clone())
        };
        let ready = !self.commands.busy() && self.foreground;
        if let Some(selected) = queue.selected_row(&rows) {
            if rows.len() > 1 {
                let items = Rows::new(
                    (0u64..)
                        .zip(&rows)
                        .map(|(key, row)| Item::new(key, title(row.thread)).detail(row.status)),
                )
                .expect("distinct queue positions");
                let h = display(40) + 16;
                let items = items
                    .with_cells(h, move |item, theme| {
                        let line = |id, value: &str, style| {
                            label(id, value)
                                .height(display(20))
                                .control_style(ControlStyle {
                                    text: style,
                                    cell_lines: Some(1),
                                    ..Default::default()
                                })
                        };
                        column([
                            line("reply-title", &item.label, text),
                            line(
                                "reply-status",
                                item.detail.as_deref().unwrap_or(""),
                                TextStyle {
                                    size: display(13),
                                    ..theme.secondary
                                },
                            ),
                        ])
                        .gap(0)
                        .padding_xy(10, 8)
                    })
                    .with_dynamic_type_limit(100)
                    .with_full_width_cells();
                views.push(
                    list_box("queued-replies", "Queued replies", items, |key| {
                        Action::Outbox(Event::Select(key))
                    })
                    .active_row(u64::try_from(selected.0).expect("queue index"))
                    .height(h * u16::try_from(rows.len().min(3)).expect("bounded replies")),
                );
            }
            let item = selected.1;
            let mut content = TextBuffer::default();
            content.push_styled(&title(item.thread), theme.heading);
            content.push_styled(&format!("\n{}\n\n", item.status), theme.secondary);
            content.push_styled(item.text, theme.body);
            views.push(
                document(
                    "queued-text",
                    if item.reserved {
                        "Saved command"
                    } else {
                        "Reply"
                    },
                    content.snapshot().start_at_top(true),
                )
                .height((bounds.height * 0.28).to_u16_saturating().clamp(120, 320)),
            );
            if !item.reserved {
                views.push(action(
                    "remove-queued",
                    "Remove from outbox",
                    Event::Remove(item.id),
                    ready,
                ));
            }
            if queue.retry.as_ref().is_some_and(|cmd| cmd.id == item.id) {
                views.push(action(
                    "retry-queued",
                    "Retry saved command",
                    Event::Retry(item.id),
                    ready && self.can_deliver(),
                ));
            }
            if item.thread.is_none() {
                views.push(action(
                    "recover-link",
                    "Check new thread",
                    Event::Recover(item.id),
                    ready && self.can_deliver(),
                ));
            } else if queue
                .state
                .pending
                .as_ref()
                .is_none_or(|cmd| linked_id(cmd).is_none())
                && (queue.state.next().is_some() || queue.state.pending.is_some())
            {
                views.push(action(
                    "check-queued",
                    if queue.held.is_some() {
                        "Resume delivery"
                    } else {
                        "Check delivery"
                    },
                    Event::Check,
                    ready && self.can_deliver(),
                ));
            }
        } else {
            views.push(described("empty-outbox", "No queued replies."));
        }
        let page = column([
            header,
            column(views)
                .padding(16)
                .gap(8)
                .scroll_y_fit("outbox-scroll")
                .scroll_label("Outbox"),
        ])
        .gap(0);
        Some(row([spacer(), page.width(760), spacer()]).gap(0))
    }
}

#[test]
fn outbox_shows_only_current_thread_and_never_offers_a_reserved_row_twice() {
    let item = |number, thread: &str, issue| MobileQueuedPrompt {
        id: Uuid::from_u128(number),
        thread_id: thread.into(),
        text: format!("Reply {number}"),
        issue,
    };
    let first = item(1, "current", None);
    let mut queue = Outbox::new(
        Arc::new(|_| Ok(State::default())),
        Arc::new(|| panic!("rendering must not probe")),
        Arc::new(|_, _| panic!("rendering must not send")),
    )
    .unwrap();
    queue.state = State {
        pending: Some(MobileCommand {
            id: first.id,
            sequence: 3,
            action: first.action(),
        }),
        items: vec![
            first,
            item(2, "private", None),
            item(3, "current", Some("Needs attention".into())),
        ],
    };
    let visible = queue.visible(Some("current"));
    assert_eq!(visible.len(), 2);
    assert!(visible[0].reserved);
    assert_eq!(visible[0].text, "Reply 1");
    assert_eq!(visible[1].status, "Needs attention");
    assert!(!visible[1].reserved);
    assert_eq!(queue.visible(None).len(), 3);
    assert!(queue.visible(Some("other")).is_empty());
    assert!(!queue.state.queued("current", "Reply 3"));
    assert!(queue.state.queued("current", " Reply 1 "));
    assert!(!queue.state.queued("private", "Reply 1"));
}
