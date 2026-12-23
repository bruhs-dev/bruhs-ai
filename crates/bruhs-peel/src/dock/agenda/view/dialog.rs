use super::*;
use peel::{document, editor, TextBuffer};
impl Agenda {
    pub(in crate::dock) fn dialog(
        &self,
        bounds: Rect,
        writable: bool,
        sidebar: &Sidebar,
    ) -> Option<Dialog<Action>> {
        if let Some(dialog) = self.link.dialog(bounds) {
            return Some(dialog);
        }
        if !self.link.editing() {
            if let Some(dialog) = self.history.dialog(
                bounds,
                writable && self.form.is_none() && !self.viewing_note(),
            ) {
                return Some(dialog);
            }
        }
        if self.folder_open() {
            return self.folder_dialog(bounds);
        }
        if self.grid_list.is_some() {
            return Some(self.grid_dialog(bounds));
        }
        if self.drawer {
            let width = 264_f64.min(bounds.width);
            let close = edit(Edit::Drawer(false));
            return Some(Dialog {
                bounds: Rect {
                    x: bounds.width - width,
                    y: 0.,
                    width,
                    height: bounds.height,
                },
                body: column([
                    row([
                        spacer(),
                        conflicts::navigation(
                            button("calendar-drawer-close", "Close", close.clone()).width(76),
                            !sidebar.calendar_reviews().is_empty(),
                        ),
                    ])
                    .height(32),
                    sidebar.calendar_panel(bounds, bounds.height - 32.),
                ])
                .background(appearance::theme().surface),
                dismiss: close,
            });
        }
        if self.inline_note() {
            return None;
        }
        let form = self.form.as_ref()?;
        if let Form::Event(f) = form {
            if !self.confirm {
                if let Some(card) = f.preview() {
                    return Some(card.dialog(self, bounds, sidebar.panel.service.is_some()));
                }
            }
            if let Some(anchor) = f.quick {
                return Some(f.quick_dialog(bounds, anchor, self.error));
            }
            if cfg!(target_os = "macos") && !self.confirm {
                return Some(f.event_dialog(self, sidebar, bounds));
            }
        }
        let (name, title, body, existing, read_only) = match form {
            Form::Note(n) => (
                "Meeting note",
                n.title.as_str(),
                n.body.as_str(),
                n.expected.is_some(),
                !writable && (n.expected.is_some() || n.recording_id.is_some()),
            ),
            Form::Event(f) => (
                "Event",
                f.event.title.as_str(),
                f.event.notes.as_deref().unwrap_or_default(),
                f.existing,
                f.read_only,
            ),
        };
        let mut fields = vec![heading("agenda-heading", name).height(28)];
        let cancel = button(
            "agenda-cancel",
            if read_only { "Close" } else { "Cancel" },
            self.deletion_decision(false),
        );
        let mut actions = vec![];
        if read_only {
            let mut text = TextBuffer::default();
            text.push_styled(title, appearance::theme().heading);
            if let Form::Event(f) = form {
                text.push(&format!("\n{} – {}\nRead only\n\n", f.start, f.end));
            }
            if let Form::Note(note) = form {
                text.push("\nRead only\n\n");
                self.link.controls(note, self.editor_id, false, &mut fields);
            }
            text.push(body);
            fields.push(document(
                "agenda-details",
                if matches!(form, Form::Note(_)) {
                    "Meeting note"
                } else {
                    "Invitation"
                },
                text.snapshot(),
            ));
            actions.push(cancel);
        } else if self.confirm {
            fields.push(label("agenda-question", format!("Delete “{title}”?")));
            actions.extend([
                cancel,
                button("agenda-confirm", "Delete", self.deletion_decision(true)),
            ]);
        } else {
            if let Form::Note(note) = form {
                self.link
                    .controls(note, self.editor_id, writable, &mut fields);
            }
            fields.push(input("agenda-title", "Title", title, |s| edit(Edit::Title(s))).height(34));
            if let Form::Event(f) = form {
                fields.push(
                    row([
                        label("event-color-label", "Color").width(72),
                        spacer(),
                        tab(
                            "event-all-day",
                            if f.event.all_day {
                                "✓ All day"
                            } else {
                                "All day"
                            },
                            Edit::AllDay,
                            f.event.all_day,
                        )
                        .width(102),
                    ])
                    .center_items()
                    .height(30),
                );
                for group in cal::EVENT_COLOR_OPTIONS.chunks(4) {
                    fields.push(
                        row(group.iter().map(|&(token, name)| {
                            tab(
                                token,
                                name,
                                Edit::Color(token),
                                f.event.color.as_deref() == Some(token),
                            )
                        }))
                        .gap(3)
                        .height(28),
                    );
                }
                fields.push(
                    row([
                        label("event-from", "Start").width(54),
                        input("event-start", "YYYY-MM-DDTHH:MM", &f.start, |s| {
                            edit(Edit::Start(s))
                        }),
                    ])
                    .center_items()
                    .height(34),
                );
                if !f.event.all_day {
                    fields.push(
                        row([
                            label("event-to", "End").width(54),
                            input("event-end", "YYYY-MM-DDTHH:MM", &f.end, |s| {
                                edit(Edit::End(s))
                            }),
                        ])
                        .center_items()
                        .height(34),
                    );
                }
            }
            fields.push(editor("agenda-body", "Notes", self.editor_id, body, |s| {
                edit(Edit::Body(s))
            }));
            if matches!(form, Form::Note(_)) {
                if let Some(folders) = self.filing_list() {
                    fields.push(
                        label("note-folders-label", "Folders")
                            .height(18)
                            .control_style(ControlStyle {
                                text: appearance::small_label(),
                                ..Default::default()
                            }),
                    );
                    fields.push(folders);
                }
            }
            if existing {
                actions.push(button("agenda-delete", "Delete", edit(Edit::Delete)));
            }
            actions.push(cancel);
            if !writable && matches!(form, Form::Note(_)) {
                fields.push(
                    label(
                        "note-read-only",
                        "Read-only workspace. Copy this draft before closing.",
                    )
                    .height(22),
                );
            } else {
                actions.push(button("agenda-save", "Save", edit(Edit::Save)));
            }
        }
        if let Some(err) = self.error {
            fields.push(label("agenda-error", err).height(46));
        }
        fields.push(row(actions).height(34));
        let width = (bounds.width - 24.).clamp(0., 576.);
        let height = (bounds.height - 24.).clamp(0., if self.confirm { 220. } else { 510. });
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(fields)
                .padding(16)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss: self.deletion_decision(false),
        })
    }
}
