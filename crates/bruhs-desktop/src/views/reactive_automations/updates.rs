//! What agents told the owner, newest first. Questions wait for a reply.
use super::*;
use bruhs_models::EpochMs;
use bruhs_ui::text::TextView;
use bruhs_ui::zoom::px;

/// The newest unread item not seen before. The first snapshot only records a
/// baseline, so updates already waiting at launch never raise a notice.
pub(super) fn new_arrival<'a>(
    seen: &mut Option<HashSet<String>>,
    outbox: &'a [OutboxItem],
) -> Option<&'a OutboxItem> {
    let unread = outbox.iter().filter(|item| item.is_unread());
    let Some(seen) = seen else {
        *seen = Some(unread.map(|item| item.id.clone()).collect());
        return None;
    };
    let mut newest = None;
    for item in unread {
        if seen.insert(item.id.clone()) && newest.is_none() {
            newest = Some(item);
        }
    }
    newest
}

/// Local wall-clock time for an outbox, memory or follow-up record.
pub(super) fn local_time(at: EpochMs) -> String {
    bruhs_time::Timestamp::from_millis(at.as_millis()).map_or_else(
        || at.to_string(),
        |time| {
            let date = time.to_local();
            format!(
                "{}, {}",
                date.format("%b %-d, %Y"),
                date.format(crate::clock_format::pattern())
            )
        },
    )
}

