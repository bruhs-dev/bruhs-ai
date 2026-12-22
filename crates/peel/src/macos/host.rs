mod appearance;
mod focus;
mod presentation;
pub(super) mod zoom;
use super::mounted::{framed_field, is_image};
use super::*;
pub(super) use appearance::apply_theme;

pub(super) struct Covered {
    content: Retained<Content>,
    controls: HashMap<Key, Mounted>,
    areas: HashMap<Key, area::Area>,
    held: Option<(Key, rows::Held)>,
    refresh_theme: bool,
}

fn hold_row(controls: &HashMap<Key, Mounted>, key: Key, held: Option<rows::Held>) {
    if let Some(control) = controls.get(key) {
        if let Widget::List(_, table) = &control.widget {
            control.target.set_held(table, held);
        }
    }
}

pub(super) struct Host<M: App> {
    pub(super) compact: compact::State,
    pub(super) tooltip: rows::tooltip::State,
    pub(super) preview: Option<(Retained<NSView>, f64, Option<&'static str>)>,
    pub(super) move_mark: Option<(Key, Retained<NSView>)>,
    pub(super) suspended: crate::runtime::SuspendedEditors<Mounted>,
    pub(super) covered: Option<Covered>,
    pub(super) presentation: presentation::Presentation,
    pub(super) row_opener: Option<(Key, rows::Held)>,
    pub(super) theme: Option<Theme>,
    pub(super) scrollbars: Option<crate::ScrollbarStyle>,
    pub(super) window: Retained<NSWindow>,
    pub(super) content: Retained<Content>,
    pub(super) mounted: HashMap<Key, Mounted>,
    pub(super) areas: HashMap<Key, area::Area>,
    #[cfg(feature = "reference-appkit")]
    pub(super) drawn: Option<drawn::Buttons>,
    pub(super) ui: Session<M>,
    pub(super) zoom: f64,
}

impl<M: App> Host<M> {
    fn dialog_button(&mut self, key: DialogKey) -> bool {
        let first = self.window.firstResponder();
        if let DialogKey::Tab { reverse } = key {
            if self.tab_dismisses_dialog(reverse, first.as_deref()) {
                return self.event(Event::Dismiss);
            }
        }
        if matches!(
            key,
            DialogKey::Move(Input::Up | Input::Down) | DialogKey::Cancel
        ) {
            if let Some((&id, _)) = self.mounted.iter().find(|(_, control)| {
                matches!(&control.widget, Widget::Editor(editor) if control.focused(first.as_deref())
                    && !NSTextInputClient::hasMarkedText(&*editor.view))
            }) {
                let input = match key {
                    DialogKey::Move(direction) => direction,
                    _ => Input::Cancel,
                };
                return self.event(Event::Input(id, input));
            }
        }
        if matches!(key, DialogKey::Cancel) {
            if let Some((&id, _)) = self.mounted.iter().find(|(_, control)| {
                control.focused(first.as_deref())
                    && matches!(control.role, Role::Document | Role::List | Role::Button)
            }) {
                return self.event(Event::Input(id, Input::Cancel));
            }
            return false;
        }
        if self.covered.is_none() && !matches!(key, DialogKey::Move(_)) {
            return self.page_button_key(key, first.as_deref());
        }
        let Some((&id, control)) = self.mounted.iter().find(|(id, control)| {
            let enabled = match &control.widget {
                Widget::Editor(editor) if matches!(key, DialogKey::Tab { .. }) => {
                    !NSTextInputClient::hasMarkedText(&*editor.view) && self.tab_moves_focus(id)
                }
                Widget::Field(field, _, _) if matches!(key, DialogKey::Tab { .. }) => {
                    field.isEnabled()
                        && self.tab_moves_focus(id)
                        && !Self::composing(first.as_deref())
                }
                Widget::Button(button) => button.isEnabled(),
                #[cfg(feature = "reference-appkit")]
                Widget::Drawn(button) => button.enabled(),
                _ => false,
            };
            enabled && control.focused(first.as_deref())
        }) else {
            return false;
        };
        match key {
            DialogKey::Move(direction) => {
                let revision = self.ui.revision();
                if !self.ui.input(id, direction) {
                    return false;
                }
                if self.ui.revision() != revision {
                    self.sync(false);
                    return true;
                }
                self.ui
                    .take_focus()
                    .and_then(|key| self.mounted.get(key))
                    .is_some_and(|target| self.window.makeFirstResponder(Some(target.responder())))
            }
            DialogKey::Activate => self.event(Event::Input(id, Input::Activate)),
            DialogKey::Cancel => unreachable!(),
            DialogKey::Tab { reverse } => self.tab_from(control, reverse),
        }
    }

