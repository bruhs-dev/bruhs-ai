use super::{Control, EditorChange, EditorSelection, Key, Kind, View};
impl<A> View<A> {
    /// Count the displayed lines of a styled editor, including revealed markup.
    /// Width excludes insets. Returns None if the host paints literal source,
    /// the field has no special runs, or the draft exceeds the measurement limit.
    pub fn presented_lines(&self, width: f64, limit: usize) -> Option<usize> {
        #[cfg(all(feature = "native", target_os = "macos"))]
        if let Kind::Leaf(
            key,
            Control::Editor {
                style: Some(style),
                value,
                document_id,
                presentation: Some(presentation),
                ..
            },
        ) = &self.kind
        {
            return presentation.appkit_rows(key, *document_id, value, style, width, limit);
        }
        let _ = (width, limit);
        None
    }

    /// Present source-based styles and symbols in a multiline editor.
    /// AppKit draws the spans. Other hosts retain editable source text.
    pub fn editor_presentation(mut self, value: crate::edit::Presentation) -> Self {
        let Kind::Leaf(_, Control::Editor { presentation, .. }) = &mut self.kind else {
            panic!("editor_presentation requires an editor")
        };
        *presentation = Some(value);
        self
    }

    /// Activate a displayed header by source position, or use the current
    /// selection when invoked from the keyboard without a specific header.
    pub fn on_editor_header(mut self, action: crate::edit::HeaderAction<A>) -> Self {
        let Kind::Leaf(_, Control::Editor { header, .. }) = &mut self.kind else {
            panic!("on_editor_header requires an editor")
        };
        *header = Some(action);
        self
    }

    /// Handle structural edits in UTF-8. Return None to keep native behavior.
    pub fn on_command(mut self, handler: crate::edit::CommandHandler) -> Self {
        let Kind::Leaf(_, Control::Editor { command, .. }) = &mut self.kind else {
            panic!("on_command requires an editor")
        };
        *command = Some(handler);
        self
    }

    /// Read the desktop selection only for edits matching the predicate. The
    /// handler receives UTF-8 byte offsets, or None during composition or if
    /// the native editor no longer matches this edit.
    pub fn on_edit_selection(
        mut self,
        when: fn(&str) -> bool,
        action: fn(String, Option<std::ops::Range<usize>>) -> A,
    ) -> Self {
        let Kind::Leaf(_, Control::Editor { change_at, .. }) = &mut self.kind else {
            panic!("on_edit_selection requires an editor")
        };
        *change_at = Some(EditorChange { when, action });
        self
    }

    /// Report the UTF-8 start of a changed selection on AppKit. The host
    /// skips composition and snapshots that disagree with the current value.
    pub fn on_cursor(mut self, action: fn(usize) -> A) -> Self {
        let Kind::Leaf(_, Control::Editor { cursor, .. }) = &mut self.kind else {
            panic!("on_cursor requires an editor")
        };
        *cursor = Some(action);
        self
    }

    /// Dismiss a desktop suggestion instead of accepting or navigating it
    /// when the native caret no longer matches the triggering byte offset.
    pub fn guard_suggestions(mut self, byte: usize, dismiss: A) -> Self {
        let Kind::Leaf(_, Control::Editor { caret_guard, .. }) = &mut self.kind else {
            panic!("guard_suggestions requires an editor")
        };
        *caret_guard = Some(Box::new((byte, dismiss)));
        self
    }

    /// Bind unmodified desktop Up and Down in an editor or a plain text field.
    /// A linked list takes precedence over these actions.
    /// Omit the binding to keep native caret movement.
    pub fn on_arrows(mut self, up: A, down: A) -> Self {
        let arrows = match &mut self.kind {
            Kind::Leaf(
                _,
                Control::Editor { arrows, .. }
                | Control::Field {
                    arrows,
                    change: crate::FieldChange::Text(_),
                    ..
                },
            ) => arrows,
            _ => panic!("on_arrows requires an editor or text input"),
        };
        *arrows = Some(Box::new([up, down]));
        self
    }

