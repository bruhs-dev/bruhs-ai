use super::*;

pub(super) struct Row<'a> {
    pub id: Uuid,
    thread: Option<&'a str>,
    pub(super) text: &'a str,
    pub(super) status: &'a str,
    pub(super) reserved: bool,
}

impl Outbox {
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
                format!("Outbox · {} · {status}", rows.len()),
                Action::Outbox(Event::Show),
            )
            .height(44),
        )
    }

    pub(in crate::companion) fn queue_view(&self) -> Option<View<Action>> {
        let queue = self.outbox.as_ref().filter(|q| q.open)?;
        let rows = queue.visible(self.opened().map(|t| t.id.as_str()));
        let back = button("outbox-back", "Back", Action::Outbox(Event::Back)).width(84);
        let mut views = vec![row([back, heading("outbox-title", "Outbox")]).height(44)];
        if let Some(message) = queue.notice {
            views.push(label("queue-notice", message).height(60));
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
        if rows.is_empty() {
            views.push(label("empty-outbox", "No queued replies."));
        } else {
            let selected = rows
                .iter()
                .enumerate()
                .find(|(_, row)| Some(row.id) == queue.selected)
                .unwrap_or((0, &rows[0]));
            if rows.len() > 1 {
                let items = Rows::new(
                    (0u64..)
                        .zip(&rows)
                        .map(|(key, row)| Item::new(key, title(row.thread)).detail(row.status)),
                )
                .expect("distinct queue positions");
                views.push(
                    list_box("queued-replies", "Queued replies", items, |key| {
                        Action::Outbox(Event::Select(key))
                    })
                    .initial_selection(u64::try_from(selected.0).expect("queue index")),
                );
            }
            let item = selected.1;
            let mut content = TextBuffer::default();
            let theme = crate::appearance::theme_for(self.mode);
            content.push_styled(&title(item.thread), theme.heading);
            content.push_styled(&format!("\n{}\n\n", item.status), theme.secondary);
            content.push_styled(item.text, theme.body);
            views.push(document(
                "queued-text",
                if item.reserved {
                    "Saved command"
                } else {
                    "Reply"
                },
                content.snapshot().start_at_top(true),
            ));
            if !item.reserved {
                views.push(
                    button(
                        "remove-queued",
                        "Remove from outbox",
                        Action::Outbox(Event::Remove(item.id)),
                    )
                    .height(44)
                    .enabled(ready),
                );
            }
            if queue.retry.as_ref().is_some_and(|cmd| cmd.id == item.id) {
                views.push(
                    button(
                        "retry-queued",
                        "Retry saved command",
                        Action::Outbox(Event::Retry(item.id)),
                    )
                    .height(44)
                    .enabled(ready && self.can_deliver()),
                );
            }
            if item.thread.is_none() {
                views.push(
                    button(
                        "recover-link",
                        "Check new thread",
                        Action::Outbox(Event::Recover(item.id)),
                    )
                    .height(44)
                    .enabled(ready && self.can_deliver()),
                );
            } else if queue
                .state
                .pending
                .as_ref()
                .is_none_or(|cmd| linked_id(cmd).is_none())
                && (queue.state.next().is_some() || queue.state.pending.is_some())
            {
                views.push(
                    button(
                        "check-queued",
                        if queue.held.is_some() {
                            "Resume delivery"
                        } else {
                            "Check delivery"
                        },
                        Action::Outbox(Event::Check),
                    )
                    .height(44)
                    .enabled(ready && self.can_deliver()),
                );
            }
        }
        Some(column(views).padding(16))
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
