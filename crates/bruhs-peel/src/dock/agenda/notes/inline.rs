use super::*;
use peel::{editor, input, TextStyle};

impl Agenda {
    pub(in crate::dock::agenda) fn inline_note(&self) -> bool {
        self.viewing_note() && matches!(self.form, Some(Form::Note(_))) && !self.confirm
    }

    pub(super) fn inline_editor(&self, width: f64, writable: bool, fields: &mut Vec<View<Action>>) {
        let Some(Form::Note(draft)) = &self.form else {
            return;
        };
        let theme = appearance::theme();
        let compact = width < 564.;
        let hint = |key, text: &'static str| {
            let lines = appearance::wrapped_lines(text, width.min(760.) - 32., 8.5).clamp(1, 4);
            label(key, text)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(22 * lines)
        };
        let caption = |key, name| {
            label(key, name)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .height(26)
        };
        let field = ControlStyle {
            fill: Some(theme.surface),
            text_padding: Some((10, 8)),
            ..appearance::outline(&theme, theme.surface)
        };
        fields.push(
            heading("agenda-heading", "Edit local meeting note")
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 15,
                        ..theme.heading
                    },
                    ..Default::default()
                })
                .height(28),
        );
        fields.push(hint(
            "note-draft-hint",
            "Draft stays available during navigation. Save before closing the app.",
        ));
        fields.push(caption("note-editor-title", "Title"));
        fields.push(
            input("agenda-title", "Title", &draft.title, |s| {
                edit(Edit::Title(s))
            })
            .control_style(field.clone())
            .height(34),
        );
        fields.push(caption("note-editor-body", "Notes").height(32));
        fields.push(
            editor("agenda-body", "Notes", self.editor_id, &draft.body, |s| {
                edit(Edit::Body(s))
            })
            .control_style(ControlStyle {
                tab_moves_focus: true,
                editor_reveal_below: 44,
                ..field
            })
            .height(220),
        );
        self.link.controls(draft, self.editor_id, writable, fields);
        if let Some(folders) = self.filing_list() {
            fields.push(caption("note-folders-label", "Folders"));
            fields.push(folders);
        }
        if let Some(error) = self.error {
            fields.push(hint("agenda-error", error));
        }
        let mut actions = Vec::new();
        let action_style = ControlStyle {
            tab_moves_focus: true,
            text: TextStyle {
                size: 14,
                font: appearance::medium(),
                ..theme.body
            },
            centered: true,
            radius: 7,
            ..Default::default()
        };
        if writable {
            actions.push(
                button(
                    "agenda-save",
                    "Save note",
                    action(Command::Save(self.editor_id)),
                )
                .control_style(action_style.clone())
                .width(96),
            );
        } else {
            fields.push(hint(
                "note-read-only",
                "Read-only workspace. Copy this draft before closing.",
            ));
        }
        let close = button(
            "agenda-cancel",
            if compact {
                "Close"
            } else {
                "Close editor / discard unsaved changes"
            },
            action(Command::Close(self.editor_id)),
        )
        .control_style(action_style.clone())
        .accessibility("Close note editor");
        actions.push(if compact { close } else { close.width(344) });
        if !compact {
            actions.push(spacer());
        }
        if writable {
            actions.push(
                button(
                    "agenda-delete",
                    "Delete",
                    action(Command::Delete(self.editor_id)),
                )
                .accessibility("Delete meeting note")
                .control_style(action_style)
                .width(78),
            );
        }
        fields.push(row(actions).gap(6).height(34));
        fields.push(spacer().height(28));
    }
}