    fn menu_anchor(&self, key: Key, id: u64) -> Option<crate::Rect> {
        let Control::List { rows, .. } = &self.ui.node(key)?.control else {
            return None;
        };
        let Widget::List(_, table) = &self.mounted.get(key)?.widget else {
            return None;
        };
        let row = table.rectOfRow(isize::try_from(rows.position(id)?).ok()?);
        let viewport = table.visibleRect();
        if row.origin.y + row.size.height <= viewport.origin.y
            || row.origin.y >= viewport.origin.y + viewport.size.height
        {
            return None;
        }
        let rect = table.convertRect_toView(row, Some(&self.content));
        Some(crate::Rect {
            x: rect.origin.x,
            y: self.content.bounds().size.height - rect.origin.y - rect.size.height,
            width: rect.size.width,
            height: rect.size.height,
        })
    }

    fn row_command(&mut self, key: Key, id: u64, command: Key, button: Option<NSRect>) -> bool {
        let opened_by = button.is_some().then_some(command);
        self.row_opener = Some((key, rows::Held { id, opened_by }));
        let Some(anchor) = self.menu_anchor(key, id) else {
            return self.ui.input(key, Input::ContextMenu(id, command));
        };
        let Some(frame) = button else {
            return self.ui.context_menu_at(key, id, command, anchor);
        };
        let rect = self.content.convertRect_fromView(frame, None);
        let pressed = crate::Rect {
            x: rect.origin.x,
            y: self.content.bounds().size.height - rect.origin.y - rect.size.height,
            width: rect.size.width,
            height: rect.size.height,
        };
        self.ui.row_action_at(key, id, command, (anchor, pressed))
    }

    fn open_row_menu(&self, key: Key, id: u64) {
        let Some(control) = self.mounted.get(key) else {
            return;
        };
        let Widget::List(_, table) = &control.widget else {
            return;
        };
        control.target.ivars().reopen.set(Some(id));
        use objc2_foundation::NSObjectNSDelayedPerforming;
        // SAFETY: The selector takes the list this target serves. The run
        // loop retains both until it runs, after the host borrow ends.
        unsafe {
            control.target.performSelector_withObject_afterDelay(
                sel!(peelOpenRowMenu:),
                Some(table),
                0.,
            );
        }
    }

    fn sync_held_row(&mut self) {
        let Some(covered) = self.covered.as_mut() else {
            return;
        };
        let next = self.ui.model().dialog_row().map(|(key, id)| {
            let opened_by = [self.row_opener, covered.held]
                .into_iter()
                .flatten()
                .find(|&(k, held)| k == key && held.id == id)
                .and_then(|(_, held)| held.opened_by);
            (key, rows::Held { id, opened_by })
        });
        if covered.held == next {
            return;
        }
        if let Some((key, _)) = covered.held {
            hold_row(&covered.controls, key, None);
        }
        if let Some((key, held)) = next {
            hold_row(&covered.controls, key, Some(held));
        }
        covered.held = next;
    }