/// Agent text as Markdown that renders literally: every punctuation mark is
/// escaped, each newline is a hard break, and leading spaces are kept.
pub(super) fn literal_markdown(text: &str) -> String {
    text.lines()
        .map(|line| {
            let mut out = String::with_capacity(line.len());
            let mut leading = true;
            for c in line.chars() {
                if leading && c == ' ' {
                    out.push('\u{a0}');
                    continue;
                }
                leading = false;
                if c.is_ascii_punctuation() {
                    out.push('\\');
                }
                out.push(c);
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\\\n")
}

/// Selectable, wrapped, line-preserving text for agent-written messages.
pub(super) fn selectable_text(id: impl Into<ElementId>, text: &str) -> Div {
    div()
        .min_w_0()
        .w_full()
        .text_size(px(13.0))
        .line_height(relative(1.5))
        .text_color(theme::rambutan_200())
        .child(TextView::markdown(id, literal_markdown(text)).selectable(true))
}

/// An information-tone badge, shared with run cards.
pub(super) fn badge_info(text: &'static str) -> Div {
    bruhs_ui::badge::badge(text, bruhs_ui::badge::BadgeTone::Info)
}

pub(super) fn badge_plain(text: &'static str) -> Div {
    bruhs_ui::badge::badge(text, bruhs_ui::badge::BadgeTone::Neutral)
}

/// Accessible name for a navigation entry that carries the unread badge.
pub(crate) fn unread_label(label: &str, count: usize) -> String {
    match count {
        0 => label.to_string(),
        1 => format!("{label}, 1 unread update"),
        count => format!("{label}, {count} unread updates"),
    }
}

impl ReactiveAutomations {
    pub(super) fn render_updates(&self, cx: &Context<'_, Self>) -> Stateful<Div> {
        let outbox = self
            .snapshot
            .as_ref()
            .map_or(&[][..], |snapshot| snapshot.outbox.as_slice());
        let unread = outbox.iter().filter(|item| item.is_unread()).count();
        let mut section = div()
            .id("reactive-updates")
            .debug_selector(|| "reactive-updates".into())
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .pb_4()
            .border_b_1()
            .border_color(theme::longan_700().opacity(0.6))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(heading("Updates"))
                    .child(
                        control(
                            "reactive-mark-all-read",
                            "Mark all read",
                            self.busy || unread == 0,
                        )
                        .on_activate(cx, move |this, _, cx| {
                            if unread > 0 {
                                this.send_in(
                                    ReactiveCommand::MarkOutboxRead { ids: Vec::new() },
                                    Scope::Updates,
                                    cx,
                                );
                            }
                        }),
                    ),
            )
            .child(muted(
                "What your agents told you. Questions wait for your reply.",
            ))
            .children(self.scoped_error(&Scope::Updates));
        if outbox.is_empty() {
            return section.child(muted(
                "No updates yet. Agents stay quiet until something needs you.",
            ));
        }
        for item in outbox {
            section = section.child(self.render_update(item, cx));
        }
        section
    }

    fn render_update(&self, item: &OutboxItem, cx: &Context<'_, Self>) -> Stateful<Div> {
        let unread = item.is_unread();
        let open_question = item.is_open_question();
        let kind = match item.kind {
            OutboxKind::Ask => "Question",
            OutboxKind::Notify => "Update",
        };
        let agent = self.agent_name(&item.agent_id).to_string();
        let resolved = item.resolved_at.map(|_| {
            if item.answer.is_some() {
                "Answered"
            } else {
                "Dismissed"
            }
        });
        let mut row = card()
            .id(SharedString::from(format!("reactive-update-{}", item.id)))
            .debug_selector({
                let id = item.id.clone();
                move || format!("reactive-update-{id}")
            })
            .role(Role::Group)
            .aria_label(format!(
                "{kind} from {agent}{}",
                if unread { ", unread" } else { "" }
            ))
            .when(unread, |row| {
                row.bg(theme::blueberry_500().opacity(0.08))
                    .border_color(theme::blueberry_400().opacity(0.5))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    // Web order: kind and resolution chips, then the unread label.
                    .child(badge_plain(kind))
                    .children(resolved.map(badge_plain))
                    .when(unread, |row| {
                        row.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme::blueberry_200())
                                .child("Unread"),
                        )
                    })
                    .child(muted(agent))
                    .child(muted(local_time(item.created_at))),
            )
            .child(heading(item.title.clone()))
            .child(selectable_text(
                SharedString::from(format!("reactive-update-message-{}", item.id)),
                &item.message,
            ));
        if let Some(answer) = &item.answer {
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded(px(6.0))
                    .bg(theme::longan_900())
                    .border_1()
                    .border_color(theme::longan_700().opacity(0.5))
                    .child(muted("Your reply"))
                    .child(selectable_text(
                        SharedString::from(format!("reactive-update-answer-{}", item.id)),
                        answer,
                    )),
            );
        }
        if let SystemDelivery::Failed { error } = &item.system {
            row = row.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::lychee_300())
                    .child(format!("System notification failed: {error}")),
            );
        }
        let replying = self
            .reply
            .as_ref()
            .filter(|(id, _)| *id == item.id)
            .map(|(_, input)| input);
        let mut actions = div().flex().flex_wrap().gap_2();
        if item.resolved_at.is_none() {
            let id = item.id.clone();
            actions = actions.child(
                control_as(
                    SharedString::from(format!("reactive-reply-{}", item.id)),
                    "Reply",
                    self.busy,
                    open_question,
                )
                .aria_expanded(replying.is_some())
                .on_activate(cx, move |this, window, cx| {
                    if this.reply.as_ref().is_some_and(|(open, _)| *open == id) {
                        this.reply = None;
                    } else {
                        let input = edit_area("", window, cx);
                        this.reply_watch =
                            Some(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                                if matches!(event, InputEvent::Change) {
                                    cx.notify();
                                }
                            }));
                        this.reply = Some((id.clone(), input));
                    }
                    cx.notify();
                }),
            );
        }
        if unread {
            actions = actions.child(self.ghost_command_in(
                format!("reactive-read-{}", item.id),
                "Mark read",
                ReactiveCommand::MarkOutboxRead {
                    ids: vec![item.id.clone()],
                },
                Scope::Updates,
                cx,
            ));
        }
        if item.resolved_at.is_none() {
            actions = actions.child(self.ghost_command_in(
                format!("reactive-dismiss-{}", item.id),
                "Dismiss",
                ReactiveCommand::DismissOutbox {
                    id: item.id.clone(),
                },
                Scope::Updates,
                cx,
            ));
        }
        row = row.child(actions);
        if let Some(input) = replying {
            let id = item.id.clone();
            let empty = value(input, cx).trim().is_empty();
            row = row.child(field("Reply", input, true, self.busy)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        control_as(
                            "reactive-send-reply",
                            "Send reply",
                            self.busy || empty,
                            true,
                        )
                        .on_activate(cx, move |this, _, cx| {
                            let Some((_, input)) = &this.reply else {
                                return;
                            };
                            let message = value(input, cx);
                            // The button only looks disabled; an empty reply never leaves.
                            if message.trim().is_empty() {
                                return;
                            }
                            this.send_in(
                                ReactiveCommand::AnswerOutbox {
                                    id: id.clone(),
                                    message,
                                },
                                Scope::Updates,
                                cx,
                            );
                        }),
                    )
                    .child(
                        control("reactive-cancel-reply", "Cancel", self.busy).on_activate(
                            cx,
                            |this, _, cx| {
                                this.reply = None;
                                cx.notify();
                            },
                        ),
                    ),
            );
        }
        row
    }
}

#[cfg(test)]
mod tests;
