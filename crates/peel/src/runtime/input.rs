use super::{App, Completion, Control, Input, Key, Node, Rect, Role, Session};
use std::sync::Arc;

impl<M: App> Session<M> {
    /// Scroll the innermost visible viewport at a window point. Positive
    /// distances move down the content. Native documents handle their own
    /// scrolling outside these regions.
    pub fn scroll_at(&mut self, x: f64, y: f64, distance: f64) -> bool {
        if !distance.is_finite() || distance == 0. {
            return false;
        }
        for target in self.viewports.iter().rev() {
            if target.bounds.contains(x, y) {
                let next = (target.offset + distance).clamp(0., target.limit);
                if (next - target.offset).abs() > f64::EPSILON {
                    self.dispatch((target.change)(next));
                    return true;
                }
            }
        }
        false
    }

    /// Route wheel input only to opted-in documents. Accumulate fractional
    /// lines per document so changing tabs cannot scroll the new shell.
    pub fn scroll_document(&mut self, key: Key, delta: f64, pixels: bool) -> bool {
        let Some(Control::Document {
            scroll_input: Some(binding),
            text,
            ..
        }) = self.node(key).map(|n| &n.control)
        else {
            return false;
        };
        if !delta.is_finite() {
            return false;
        }
        let id = text.identity();
        let previous = self
            .wheel
            .as_ref()
            .filter(|(old, _)| old.same(&id))
            .map_or(0., |(_, n)| *n);
        let lines = previous
            + if pixels {
                delta / f64::from(binding.line_height)
            } else {
                delta
            };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the finite line count is truncated and clamped to ±1024"
        )]
        let whole = lines.trunc().clamp(-1024., 1024.) as i32;
        let action = binding.action;
        self.wheel = Some((id, lines.fract()));
        if whole != 0 {
            self.dispatch(action(whole));
        }
        true
    }

    /// Resolve a fresh, translated desktop keystroke. Native text input and
    /// local choices take precedence over page-wide commands.
    pub fn character(&mut self, ch: char, focus: Option<Key>) -> bool {
        if !ch.is_ascii_graphic() {
            return false;
        }
        let ch = ch.to_ascii_lowercase();
        let group = match focus.map(|key| self.node(key).map(|node| &node.control)) {
            Some(control) if control.is_none_or(Control::accepts_text) => return false,
            Some(Some(Control::Button {
                access_key: Some((group, _)),
                enabled,
                ..
            })) => {
                if !enabled {
                    return false;
                }
                Some(*group)
            }
            _ => None,
        };
        if ch.is_ascii_digit() || group.is_some() {
            let mut matches = self.nodes.iter().filter(|node| {
                if node.bounds.height <= 0. || node.bounds.width <= 0. {
                    return false;
                }
                let Control::Button {
                    digit,
                    access_key,
                    enabled: true,
                    ..
                } = &node.control
                else {
                    return false;
                };
                if ch.is_ascii_digit() {
                    *digit == Some(ch)
                } else {
                    *access_key == group.map(|id| (id, ch))
                }
            });
            if let Some(key) = matches.next().map(|node| node.key) {
                return matches.next().is_none() && self.input(key, Input::Activate);
            }
        }
        if group.is_some() {
            return false;
        }
        let action = if self.dialog.is_some() {
            self.model.dialog_key(ch, focus)
        } else if ch.is_ascii_alphanumeric() || self.model.page_punctuation() {
            self.model.page_key(ch, focus)
        } else {
            None
        };
        let Some(action) = action else {
            return false;
        };
        self.dispatch(action);
        true
    }

    /// Route a number key through the same input and focus checks.
    pub fn digit(&mut self, digit: char, focus: Option<Key>) -> bool {
        digit.is_ascii_digit() && self.character(digit, focus)
    }

    pub(super) fn flush(&mut self) {
        self.deliver_actions();
        self.commit();
    }

    pub(super) fn deliver_actions(&mut self) {
        let mut delivered = 0;
        while let Some(next) = self.context.actions.pop_front() {
            delivered += 1;
            assert!(
                delivered <= 4096,
                "Peel action loop exceeded 4096 deliveries in one update"
            );
            self.model.update(next, &mut self.context);
        }
    }

    /// Reject superseded results even if they were already waiting in the UI queue.
    pub fn complete(&mut self, result: Completion<M::Action>) -> bool {
        self.complete_with_focus(result, |_| false)
    }

    /// Native hosts query only the control named by a live guarded timer.
    pub fn complete_with_focus(
        &mut self,
        result: Completion<M::Action>,
        focused: impl FnOnce(Key) -> bool,
    ) -> bool {
        if !self
            .context
            .owners
            .get(&result.key)
            .is_some_and(|owner| result.owner.ptr_eq(&Arc::downgrade(owner)))
        {
            return false;
        }
        self.context.owners.remove(&result.key);
        if result.unless_focused.is_some_and(focused) {
            return false;
        }
        self.dispatch(result.action);
        true
    }

    /// Simulate an editor command and return its new UTF-8 selection. A native
    /// backend applies the same replacement through the platform undo manager.
    pub fn editor_command(
        &mut self,
        key: Key,
        selection: std::ops::Range<usize>,
        command: crate::edit::Command,
    ) -> Option<std::ops::Range<usize>> {
        let Control::Editor {
            value,
            command: Some(handler),
            ..
        } = &self.node(key)?.control
        else {
            return None;
        };
        value.get(selection.clone())?;
        let Some((change, next)) =
            crate::edit::resolve_command(*handler, value, selection.clone(), command)
        else {
            if command == crate::edit::Command::Enter && self.input(key, Input::Activate) {
                let Control::Editor { value, .. } = &self.node(key)?.control else {
                    return None;
                };
                return Some(if value.get(selection.clone()).is_some() {
                    selection
                } else {
                    value.len()..value.len()
                });
            }
            return None;
        };
        self.input(key, Input::Edit(next));
        Some(change.selection)
    }

    /// Native desktop hosts supply a snapshot lazily for buttons and
    /// selection-aware edits. Reject stale, composing or invalid ranges.
    pub fn input_with_selection(
        &mut self,
        key: &str,
        event: Input,
        read: impl FnOnce(Key) -> Option<(String, std::ops::Range<usize>)>,
    ) -> bool {
        let Some(node) = self.node(key) else {
            return false;
        };
        match (&node.control, event) {
            (
                Control::Editor {
                    cursor: Some(action),
                    ..
                },
                Input::EditorCursor,
            ) => {
                let Some(range) = self.editor_range(node.key, read) else {
                    return false;
                };
                self.dispatch(action(range.start));
            }
            (
                Control::Editor {
                    header: Some(action),
                    presentation: Some(_),
                    value,
                    ..
                },
                Input::EditorHeader(start, bounds),
            ) => {
                if start.is_some_and(|at| !value.is_char_boundary(at)) {
                    return false;
                }
                let Some(selection) = self.editor_range(node.key, read) else {
                    return false;
                };
                let anchor = bounds.map(|[x, y, w, h]| Rect {
                    x: x.into(),
                    y: y.into(),
                    width: w.into(),
                    height: h.into(),
                });
                self.dispatch_button(anchor, action(start, selection));
            }
            (
                Control::Editor {
                    value,
                    change_at: Some(binding),
                    ..
                },
                Input::Edit(next),
            ) if *value != next && (binding.when)(&next) => {
                let range = read(node.key).and_then(|(source, range)| {
                    (source == next && next.get(range.clone()).is_some()).then_some(range)
                });
                self.dispatch((binding.action)(next, range));
            }
            (
                Control::Editor {
                    caret_guard: Some(guard),
                    ..
                },
                event @ (Input::Activate | Input::Up | Input::Down),
            ) => {
                if self.editor_range(node.key, read) == Some(guard.0..guard.0) {
                    return self.input(key, event);
                }
                self.dispatch(guard.1.clone());
            }
            (
                Control::Button {
                    selection: Some(binding),
                    enabled: true,
                    ..
                },
                Input::Activate,
            ) => {
                let range = if let Some(Control::Document {
                    text,
                    key_input: Some(_),
                    ..
                }) = self.node(binding.editor).map(|n| &n.control)
                {
                    let Some((source, range)) = read(binding.editor) else {
                        return false;
                    };
                    if source != text.text() || source.get(range.clone()).is_none() {
                        return false;
                    }
                    range
                } else if let Some(range) = self.editor_range(binding.editor, read) {
                    range
                } else {
                    return false;
                };
                self.dispatch_button(
                    self.window_rect(node.scroll, node.bounds),
                    (binding.action)(range),
                );
            }
            (_, other) => return self.input(key, other),
        }
        true
    }

    pub(super) fn dispatch_button(&mut self, anchor: Option<Rect>, action: M::Action) {
        self.context.button_anchor = anchor;
        self.dispatch(action);
        self.context.button_anchor = None;
    }

    /// Deliver a native menu choice with the current bounds of the source row.
    /// As with other row input, the stable ID determines the target.
    pub fn context_menu_at(&mut self, key: &str, id: u64, command: Key, anchor: Rect) -> bool {
        self.context.menu_anchor = Some(anchor);
        let handled = self.input(key, Input::ContextMenu(id, command));
        self.context.menu_anchor = None;
        handled
    }

    /// Deliver a quick row action with the bounds of its row and of the
    /// pressed button, read through [`Context::menu_anchor`](super::Context::menu_anchor) and
    /// [`Context::button_anchor`](super::Context::button_anchor).
    pub fn row_action_at(
        &mut self,
        key: &str,
        id: u64,
        command: Key,
        anchors: (Rect, Rect),
    ) -> bool {
        self.context.button_anchor = Some(anchors.1);
        let handled = self.context_menu_at(key, id, command, anchors.0);
        self.context.button_anchor = None;
        handled
    }

    /// Deliver local pointer or keyboard input only to a mounted interactive canvas.
    pub fn draw_input(&mut self, key: &str, event: crate::DrawEvent) -> bool {
        let Some(Control::Canvas {
            drawing: Some(layer),
            ..
        }) = self.node(key).map(|node| &node.control)
        else {
            return false;
        };
        let Some(action) = (layer.change)(event) else {
            return false;
        };
        self.dispatch(action);
        true
    }

    fn disclosure_input(&mut self, index: usize, event: &Input) -> Option<bool> {
        let node = &self.nodes[index];
        let Control::List { rows, activate, .. } = &node.control else {
            return None;
        };
        if !rows.has_disclosures() {
            return None;
        }
        let header = |id: u64| rows.position(id).and_then(|i| rows.disclosure_at(i));
        let (id, keyboard) = match *event {
            Input::Activate | Input::Extend | Input::ToggleCheck | Input::EditRow => {
                (node.selected?, true)
            }
            Input::Open(id) | Input::ExtendOpen(id) => (id, false),
            Input::DoubleClick(id) | Input::Check(id, _) | Input::ContextMenu(id, _) => {
                return header(id).map(|_| false);
            }
            _ => return None,
        };
        header(id)?;
        if matches!(event, Input::EditRow) {
            return Some(false);
        }
        let activate = *activate;
        let key = node.key;
        if keyboard {
            self.context.select_in_place(key, id);
            let list = &mut self.nodes[index];
            list.selected = Some(id);
            list.retained = Some(id);
        }
        self.dispatch(activate(id));
        Some(true)
    }

    /// Returns whether the target handled the event. Unknown keys and stale
    /// row activations are harmless, including after a list has been replaced.
    pub fn input(&mut self, key: &str, event: Input) -> bool {
        let Some(index) = self.node_index(key) else {
            return false;
        };
        if matches!(
            self.nodes[index].control,
            Control::Field { enabled: false, .. }
        ) {
            return false;
        }
        if let Some(handled) = self.disclosure_input(index, &event) {
            return handled;
        }
        let node = &self.nodes[index];
        let action = match (&node.control, event) {
            (
                Control::List {
                    viewport: Some(viewport),
                    rows,
                    ..
                },
                Input::RowsAbove(id, count),
            ) if rows.position(id).is_some() => {
                let Some(notify) = viewport.above else {
                    return false;
                };
                notify(id, count)
            }
            (
                Control::Button {
                    radio: Some((group, _)),
                    enabled: true,
                    ..
                },
                direction @ (Input::Left | Input::Right | Input::Home | Input::End),
            ) => {
                let eligible = |n: &&Node<M::Action>| {
                    n.bounds.height > 0.
                        && n.bounds.width > 0.
                        && matches!(&n.control, Control::Button { radio: Some((g, _)), enabled: true, .. } if g == group)
                };
                let target = match direction {
                    Input::Left => self.nodes[..index]
                        .iter()
                        .rev()
                        .find(eligible)
                        .or_else(|| self.nodes.iter().rev().find(eligible)),
                    Input::Right => self.nodes[index + 1..]
                        .iter()
                        .find(eligible)
                        .or_else(|| self.nodes.iter().find(eligible)),
                    Input::Home => self.nodes.iter().find(eligible),
                    Input::End => self.nodes.iter().rev().find(eligible),
                    _ => unreachable!(),
                };
                let Some(target) = target else { return false };
                let Control::Button { action, .. } = &target.control else {
                    unreachable!()
                };
                self.context.focus(target.key);
                if target.key != node.key {
                    self.dispatch_button(
                        self.window_rect(target.scroll, target.bounds),
                        action.clone(),
                    );
                }
                return true;
            }
            (
                Control::Button {
                    focus_group: Some(group),
                    enabled: true,
                    ..
                },
                direction @ (Input::Up
                | Input::Down
                | Input::Left
                | Input::Right
                | Input::Home
                | Input::End),
            ) => {
                let candidate = |n: &&Node<M::Action>| {
                    n.bounds.height > 0.
                        && n.bounds.width > 0.
                        && matches!(&n.control, Control::Button { focus_group: Some(g), enabled: true, .. } if g == group)
                };
                let target = match direction {
                    Input::Up | Input::Left => self.nodes[..index].iter().rev().find(candidate),
                    Input::Down | Input::Right => self.nodes[index + 1..].iter().find(candidate),
                    Input::Home => self.nodes.iter().find(candidate),
                    Input::End => self.nodes.iter().rev().find(candidate),
                    _ => unreachable!(),
                };
                if matches!(direction, Input::Left | Input::Right)
                    && target.is_none_or(|next| next.bounds.y != node.bounds.y)
                {
                    return false;
                }
                self.context.focus(target.unwrap_or(node).key);
                return true;
            }
            (Control::Divider { change, .. }, Input::Divider(event)) => change(event),
            (
                Control::Editor {
                    arrows: Some(actions),
                    ..
                }
                | Control::Field {
                    target: None,
                    arrows: Some(actions),
                    ..
                },
                key @ (Input::Up | Input::Down),
            ) => actions[usize::from(matches!(key, Input::Down))].clone(),
            (
                Control::Editor {
                    submit: Some(action),
                    ..
                },
                Input::Activate,
            ) => action.clone(),
            (
                Control::Field {
                    submit: Some(action),
                    ..
                },
                Input::Activate,
            )
            | (
                Control::Field {
                    shift_submit: Some(action),
                    ..
                },
                Input::Extend,
            )
            | (
                Control::Field {
                    blur: Some(action), ..
                }
                | Control::Editor {
                    blur: Some(action), ..
                },
                Input::Blur,
            ) => action.as_ref().clone(),
            (
                Control::List {
                    edit_command: Some(command),
                    ..
                },
                Input::EditRow,
            ) => {
                let Some(id) = node.selected else {
                    return false;
                };
                return self.input(key, Input::ContextMenu(id, command));
            }
            (
                Control::List {
                    active: Some(active),
                    edit_command: Some(command),
                    ..
                },
                Input::DoubleClick(id),
            ) if id == *active => {
                return self.input(key, Input::ContextMenu(id, command));
            }
            (
                Control::List {
                    rows,
                    check: Some(check),
                    ..
                },
                input @ (Input::Check(..) | Input::ToggleCheck),
            ) => {
                let (id, desired) = match input {
                    Input::Check(id, desired) => (id, Some(desired)),
                    _ => {
                        let Some(id) = node.selected.or_else(|| rows.first_selectable()) else {
                            return false;
                        };
                        (id, None)
                    }
                };
                let Some(current) = rows.position(id).and_then(|i| rows.items()[i].checked) else {
                    return false;
                };
                if desired == Some(current) {
                    return false;
                }
                check(id, !current)
            }
            (
                Control::List {
                    rows,
                    context: Some(handler),
                    ..
                },
                Input::ContextMenu(id, key),
            ) => {
                let Some(index) = rows.position(id) else {
                    return false;
                };
                let item = &rows.items()[index];
                if !item.allows_command(key) {
                    return false;
                }
                handler(id, key)
            }
            (
                Control::Document {
                    key_input: Some(handler),
                    ..
                },
                Input::DocumentKey(key),
            ) => handler(key),
            (Control::Document { text, .. }, Input::Widget(id, message)) => {
                let target = crate::MediaPresentation::Widget(node.key, id);
                if message.len() > crate::runtime::MAX_WIDGET_PACKET
                    || !text
                        .media()
                        .iter()
                        .any(|anchor| anchor.presentation == target)
                {
                    return false;
                }
                let Some(action) = self.model.widget_message(node.key, id, message) else {
                    return false;
                };
                action
            }
            (Control::Document { actions, .. }, Input::Open(id)) => {
                let Some(target) = actions.iter().find(|target| target.id() == id) else {
                    return false;
                };
                target.action.clone()
            }
            (
                Control::Button {
                    action,
                    enabled: true,
                    radio,
                    ..
                },
                Input::Activate,
            ) => {
                if radio.is_some() {
                    self.context.focus(node.key);
                }
                self.dispatch_button(self.window_rect(node.scroll, node.bounds), action.clone());
                return true;
            }
            (Control::Editor { value, change, .. }, Input::Edit(next)) if *value != next => {
                change(next)
            }
            (
                Control::Field {
                    value,
                    change: crate::FieldChange::Text(change),
                    ..
                },
                Input::Edit(next),
            ) if *value != next => change(next),
            (
                Control::Field {
                    change: crate::FieldChange::Secret { change, .. },
                    ..
                },
                Input::Secret(text),
            ) => change(text),
            (
                Control::Field {
                    cancel: Some(cancel),
                    ..
                },
                Input::Cancel,
            ) => cancel.clone(),
            (
                Control::Field {
                    target: Some(list), ..
                },
                event @ (Input::Up | Input::Down | Input::Activate | Input::Extend),
            ) if self
                .node(list)
                .is_some_and(|n| n.control.role() == Role::List) =>
            {
                return self.input(list, event);
            }
            (_, Input::Cancel) => match self.model.cancel(node.key) {
                Some(action) => action,
                None if self.dialog.is_some() => return self.dismiss_dialog(),
                None => return false,
            },
            (
                Control::List {
                    rows,
                    activate,
                    extend,
                    viewport,
                    wrap,
                    ..
                },
                event,
            ) => {
                let Some(selected) = node.selected.or_else(|| rows.first_selectable()) else {
                    return false;
                };
                let Some(index) = rows.position(selected) else {
                    return false;
                };
                if matches!(event, Input::Activate) {
                    if let Some(action) = viewport.as_ref().and_then(|v| v.submit.as_deref()) {
                        self.dispatch(action.clone());
                        return true;
                    }
                }
                let id = match event {
                    Input::Activate | Input::Extend => selected,
                    Input::Select(id) | Input::Open(id) | Input::ExtendOpen(id)
                        if rows.selectable(id) =>
                    {
                        id
                    }
                    Input::Down if node.selected.is_none() => selected,
                    Input::Up | Input::Down if rows.has_headers() => {
                        rows.step_past_headers(index, matches!(event, Input::Up))
                    }
                    Input::Home | Input::End if rows.has_headers() => {
                        match rows.edge_row(matches!(event, Input::End)) {
                            Some(id) => id,
                            None => return false,
                        }
                    }
                    Input::Up if *wrap && index == 0 => {
                        rows.items().last().expect("selected row").id
                    }
                    Input::Down if *wrap && index + 1 == rows.items().len() => rows.items()[0].id,
                    Input::Up => rows.items()[index.saturating_sub(1)].id,
                    Input::Down => rows.items()[(index + 1).min(rows.items().len() - 1)].id,
                    _ => return false,
                };
                let handler = if matches!(event, Input::Extend | Input::ExtendOpen(_)) {
                    extend.unwrap_or(*activate)
                } else {
                    *activate
                };
                if let Some(list) = self.nodes.iter_mut().find(|n| n.key == key) {
                    list.selected = Some(id);
                    list.retained = Some(id);
                    list.preserve_scroll = false;
                }
                if matches!(
                    event,
                    Input::Select(_) | Input::Up | Input::Down | Input::Home | Input::End
                ) {
                    return true;
                }
                handler(id)
            }
            _ => return false,
        };
        self.dispatch(action);
        true
    }
}