    pub(super) fn event(&mut self, event: Event) -> bool {
        if matches!(event, Event::CompactTick) {
            return self.compact.tick(&self.window);
        }
        if !matches!(
            event,
            Event::RowTooltip(_)
                | Event::Focus
                | Event::Pointer(Some(_))
                | Event::Motion
                | Event::Ready(_)
                | Event::Local
                | Event::ScrollbarHover(..)
        ) {
            self.tooltip.dismiss();
        }
        self.report_scroll_offsets();
        let handled = match event {
            Event::CompactTick => unreachable!(),
            Event::RowTooltip(signal) => {
                self.row_tooltip(signal);
                return true;
            }
            #[cfg(feature = "reference-appkit")]
            Event::DrawnPress(key) => {
                if !matches!(self.mounted.get(key).map(|m| &m.widget), Some(Widget::Drawn(view)) if view.enabled())
                {
                    return false;
                }
                return self.event(Event::Input(key, Input::Activate));
            }
            Event::ScrollbarHover(key, over) => {
                if self.ui.hover_scrollbar(key, over) {
                    self.sync_fills();
                }
                return true;
            }
            Event::Pointer(point) => {
                if self.ui.hover_at(point) {
                    self.sync_reveals();
                    self.sync_fills();
                }
                return true;
            }
            Event::Motion => {
                let covered = self.covered.iter().flat_map(|c| c.controls.values());
                for control in self.mounted.values().chain(covered) {
                    if let Widget::List(_, table) = &control.widget {
                        control.target.refresh_pulses(table);
                    }
                }
                return false;
            }
            Event::Range(_) | Event::CancelRange => {
                #[cfg(feature = "reference-appkit")]
                if matches!(event, Event::CancelRange) && self.drawn.is_some() {
                    for m in self.mounted.values() {
                        if let Widget::Drawn(view) = &m.widget {
                            view.cancel();
                        }
                    }
                }
                use crate::ViewportPointer::*;
                if let Event::Range(press) = &event {
                    if press.r#type() == NSEventType::LeftMouseDown {
                        if let Some((key, input)) =
                            editor::click(&self.window, &self.mounted, press)
                        {
                            return self.event(Event::Input(key, input));
                        }
                    }
                    if press.r#type() == NSEventType::LeftMouseDown && press.clickCount() == 2 {
                        let (x, y) = super::pointer::location(&self.content, press);
                        if self.ui.double_click_at(x, y) {
                            self.sync(false);
                            return true;
                        }
                    }
                }
                let pointer = if let Event::Range(event) = event {
                    let point = self
                        .content
                        .convertPoint_fromView(event.locationInWindow(), None);
                    let y = self.content.bounds().size.height - point.y;
                    match event.r#type() {
                        NSEventType::LeftMouseDown => Press(point.x, y),
                        NSEventType::LeftMouseDragged => Move(point.x, y),
                        _ => Release(point.x, y),
                    }
                } else {
                    Cancel
                };
                let revision = self.ui.revision();
                if !self.ui.viewport_pointer(pointer) {
                    return false;
                }
                if self.ui.revision() == revision {
                    self.sync_fills();
                    return true;
                }
                true
            }
            Event::Row(pointer) => {
                let revision = self.ui.revision();
                let previous = self.ui.row_drop_target();
                let consumed = self.ui.row_pointer(pointer);
                self.sync_preview();
                self.sync_move_mark();
                if revision == self.ui.revision() {
                    if previous != self.ui.row_drop_target() {
                        self.sync_fills();
                    }
                    return consumed;
                }
                true
            }
            Event::Wheel(event) => {
                let point = self
                    .content
                    .convertPoint_fromView(event.locationInWindow(), None);
                let precise = event.hasPreciseScrollingDeltas();
                let delta = event.scrollingDeltaY();
                if self.ui.scroll_at(
                    point.x,
                    self.content.bounds().size.height - point.y,
                    -delta * if precise { 1. } else { 40. },
                ) {
                    true
                } else if let Some(key) = self.mounted.iter().find_map(|(&key, m)| {
                    let view = m.view();
                    let visible = view.convertRect_toView(view.visibleRect(), Some(&self.content));
                    (m.role == Role::Document && self.content.mouse_inRect(point, visible))
                        .then_some(key)
                }) {
                    self.ui.scroll_document(key, delta, precise)
                } else {
                    false
                }
            }
            Event::DialogButton(key) => return self.dialog_button(key),
            Event::Release(key) => self.ui.release_shortcut(key),
            Event::DocumentKey(_)
            | Event::Character(_)
            | Event::Shortcut(..)
            | Event::ControlReturn(_)
            | Event::Paste => {
                let first = self.window.firstResponder();
                if first
                    .as_deref()
                    .and_then(|v| v.downcast_ref::<NSTextView>())
                    .is_some_and(NSTextInputClient::hasMarkedText)
                {
                    return false;
                }
                let focus = self
                    .mounted
                    .iter()
                    .find_map(|(&key, control)| control.focused(first.as_deref()).then_some(key));
                match event {
                    Event::DocumentKey(event) => {
                        let Some(key) = focus else { return false };
                        if !matches!(
                            self.ui.node(key).map(|n| &n.control),
                            Some(Control::Document {
                                key_input: Some(_),
                                ..
                            })
                        ) {
                            return false;
                        }
                        document::key_input(&event)
                            .is_some_and(|input| self.ui.input(key, Input::DocumentKey(input)))
                    }
                    Event::Character(ch) => self.ui.character(ch, focus),
                    Event::Paste => self.ui.paste_command(focus, |editor| {
                        let Widget::Editor(e) = &self.mounted.get(editor)?.widget else {
                            return None;
                        };
                        Some(editor::selection(&e.view))
                    }),
                    Event::ControlReturn(repeat) => self.ui.control_return(focus, repeat),
                    Event::Shortcut(shortcut, code, repeat) => {
                        self.ui
                            .press_shortcut(shortcut, focus, code, repeat, |editor| {
                                let Widget::Editor(e) = &self.mounted.get(editor)?.widget else {
                                    return None;
                                };
                                (!NSTextInputClient::hasMarkedText(&*e.view))
                                    .then(|| editor::selection(&e.view))
                            })
                    }
                    _ => unreachable!(),
                }
            }
            Event::Input(key, Input::ContextMenu(id, command)) => {
                self.row_command(key, id, command, None)
            }
            Event::RowAction(key, id, command, frame) => {
                self.row_command(key, id, command, Some(frame))
            }
            Event::Drawing(key, event) => self.ui.draw_input(key, event),
            Event::Input(key, input) => {
                if let Some(handled) = self.editor_reflow(key, &input) {
                    if handled {
                        self.sync(false);
                    }
                    return handled;
                }
                let revision = self.ui.revision();
                if !self.ui.input_with_selection(key, input, |editor| {
                    match &self.mounted.get(editor)?.widget {
                        Widget::Document(d) => Some(editor::selection(&d.view)),
                        Widget::Editor(e) if !NSTextInputClient::hasMarkedText(&*e.view) => {
                            Some(editor::selection(&e.view))
                        }
                        _ => None,
                    }
                }) {
                    return false;
                }
                if revision == self.ui.revision() {
                    for node in self.ui.nodes() {
                        if let Control::List { rows, .. } = &node.control {
                            if let Widget::List(_, table) = &self.mounted[node.key].widget {
                                Mounted::select(table, rows, node.selected, false, false);
                            }
                        }
                    }
                    return true;
                }
                true
            }
            Event::FullScreen(entered) => {
                self.presentation.settled(entered);
                return self.event(Event::Resize);
            }
            Event::Resize => {
                self.sync_window_size(true);
                true
            }
            Event::Active(active) => {
                self.ui.set_active(active);
                true
            }
            Event::Local => true,
            Event::DragFiles(point) => {
                let accepts = point
                    .and_then(|(x, y)| self.ui.drop_zone_at(x, y))
                    .is_some();
                if self.ui.drag_files(point) {
                    self.sync_fills();
                }
                return accepts;
            }
            Event::DropFiles(x, y, paths) => {
                let taken = self.ui.drop_files(x, y, paths);
                if !taken {
                    self.sync_fills();
                }
                taken
            }
            Event::Focus => {
                let first = self.window.firstResponder();
                let focus = self
                    .mounted
                    .iter()
                    .find_map(|(&key, control)| control.focused(first.as_deref()).then_some(key));
                let changed = self.ui.set_focus(focus);
                self.sync_reveals();
                changed
            }
            Event::Dismiss => self.ui.dismiss_dialog(),
            Event::Alert(target) => {
                let opened = self.ui.activate_alert(&target);
                if opened {
                    self.window.makeKeyAndOrderFront(None);
                    self.ui.set_active(self.window.isKeyWindow());
                }
                opened
            }
            Event::Ready(result) => result.downcast::<Completion<M::Action>>().is_ok_and(|v| {
                self.ui.complete_with_focus(*v, |key| {
                    self.mounted.get(key).is_some_and(|control| {
                        control.focused(self.window.firstResponder().as_deref())
                    })
                })
            }),
        };
        if handled {
            self.sync(false);
        }
        handled
    }

    fn sync_dialog(&mut self) {
        if let Some(bounds) = self.ui.dialog_bounds() {
            if self.covered.is_none() {
                let layer = Content::alloc(self.window.mtm()).set_ivars(Surface::default());
                // SAFETY: This allocated NSView subclass has initialized Rust ivars.
                let layer: Retained<Content> =
                    unsafe { msg_send![super(layer),initWithFrame:self.content.bounds()] };
                layer.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                layer.setWantsLayer(true);
                layer.setAccessibilityModal(true);
                layer.setAccessibilityIdentifier(Some(&NSString::from_str("peel-dialog")));
                for control in self.mounted.values() {
                    control.view().setAccessibilityHidden(true);
                    if let Widget::List(_, table) = &control.widget {
                        control.target.set_covered(table, true);
                    }
                }
                for area in self.areas.values() {
                    area.set_covered(true);
                }
                self.content
                    .ivars()
                    .covered_background
                    .set(self.theme.map(|t| t.window));
                area::clear_covered_fills(&self.content, &self.content.ivars().fills);
                self.content.ivars().modal.replace(Some(layer.clone()));
                self.content.addSubview(&layer);
                self.covered = Some(Covered {
                    content: std::mem::replace(&mut self.content, layer),
                    controls: std::mem::take(&mut self.mounted),
                    areas: std::mem::take(&mut self.areas),
                    held: None,
                    refresh_theme: false,
                });
            }
            #[cfg(feature = "webview")]
            if let Some(covered) = &mut self.covered {
                covered.controls.retain(|_, mounted| {
                    if matches!(&mounted.widget, Widget::Web(page) if page.retired()) {
                        mounted.unmount();
                        return false;
                    }
                    true
                });
            }
            self.sync_held_row();
            self.content.ivars().dialog.set(Some(bounds));
            let backdrop = Some(
                self.ui
                    .model()
                    .dialog_backdrop()
                    .unwrap_or((crate::Rgb(0, 0, 0), 107)),
            );
            if self.content.ivars().backdrop.replace(backdrop) != backdrop {
                self.content.setNeedsDisplay(true);
            }
        } else if let Some(previous) = self.covered.take() {
            if let Some((key, _)) = previous.held {
                hold_row(&previous.controls, key, None);
            }
            #[cfg(feature = "webview")]
            for (key, restored) in &previous.controls {
                if let (
                    Widget::Document(to),
                    Some(Widget::Document(from)),
                    Some(Control::Document { text, .. }),
                ) = (
                    &restored.widget,
                    self.mounted.get(key).map(|m| &m.widget),
                    self.ui.node(key).map(|n| &n.control),
                ) {
                    to.adopt_widgets(from, text);
                }
            }
            self.content.removeFromSuperview();
            previous.content.ivars().modal.take();
            self.content = previous.content;
            self.mounted = previous.controls;
            self.areas = previous.areas;
            self.content.ivars().covered_background.set(None);
            if previous.refresh_theme {
                self.refresh_controls();
            }
            for area in self.areas.values() {
                area.set_covered(false);
            }
            for control in self.mounted.values() {
                #[cfg(feature = "webview")]
                if let Widget::Web(page) = &control.widget {
                    if !page.view().isDescendantOf(&self.content) {
                        self.content.addSubview(page.view());
                    }
                }
                control.view().setAccessibilityHidden(false);
                if let Widget::List(_, table) = &control.widget {
                    control.target.set_covered(table, false);
                }
            }
        }
    }

    fn sync_fills(&self) -> bool {
        let fills = self.ui.backgrounds();
        let mut changed = false;
        for (key, area) in &self.areas {
            changed |= area.set_fills(fills.iter().filter(|fill| fill.scroll == Some(*key)));
        }
        let page: Vec<_> = fills
            .iter()
            .filter(|fill| fill.scroll.is_none())
            .copied()
            .collect();
        if *self.content.ivars().fills.borrow() != page {
            self.content.ivars().fills.replace(page);
            self.content.setNeedsDisplay(true);
            changed = true;
        }
        changed
    }

    fn sync_areas(&mut self) -> Vec<area::Area> {
        let mut retired = Vec::new();
        let areas = self.ui.scroll_areas();
        let height = self.content.bounds().size.height;
        for area in areas {
            let create =
                || area::Area::new(self.window.mtm(), area, &self.content, self.scrollbars);
            let view = self.areas.entry(area.key).or_insert_with(create);
            if view.horizontal != area.horizontal() {
                retired.push(std::mem::replace(view, create()));
            }
            view.sync(area, height, self.ui.nodes());
        }
        let mut reading = Reading::default();
        if !areas.is_empty() {
            for node in self.ui.nodes() {
                if let Some(area) = node.scroll.filter(|area| !reading.areas.contains(area)) {
                    reading.areas.push(area);
                    reading.order.push(area);
                }
                if node.scroll.is_none() {
                    reading.order.push(node.key);
                }
            }
        }
        self.content.ivars().reading.replace(reading);
        retired
    }

    pub(super) fn sync(&mut self, initial: bool) {
        self.ui.poll_frame(|| {
            dispatch2::DispatchQueue::main().exec_async(|| {
                send(Event::Local);
            });
        });
        self.sync_window_size(false);
        self.sync_theme();
        self.compact
            .sync(&self.window, self.ui.model().compact_panel(), self.theme);
        self.sync_dialog();
        if self.presentation.toggle(
            self.covered.is_some() && self.ui.model().dialog_full_screen(),
            self.window
                .styleMask()
                .contains(NSWindowStyleMask::FullScreen),
        ) {
            self.window.toggleFullScreen(None);
        }
        self.row_opener = None;
        self.sync_preview();
        self.sync_controls();
        self.sync_requests(initial);
    }

    fn sync_controls(&mut self) {
        let mtm = self.window.mtm();
        let _retired = self.sync_areas();
        let fills_changed = self.sync_fills();
        self.ui.sync_suspended_editor(
            &mut self.suspended,
            &mut self.mounted,
            |m| match &m.widget {
                Widget::Editor(e) => e.id.get(),
                _ => None,
            },
            |m| m.view().removeFromSuperview(),
            |m| {
                if m.target.ivars().theme.get() != self.theme {
                    m.refresh_theme(self.theme, self.scrollbars);
                }
                self.content.addSubview(m.view());
            },
        );
        let mut carried = Vec::new();
        self.mounted.retain(|key, mounted| {
            let keep =
                self.ui
                    .node(key)
                    .is_some_and(|node| match (&mounted.widget, &node.control) {
                        (Widget::Button(_), Control::Button { binding, .. }) => {
                            mounted.binding == *binding
                                && mounted.hover_area.is_some() == node.control.is_scrollbar()
                        }
                        #[cfg(feature = "webview")]
                        (Widget::Web(current), Control::WebView { session, .. }) => {
                            current.same(session)
                        }
                        (widget, Control::Canvas { drawing, .. }) => {
                            mounted.role == Role::Canvas
                                && matches!(widget, Widget::Drawing(_)) == drawing.is_some()
                        }
                        (Widget::Field(field, wrapper, _), Control::Field { .. }) => {
                            wrapper.is_some() == framed_field(&node.control)
                                && mounted.target.ivars().secure.get().is_some()
                                    == node.control.is_secure()
                                && super::reveal_field::masked(field)
                                    == (node.control.is_secure() && !node.control.secure_shown())
                        }
                        (Widget::Editor(e), Control::Editor { document_id, .. }) => {
                            e.id.get() == Some(*document_id)
                        }
                        (Widget::Image(_) | Widget::Label(_), Control::Label { .. }) => {
                            matches!(mounted.widget, Widget::Image(_)) == is_image(&node.control)
                        }
                        _ => node.control.role() == mounted.role,
                    });
            if !keep {
                carried.extend(super::reveal_field::carry(
                    key,
                    mounted,
                    &self.window,
                    self.ui.node(key),
                ));
                mounted.unmount();
            }
            keep
        });
        if let Some((key, change)) = self.ui.pending_editor_edit() {
            if let (
                Some(Mounted {
                    widget: Widget::Editor(editor),
                    ..
                }),
                Some(Control::Editor { value, .. }),
            ) = (
                self.mounted.get(key),
                self.ui.node(key).map(|node| &node.control),
            ) {
                editor.replace(change, value);
            }
        }
        let nodes = self.ui.nodes();
        let (headers, rest): (Vec<_>, Vec<_>) = nodes.iter().partition(|n| n.header_of.is_some());
        for node in rest.into_iter().chain(headers) {
            let row =
                match &node.control {
                    Control::Field {
                        row_title: Some((key, id)),
                        ..
                    } => self.mounted.get(key).and_then(|m| m.title_frame(*id)).map(
                        |(table, frame)| (Retained::into_super(Retained::into_super(table)), frame),
                    ),
                    _ => node.header_of.and_then(|list| {
                        let band: Retained<NSView> = match &self.mounted.get(list)?.widget {
                            Widget::List(_, table) => {
                                Retained::into_super(Retained::into_super(table.clone()))
                            }
                            Widget::Document(document) => {
                                Retained::into_super(document.footer()?.clone())
                            }
                            _ => return None,
                        };
                        let origin = self.ui.node(list)?.bounds;
                        let b = node.bounds;
                        Some((
                            band,
                            NSRect::new(
                                NSPoint::new(b.x - origin.x, b.y - origin.y),
                                NSSize::new(b.width, b.height),
                            ),
                        ))
                    }),
                };
            let (parent, frame): (&NSView, NSRect) = if let Some((table, frame)) = &row {
                (table, *frame)
            } else if let Some(area) = node.scroll.and_then(|key| self.areas.get(key)) {
                let b = node.bounds;
                (
                    area.page(),
                    NSRect::new(NSPoint::new(b.x, b.y), NSSize::new(b.width, b.height)),
                )
            } else {
                let b = node.bounds;
                (
                    &self.content,
                    NSRect::new(
                        NSPoint::new(b.x, self.content.bounds().size.height - b.y - b.height),
                        NSSize::new(b.width, b.height),
                    ),
                )
            };
            let moved = |view: &NSView| {
                // SAFETY: Mounted views are read on the main thread and objc2 retains the superview.
                let current = unsafe { view.superview() };
                current.as_deref() != Some(parent)
            };
            #[cfg(feature = "reference-appkit")]
            let mut restore = false;
            #[cfg(feature = "reference-appkit")]
            if node.control.role() == Role::Button {
                if self.covered.is_none()
                    && self.drawn.as_mut().is_some_and(|drawn| {
                        self.theme.is_some_and(|theme| {
                            drawn.sync(node, theme, parent, frame, &mut self.mounted)
                        })
                    })
                {
                    continue;
                }
                if matches!(
                    self.mounted.get(node.key).map(|m| &m.widget),
                    Some(Widget::Drawn(_))
                ) {
                    restore = self
                        .mounted
                        .remove(node.key)
                        .is_some_and(|m| m.replace_button(&self.window));
                }
            }
            let control = self.mounted.entry(node.key).or_insert_with(|| {
                let mounted =
                    Mounted::make(mtm, node.key, &node.control, self.theme, self.scrollbars);
                parent.addSubview(mounted.view());
                #[cfg(feature = "webview")]
                if let (
                    Widget::Document(to),
                    Some(Widget::Document(from)),
                    Control::Document { text, .. },
                ) = (
                    &mounted.widget,
                    self.covered
                        .as_ref()
                        .and_then(|c| c.controls.get(node.key))
                        .map(|m| &m.widget),
                    &node.control,
                ) {
                    to.adopt_widgets(from, text);
                }
                mounted
            });
            let reparented = moved(control.view());
            let reveal = node
                .scroll
                .and_then(|key| self.areas.get(key))
                .is_some_and(|area| area.reveal_if_focused(control, reparented));
            if reparented {
                parent.addSubview(control.view());
            }
            control.sync(
                node,
                frame,
                self.theme,
                self.ui.backgrounds(),
                fills_changed,
            );
            if let Widget::Editor(editor) = &control.widget {
                editor.pass_file_drops(self.ui.in_drop_zone(node.key));
            }
            if reveal && control.focused(self.window.firstResponder().as_deref()) {
                area::reveal(control.responder());
            }
            #[cfg(feature = "reference-appkit")]
            if restore {
                self.window.makeFirstResponder(Some(control.responder()));
            }
        }
        let areas = self.ui.scroll_areas();
        self.areas
            .retain(|key, _| areas.iter().any(|area| area.key == *key));
        self.sync_groups();
        super::reveal_field::restore(carried, &self.mounted, &self.window);
        let keys = self.key_views();
        for (i, v) in keys.iter().enumerate() {
            // SAFETY: Each responder is retained by its mounted control, which outlives this sync.
            unsafe {
                v.setNextKeyView(Some(keys[(i + 1) % keys.len()]));
            }
        }
        for mounted in self.mounted.values() {
            if let Widget::Editor(editor) = &mounted.widget {
                editor.link_header_keys();
            }
        }
    }

    fn sync_requests(&mut self, initial: bool) {
        let request = self.ui.take_editor_selection();
        let focus = request.as_ref().map(|(key, _)| *key).or_else(|| {
            if !initial {
                return None;
            }
            self.ui
                .nodes()
                .iter()
                .find(|n| matches!(n.control.role(), Role::Field | Role::Editor))
                .map(|n| n.key)
        });
        if let Some(control) = focus.and_then(|k| self.mounted.get(k)) {
            self.window.makeFirstResponder(Some(control.responder()));
            if let (Some((key, Some(range))), Widget::Editor(editor)) = (request, &control.widget) {
                if let Some(Control::Editor { value, .. }) =
                    self.ui.node(key).map(|node| &node.control)
                {
                    let text: &NSText = &editor.view;
                    if !NSTextInputClient::hasMarkedText(&*editor.view)
                        && text.string().to_string() == *value
                    {
                        let start = crate::edit::to_utf16(value, range.start);
                        text.setSelectedRange(objc2_foundation::NSRange::new(
                            start,
                            crate::edit::to_utf16(value, range.end) - start,
                        ));
                        text.scrollRangeToVisible(text.selectedRange());
                    }
                }
            }
            if let Widget::Field(field, _, _) = &control.widget {
                control.target.sync_caret(field);
                if matches!(
                    focus
                        .and_then(|k| self.ui.node(k))
                        .map(|node| &node.control),
                    Some(Control::Field {
                        select_on_focus: true,
                        ..
                    })
                ) {
                    // SAFETY: A focused native field accepts a nil sender.
                    unsafe { field.selectText(None) };
                }
            }
        }
        self.check_row_tooltip();
        if let Some((key, id)) = self.ui.take_row_menu() {
            self.open_row_menu(key, id);
        }
        if let Some(prompt) = self.ui.take_file_prompt() {
            let (panel, open) = if let Some(name) = prompt.suggested_name.as_deref() {
                let panel = NSSavePanel::savePanel(self.window.mtm());
                panel.setNameFieldStringValue(&NSString::from_str(name));
                (panel, None)
            } else {
                let panel = NSOpenPanel::openPanel(self.window.mtm());
                panel.setCanChooseDirectories(prompt.folder);
                panel.setCanChooseFiles(!prompt.folder);
                panel.setCanCreateDirectories(prompt.folder);
                panel.setAllowsMultipleSelection(!prompt.folder);
                (Retained::into_super(panel.clone()), Some(panel))
            };
            panel.setPrompt(Some(&NSString::from_str(prompt.title)));
            let save = panel.clone();
            let pending = RefCell::new(Some(prompt));
            let done = block2::RcBlock::new(move |response: NSModalResponse| {
                let Some(prompt) = pending.take() else { return };
                let paths = if response == NSModalResponseOK {
                    open.as_ref()
                        .map_or_else(
                            || save.URL().into_iter().collect::<Vec<_>>(),
                            |open| open.URLs().to_vec(),
                        )
                        .iter()
                        .map(|url| {
                            url.to_file_path()
                                .ok_or_else(|| io::Error::other("Expected a local file"))
                        })
                        .collect()
                } else if response == NSModalResponseCancel {
                    Ok(Vec::new())
                } else {
                    Err(io::Error::other("File chooser unavailable"))
                };
                dispatch2::DispatchQueue::main().exec_async(move || {
                    if let Some(result) = prompt.finish(paths) {
                        send(Event::Ready(Box::new(result)));
                    }
                });
            });
            panel.beginSheetModalForWindow_completionHandler(&self.window, &done);
        }
        self.sync_reveals();
        for req in self.ui.take_requests() {
            req.dispatch_on_apple(|result| {
                send(Event::Ready(Box::new(result)));
            });
        }
    }
}
