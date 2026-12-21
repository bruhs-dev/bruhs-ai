use super::*;
use peel::{document, input, TextBuffer};

impl Composer {
    pub(in crate::dock::inbox) fn view(&self, narrow: bool) -> View<Action> {
        let title = if self.review.is_some() {
            "Review email"
        } else if let Some(d) = &self.draft {
            if d.locked() {
                "Send status"
            } else if d.reply.is_some() {
                "Reply"
            } else if self.list.is_some() {
                "Email draft"
            } else {
                "New email"
            }
        } else {
            "Drafts"
        };
        let mut parts = vec![
            row([
                button("mail-write-back", "Back", action(Event::Back))
                    .width(66)
                    .enabled(!self.picking && (self.pending.is_none() || self.editable())),
                heading("mail-write-title", title),
            ])
            .height(34),
            label(
                "mail-write-account",
                format!("{} · {}", self.scope.provider.name(), self.account),
            )
            .height(26),
        ];
        if let Some(review) = &self.review {
            let mut text = TextBuffer::default();
            for (label, values) in [
                ("From", std::slice::from_ref(&review.from)),
                ("To", &review.recipients.to[..]),
                ("Cc", &review.recipients.cc[..]),
                ("Bcc", &review.recipients.bcc[..]),
            ] {
                text.push(&format!("{label}: {}\n", format_mail_addresses(values)));
            }
            text.push(&format!("Subject: {}\n", review.content.subject));
            for file in &review.files {
                text.push(&format!(
                    "Attachment: {} ({} bytes)\n",
                    file.file_name, file.size_bytes
                ));
            }
            text.push("\n");
            text.push(&review.content.body);
            parts.push(document(
                "mail-preview",
                "Review the email",
                text.snapshot().start_at_top(true),
            ));
            parts.push(
                row([
                    button("mail-edit-review", "Edit draft", action(Event::Back)),
                    button(
                        "mail-send",
                        "Send email",
                        action(Event::Approve(self.generation)),
                    ),
                ])
                .height(36),
            );
        } else if let Some(draft) = &self.draft {
            self.fields(&mut parts, draft, narrow);
        } else {
            if self.rows.items().is_empty() {
                parts.push(label(
                    "mail-no-drafts",
                    if self.pending.is_some() {
                        "Loading drafts…"
                    } else if self.error.is_some() {
                        "Drafts unavailable"
                    } else {
                        "No drafts for this account."
                    },
                ));
            } else {
                parts.push(list_box(
                    "mail-draft-list",
                    "Email drafts",
                    self.rows.clone(),
                    |id| action(Event::Open(id)),
                ));
            }
            if let Some(list) = &self.list {
                parts.push(
                    row([
                        button(
                            "mail-drafts-previous",
                            "Previous",
                            action(Event::Page(false)),
                        )
                        .enabled(self.pending.is_none() && list.page > 0),
                        label("mail-drafts-page", format!("Page {}", list.page + 1)),
                        button("mail-drafts-next", "Next", action(Event::Page(true)))
                            .enabled(self.pending.is_none() && list.more),
                    ])
                    .height(32),
                );
            }
            if self.error.is_some() {
                parts.push(button(
                    "mail-drafts-retry",
                    "Reload drafts",
                    action(Event::Retry),
                ));
            }
        }
        if let Some(error) = &self.error {
            parts.push(message("mail-write-error", error).height(if narrow { 72 } else { 44 }));
        }
        column(parts).gap(8).padding_xy(16, 10)
    }

    fn fields(&self, parts: &mut Vec<View<Action>>, draft: &Draft, narrow: bool) {
        let c = &draft.content;
        let edit = self.editable();
        let field =
            |name: &'static str, key, label_key, value: &str, update: fn(String) -> Action| {
                row([
                    label(label_key, name).width(70),
                    input(key, name, value, update)
                        .control_style(ControlStyle {
                            accessibility_label: Some(name.into()),
                            ..Default::default()
                        })
                        .enabled(edit),
                ])
                .center_items()
                .height(34)
            };
        parts.push(field("To", "mail-write-to", "mail-label-to", &c.to, |s| {
            action(Event::Update(0, s))
        }));
        parts.push(field("Cc", "mail-write-cc", "mail-label-cc", &c.cc, |s| {
            action(Event::Update(1, s))
        }));
        parts.push(field(
            "Bcc",
            "mail-write-bcc",
            "mail-label-bcc",
            &c.bcc,
            |s| action(Event::Update(2, s)),
        ));
        parts.push(field(
            "Subject",
            "mail-write-subject",
            "mail-label-subject",
            &c.subject,
            |s| action(Event::Update(3, s)),
        ));
        if edit {
            parts.push(peel::editor(
                "mail-write-body",
                "Email body",
                self.generation,
                &c.body,
                |s| action(Event::Update(4, s)),
            ));
        } else {
            let mut text = TextBuffer::default();
            text.push(&c.body);
            parts.push(document("mail-read-body", "Email body", text.snapshot()));
        }
        if !self.files.is_empty() {
            self.file_controls(parts, narrow);
        }
        let status = match &self.pending {
            Some(Operation::Recovery {
                kind: Recovery::CancelSend,
                ..
            }) => "Cancelling the queued email…",
            Some(Operation::Recovery {
                kind: Recovery::CheckSent,
                ..
            }) => "Checking Sent. Nothing will be resent.",
            Some(Operation::Files { .. }) => "Saving draft attachments…",
            Some(Operation::Save { .. }) => "Saving draft…",
            Some(Operation::Review { .. }) => "Preparing preview…",
            Some(Operation::Approve { .. }) => "Sending the reviewed email…",
            Some(Operation::Status { .. }) => "Checking send status…",
            _ if draft.pending
                || draft.consumed
                || (!draft.dirty
                    && draft
                        .latest
                        .as_ref()
                        .is_some_and(|status| status.draft_revision == draft.revision)) =>
            {
                draft
                    .latest
                    .as_ref()
                    .map_or("Check send status before continuing.", |s| {
                        mail_dispatch_message(s.state, false)
                    })
            }
            _ if self.changed => "Changes waiting to save.",
            _ if draft.local.is_none() => "Edits save automatically.",
            _ if draft.dirty => "Saved on this device.",
            _ => "Saved on this device and the mail server.",
        };
        parts.push(message("mail-write-status", status).height(if narrow { 48 } else { 30 }));
        let idle = self.pending.is_none() && !self.picking;
        if draft.pending {
            self.recovery_controls(parts, draft);
            parts.push(
                button(
                    "mail-check-send",
                    "Check send status",
                    action(Event::Status),
                )
                .enabled(idle),
            );
        } else if !draft.consumed {
            parts.push(
                row([
                    button(
                        "mail-attach",
                        if narrow { "Attach" } else { "Attach files" },
                        action(Event::Attach(self.generation)),
                    )
                    .enabled(idle && !self.changed),
                    button(
                        "mail-save",
                        if narrow { "Save" } else { "Save draft" },
                        action(Event::Retry),
                    )
                    .enabled(idle && draft.dirty),
                    button(
                        "mail-review",
                        if narrow { "Review" } else { "Review email" },
                        action(Event::Review),
                    )
                    .enabled(idle && !draft.dirty && draft.local.is_some()),
                ])
                .height(36),
            );
        }
    }
}