    /// On desktop, submit with Return when a structural command did not
    /// consume it. Shift-Return and active composition remain native edits.
    /// In a list, Return submits the enclosing form while clicks and Space
    /// keep their row actions.
    pub fn on_submit(mut self, action: A) -> Self {
        if let Kind::Leaf(_, Control::List { viewport, .. }) = &mut self.kind {
            viewport.get_or_insert_default().submit = Some(Box::new(action));
            return self;
        }
        if let Kind::Leaf(_, Control::Field { submit, .. }) = &mut self.kind {
            *submit = Some(Box::new(action));
            return self;
        }
        let Kind::Leaf(
            _,
            Control::Editor {
                command, submit, ..
            },
        ) = &mut self.kind
        else {
            panic!("on_submit requires an editor, input or list")
        };
        command.get_or_insert(|_, _, _| None);
        *submit = Some(action);
        self
    }

    /// Handle Shift-Return in a single-line field, for example to search backwards.
    pub fn on_shift_submit(mut self, action: A) -> Self {
        let Kind::Leaf(_, Control::Field { shift_submit, .. }) = &mut self.kind else {
            panic!("on_shift_submit requires an input")
        };
        *shift_submit = Some(Box::new(action));
        self
    }

    /// Report focus loss separately from Return so a commit need not
    /// steal focus back from the control the user clicked.
    pub fn on_blur(mut self, action: A) -> Self {
        let Kind::Leaf(_, Control::Field { blur, .. } | Control::Editor { blur, .. }) =
            &mut self.kind
        else {
            panic!("on_blur requires an input or editor")
        };
        *blur = Some(Box::new(action));
        self
    }

    /// Bind F2 on the selected row and double-click on the active row
    /// to an existing context command.
    pub fn edit_command(mut self, key: Key) -> Self {
        let Kind::Leaf(_, Control::List { edit_command, .. }) = &mut self.kind else {
            panic!("edit_command requires a list")
        };
        *edit_command = Some(key);
        self
    }

    /// Place this input over a row title on AppKit. Other hosts use the
    /// field's usual layout slot. Mount the list before the field.
    pub fn row_title(mut self, list: Key, id: u64) -> Self {
        let Kind::Leaf(_, Control::Field { row_title, .. }) = &mut self.kind else {
            panic!("row_title requires an input")
        };
        *row_title = Some((list, id));
        self.select_on_focus()
    }

    /// Select the full value when desktop code requests focus for this input.
    /// Ordinary edits and view updates leave the user's selection alone.
    pub fn select_on_focus(mut self) -> Self {
        let Kind::Leaf(
            _,
            Control::Field {
                select_on_focus, ..
            },
        ) = &mut self.kind
        else {
            panic!("select_on_focus requires an input")
        };
        *select_on_focus = true;
        self
    }

    /// Use a borderless field when its parent supplies the surface.
    pub fn plain_field(mut self) -> Self {
        let Kind::Leaf(_, Control::Field { plain, .. }) = &mut self.kind else {
            panic!("plain_field requires an input")
        };
        *plain = true;
        self
    }

    /// Handle a focused field's Tab completion, empty Backspace or primary
    /// Return before ordinary commands. Leave unbound keys to native editing.
    pub fn field_shortcut(mut self, shortcut: crate::Shortcut, action: A) -> Self {
        let Kind::Leaf(
            _,
            Control::Field {
                field_keys,
                change: crate::FieldChange::Text(_),
                ..
            },
        ) = &mut self.kind
        else {
            panic!("field_shortcut requires a text input");
        };
        field_keys.push((shortcut, action));
        self
    }

    /// Forward Up, Down and Return from a text field to a list.
    pub fn navigates(mut self, list: Key) -> Self {
        let Kind::Leaf(_, Control::Field { target, .. }) = &mut self.kind else {
            panic!("navigates requires an input")
        };
        *target = Some(list);
        self
    }

    pub fn on_cancel(mut self, action: A) -> Self {
        let Kind::Leaf(_, Control::Field { cancel, .. }) = &mut self.kind else {
            panic!("on_cancel requires an input")
        };
        *cancel = Some(action);
        self
    }

    /// Read the UTF-8 selection on desktop when the button is pressed.
    /// The ordinary button action remains the fallback for headless input.
    #[must_use]
    pub fn on_editor_selection(
        mut self,
        editor: Key,
        action: fn(std::ops::Range<usize>) -> A,
    ) -> Self {
        let Kind::Leaf(_, Control::Button { selection, .. }) = &mut self.kind else {
            panic!("on_editor_selection requires a button")
        };
        *selection = Some(Box::new(EditorSelection { editor, action }));
        self
    }
}
