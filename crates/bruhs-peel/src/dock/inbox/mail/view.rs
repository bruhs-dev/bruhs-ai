use super::*;
use peel::{document, input, TextBuffer};

fn caption(key: Key, name: impl Into<peel::Caption>) -> View<Action> {
    label(key, name).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}

fn control(key: Key, title: &str, event: Event) -> View<Action> {
    let theme = appearance::theme();
    appearance::controls()
        .button(
            key,
            title,
            action(event),
            bruhs_ui::controls::ButtonStyle::Ghost,
            theme.window,
        )
        .hover_background(theme.surface)
        .corner_radius(8)
}

fn center(body: View<Action>, width: f64) -> View<Action> {
    if width > 928. {
        row([spacer(), body.width(896), spacer()]).gap(0)
    } else {
        body
    }
}

impl Composer {
    pub(in crate::dock::inbox) fn view(&self, width: f64, height: f64) -> View<Action> {
        let narrow = width < 530.;
        let (title, close) = match &self.draft {
            None => ("Email drafts", "Back to email"),
            Some(_) if self.review.is_some() => ("Compose email", "Close editor"),
            Some(d) if d.locked() => ("Send status", "Close editor"),
            Some(_) if self.unsaved() => ("Compose email", "Keep in Drafts"),
            Some(_) if self.list.is_some() => ("Compose email", "Back to drafts"),
            _ => ("Compose email", "Close editor"),
        };
        let theme = appearance::theme();
        let rule = || {
            spacer()
                .height(1)
                .background(appearance::pane_border(theme.window))
        };
        let mut parts = vec![
            row([
                heading("mail-write-title", title),
                control(
                    "mail-write-back",
                    close,
                    if self.review.is_some() {
                        Event::CloseReview(self.generation)
                    } else {
                        Event::Back
                    },
                )
                .width(142)
                .enabled(!self.picking && (self.pending.is_none() || self.editable())),
            ])
            .height(38)
            .center_items(),
            rule(),
        ];
        if let Some(error) = &self.error {
            parts.push(message("mail-write-error", error).height(if narrow { 72 } else { 44 }));
        }
        if let Some(draft) = &self.draft {
            let status = self.status(draft);
            let lines = appearance::wrapped_lines(status, width - 32., 7.2).clamp(1, 4);
            parts.push(
                caption("mail-write-status", status)
                    .accessibility(format!("Draft status, {status}"))
                    .height(8 + lines * 20),
            );
            if let Some(review) = &self.review {
                self.preview(&mut parts, review, width, height);
            } else {
                self.fields(&mut parts, draft, width);
            }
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
        column(parts).gap(8).padding_xy(16, 10)
    }

    fn preview(
        &self,
        parts: &mut Vec<View<Action>>,
        review: &MailSendReview,
        width: f64,
        height: f64,
    ) {
        let mut text = TextBuffer::default();
        let theme = appearance::theme();
        text.set_paragraph(Some(peel::Paragraph {
            line_height: 26,
            ..Default::default()
        }));
        text.push_styled("Review email\n\n", theme.heading);
        for (label, values) in [
            ("From", std::slice::from_ref(&review.from)),
            ("To", &review.recipients.to[..]),
            ("Cc", &review.recipients.cc[..]),
            ("Bcc", &review.recipients.bcc[..]),
        ] {
            text.push_styled(&format!("{label}: "), theme.secondary);
            text.push(&format!("{}\n\n", format_mail_addresses(values)));
        }
        text.push_styled("Subject: ", theme.secondary);
        text.push(&format!("{}\n", review.content.subject));
        for file in &review.files {
            text.push(&format!(
                "Attachment: {} ({} bytes)\n",
                file.file_name, file.size_bytes
            ));
        }
        text.push("\n");
        text.set_paragraph(Some(peel::Paragraph {
            inset: 16,
            end_inset: 16,
            line_height: 21,
            before: 16,
            after: 16,
            decoration: Some(peel::TextDecoration::Background {
                color: theme.surface,
                radius: 8,
                padding_x: 16,
                padding_y: 16,
                border: None,
            }),
            ..Default::default()
        }));
        text.push_styled(&review.content.body, theme.body);
        let inset = if height >= 800.
            && width >= 720.
            && review.files.is_empty()
            && review.content.body.len() < 240
        {
            90
        } else {
            10
        };
        parts.push(center(
            document(
                "mail-preview",
                "Review the email",
                text.snapshot().start_at_top(true),
            )
            .control_style(ControlStyle {
                fill: Some(theme.window),
                text_padding: Some((0, inset)),
                ..Default::default()
            }),
            width,
        ));
        parts.push(
            spacer()
                .height(1)
                .background(appearance::pane_border(appearance::theme().window)),
        );
        parts.push(
            row([
                control(
                    "mail-attach",
                    "Attach files",
                    Event::Attach(self.generation),
                )
                .enabled(false)
                .width(128),
                spacer(),
                control("mail-edit-review", "Edit", Event::Back)
                    .width(76)
                    .accessibility("Edit draft"),
                control("mail-send", "Send email", Event::Approve(self.generation))
                    .width(120)
                    .accessibility("Send email, Command or Control Return"),
            ])
            .height(36),
        );
    }

    fn fields(&self, parts: &mut Vec<View<Action>>, draft: &Draft, width: f64) {
        let narrow = width < 530.;
        let c = &draft.content;
        let edit = self.editable();
        let field =
            |name: &'static str, key, label_key, value: &str, update: fn(String) -> Action| {
                let fixed = key == "mail-write-subject" && draft.reply.is_some();
                column([
                    caption(label_key, name).height(18),
                    input(key, name, value, update)
                        .control_style(ControlStyle {
                            accessibility_label: Some(if fixed {
                                "Reply subject, read only".into()
                            } else {
                                format!("Email {name}")
                            }),
                            ..appearance::field_style(false, None)
                        })
                        .enabled(edit && !fixed)
                        .height(32),
                ])
                .gap(4)
                .height(54)
            };
        let mut content = vec![
            spacer(),
            caption(
                "mail-write-account",
                format!("From {} · {}", self.scope.provider.name(), self.account),
            )
            .height(20),
            field("To", "mail-write-to", "mail-label-to", &c.to, |s| {
                action(Event::Update(0, s))
            }),
            field("Cc", "mail-write-cc", "mail-label-cc", &c.cc, |s| {
                action(Event::Update(1, s))
            }),
            field("Bcc", "mail-write-bcc", "mail-label-bcc", &c.bcc, |s| {
                action(Event::Update(2, s))
            }),
            field(
                "Subject",
                "mail-write-subject",
                "mail-label-subject",
                &c.subject,
                |s| action(Event::Update(3, s)),
            ),
        ];
        let body = if edit {
            peel::editor(
                "mail-write-body",
                "Email body",
                self.generation,
                &c.body,
                |s| action(Event::Update(4, s)),
            )
            .control_style(ControlStyle {
                editor_reveal_below: 12,
                ..appearance::outline(&appearance::theme(), appearance::theme().surface)
            })
        } else {
            let mut text = TextBuffer::default();
            text.push(&c.body);
            document(
                "mail-read-body",
                "Email body",
                text.snapshot().start_at_top(true),
            )
        };
        content.push(
            column([
                caption("mail-label-body", "Message").height(18),
                body.height(160),
            ])
            .gap(4)
            .height(182),
        );
        if !self.files.is_empty() {
            self.file_controls(&mut content, width);
        }
        content.push(spacer());
        parts.push(center(
            column(content)
                .gap(12)
                .padding_xy(0, 8)
                .scroll_y_fit("mail-compose-scroll")
                .scroll_label("Email composer"),
            width,
        ));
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
            let mut footer = vec![
                control(
                    "mail-attach",
                    if narrow { "Attach" } else { "Attach files" },
                    Event::Attach(self.generation),
                )
                .width(if narrow { 80 } else { 128 })
                .accessibility("Attach files")
                .enabled(idle && !self.changed),
                spacer(),
            ];
            if draft.dirty && (draft.local.is_some() || self.error.is_some()) {
                footer.push(
                    control(
                        "mail-save",
                        if narrow { "Retry" } else { "Retry saving" },
                        Event::Retry,
                    )
                    .width(if narrow { 70 } else { 132 })
                    .enabled(idle),
                );
            }
            footer.push(
                control(
                    "mail-review",
                    if narrow { "Review" } else { "Review email" },
                    Event::Review,
                )
                .width(if narrow { 88 } else { 140 })
                .accessibility("Review email, Command or Control Return")
                .enabled(self.reviewable()),
            );
            parts.push(
                spacer()
                    .height(1)
                    .background(appearance::pane_border(appearance::theme().window)),
            );
            parts.push(row(footer).height(36));
        }
    }

    fn status(&self, draft: &Draft) -> &'static str {
        match &self.pending {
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
            _ => self.saved_status(draft),
        }
    }

    fn saved_status(&self, draft: &Draft) -> &'static str {
        if self.unsaved() {
            return "Unsaved. Keep this app open to resume from Drafts.";
        }
        if let Some(status) = &draft.latest {
            let newer = draft.dirty || status.draft_revision != draft.revision;
            if !newer || draft.pending || status.state == MailDispatchState::Accepted {
                return mail_dispatch_message(status.state, newer);
            }
        }
        if draft.pending {
            "The send needs checking. It will not be sent again automatically."
        } else if self.changed {
            "Changes waiting to save."
        } else if draft.local.is_none() {
            "Edits save automatically."
        } else if draft.dirty {
            "Saved on this device."
        } else {
            "Saved on this device and the mail server."
        }
    }
}
