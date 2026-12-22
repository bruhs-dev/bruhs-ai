use super::*;

define_class!(
    // SAFETY: The key is immutable and AppKit delivers keyDown: on the main thread.
    #[unsafe(super=NSTableView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelListView"]
    #[ivars=Retained<Target>]
    pub(super) struct ListView;

    impl ListView {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: AppKit calls this on the main thread and objc2 retains the superview.
            let parent = unsafe { self.superview() };
            let local = self.convertPoint_fromView(point, parent.as_deref());
            let header = self.subviews().to_vec().into_iter().rev().find_map(|view| {
                (view.downcast_ref::<NSTableRowView>().is_none() && !view.isHidden())
                    .then(|| view.hitTest(local))
                    .flatten()
            });
            // SAFETY: Other points keep NSTableView's own hit testing.
            header.or_else(|| unsafe { msg_send![super(self), hitTest: point] })
        }

        #[unsafe(method(drawBackgroundInClipRect:))]
        fn draw_background(&self, clip: NSRect) {
            // SAFETY: Forwards the same clip rect to NSTableView's own drawBackgroundInClipRect: on the main thread.
            unsafe { let _: () = msg_send![super(self), drawBackgroundInClipRect: clip]; }
            paint_fills(&self.ivars().ivars().header_fills.borrow(), None);
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSTableView supplies its rows, columns and header view.
            let rows: Option<Retained<NSArray>> = unsafe { msg_send![super(self), accessibilityChildren] };
            self.header_controls_then(rows)
        }

        #[unsafe(method_id(accessibilityChildrenInNavigationOrder))]
        fn accessibility_navigation(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSTableView supplies its rows in navigation order.
            let rows: Option<Retained<NSArray>> =
                unsafe { msg_send![super(self), accessibilityChildrenInNavigationOrder] };
            self.header_controls_then(rows)
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            super::rows::tooltip::dismiss();
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control | NSEventModifierFlags::Shift;
            let press = &self.ivars().ivars().press;
            press.take();
            if let Some((index, at)) = self.menu_mark_hit(event) {
                if let Some(menu) = self.ivars().menu_at(index) {
                    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(self));
                    return;
                }
            }
            if !event.modifierFlags().intersects(modifiers) {
                let hit = self.row_hit(event);
                if event.clickCount() == 2 {
                    let id = match &hit {
                        Some(input) => self.draggable(input),
                        None => {
                            let point = self.convertPoint_fromView(event.locationInWindow(), None);
                            self.ivars().id_at(self.rowAtPoint(point))
                        }
                    };
                    if let Some(id) = id {
                        if send(Event::Input(self.ivars().ivars().key, Input::DoubleClick(id))) {
                            return;
                        }
                    }
                }
                if let Some(input) = hit {
                    if let Some(window) = self.window() {
                        window.makeFirstResponder(Some(self));
                    }
                    if let Some(id) = self.draggable(&input) {
                        if let Some((x,y)) = self.pointer(event) {
                            send(Event::Row(crate::RowPointer::Press(self.ivars().ivars().key,id,x,y)));
                        }
                    }
                    press.replace(Some(input));
                    return;
                }
            }
            // SAFETY: Pass unhandled native clicks to the NSTableView implementation.
            unsafe { let _: () = msg_send![super(self), mouseDown: event]; }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let press = &self.ivars().ivars().press;
            if let Some(input) = press.take() {
                let title = self.draggable(&input).is_some();
                press.set(Some(input));
                if title {
                    if self.ivars().ivars().within.get() {
                        self.autoscroll(event);
                    } else if let Some(page)=area::columns(self) { page.drag_to_edge(event); }
                    if let Some((x,y)) = self.pointer(event) {
                        send(Event::Row(crate::RowPointer::MoveOver(x,y,self.spot(event))));
                    }
                }
                return;
            }
            // SAFETY: Standard native rows keep NSTableView tracking.
            unsafe { let _: () = msg_send![super(self), mouseDragged: event]; }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let target = self.ivars().ivars();
            if let Some(input) = target.press.take() {
                if self.draggable(&input).is_some() && self.pointer(event).is_some_and(|(x,y)|
                    send(Event::Row(crate::RowPointer::ReleaseOver(x,y,self.spot(event))))) {return;}
                if self.row_hit(event).as_ref() == Some(&input) {
                    send(Event::Input(target.key, input));
                }
                return;
            }
            // SAFETY: Forward native tracking for standard rows.
            unsafe { let _: () = msg_send![super(self), mouseUp: event]; }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().track_hover(self, Some(event.locationInWindow()));
            // SAFETY: Forward the same event to NSTableView's own handling.
            unsafe { let _: () = msg_send![super(self), mouseMoved: event]; }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, event: &NSEvent) {
            self.ivars().track_hover(self, None);
            // SAFETY: Forward the same event to NSTableView's own handling.
            unsafe { let _: () = msg_send![super(self), mouseExited: event]; }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            super::rows::tooltip::dismiss();
            if event.scrollingDeltaX().abs() > event.scrollingDeltaY().abs() {
                if let Some(scroll)=area::columns(self).and_then(|page|page.enclosingScrollView()) {
                    scroll.scrollWheel(event);
                    return;
                }
            }
            // SAFETY: Forward the same event so the enclosing scroll view scrolls.
            unsafe { let _: () = msg_send![super(self), scrollWheel: event]; }
            if self.ivars().ivars().hover.get().is_some() {
                self.ivars().track_hover(self, Some(event.locationInWindow()));
            }
        }

        #[unsafe(method(willOpenMenu:withEvent:))]
        fn will_open_menu(&self, menu: &NSMenu, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(id) = self.ivars().id_at(self.rowAtPoint(point)) {
                self.ivars().set_menu_open(self, Some(id));
            }
            // SAFETY: Forward to NSTableView, which outlines the clicked row.
            unsafe { let _: () = msg_send![super(self), willOpenMenu: menu, withEvent: event]; }
        }

        #[unsafe(method(didCloseMenu:withEvent:))]
        fn did_close_menu(&self, menu: &NSMenu, event: Option<&NSEvent>) {
            self.ivars().set_menu_open(self, None);
            // SAFETY: Forward to NSTableView, which clears its clicked-row outline.
            unsafe { let _: () = msg_send![super(self), didCloseMenu: menu, withEvent: event]; }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn row_menu(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            self.ivars().menu_at(self.rowAtPoint(point))
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.keyCode() == 53 && send(Event::Row(crate::RowPointer::Cancel)) { return; }
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control;
            if matches!(event.keyCode(),123|124) && !event.modifierFlags().intersects(modifiers|NSEventModifierFlags::Shift)
              && area::columns(self).is_some_and(|page|page.step(self,event.keyCode()==124)){return;}
            if event.keyCode() == 48 && !event.modifierFlags().intersects(modifiers) {
                let back = event.modifierFlags().contains(NSEventModifierFlags::Shift);
                if let Some(id) = self.tab_after_selection(back) {
                    if send(Event::Input(self.ivars().ivars().key, Input::Select(id))) { return; }
                }
            }
            let headers = self.ivars().ivars().rows.borrow().has_disclosures();
            if (self.ivars().ivars().wrap.get() || headers)
                && matches!(event.keyCode(), 125 | 126)
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, if event.keyCode()==125 {Input::Down} else {Input::Up})) {
                return;
            }
            if headers
                && matches!(event.keyCode(), 115 | 119)
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, if event.keyCode()==119 {Input::End} else {Input::Home})) {
                return;
            }
            if event.keyCode() == 49
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, Input::ToggleCheck)) {
                return;
            }
            if event.keyCode() == 120
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, Input::EditRow)) {
                return;
            }
            if event.keyCode() == 109 && event.modifierFlags().contains(NSEventModifierFlags::Shift)
                && !event.modifierFlags().intersects(modifiers) {
                let row = self.selectedRow();
                if let Some(menu) = self.ivars().menu_at(row) {
                    let rect = self.rectOfRow(row);
                    let id = self.ivars().id_at(row);
                    self.ivars().set_menu_open(self, id);
                    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(12., rect.origin.y + rect.size.height), Some(self));
                    self.ivars().set_menu_open(self, None);
                    return;
                }
            }
            if event.keyCode()==53 && send(Event::Input(self.ivars().ivars().key,Input::Cancel)) {return;}
            let enter=if event.modifierFlags().contains(NSEventModifierFlags::Shift) {Input::Extend} else {Input::Activate};
            if matches!(event.keyCode(), 36 | 76)
                && !event.modifierFlags().intersects(modifiers)
                && send(Event::Input(self.ivars().ivars().key, enter)) {
                return;
            }
            // SAFETY: Unhandled events retain NSTableView keyboard behavior.
            unsafe { let _: () = msg_send![super(self), keyDown: event]; }
        }
    }
);

impl ListView {
    fn pointer(&self, event: &NSEvent) -> Option<(f64, f64)> {
        let root = self.window()?.contentView()?;
        let p = root.convertPoint_fromView(event.locationInWindow(), None);
        Some((p.x, root.bounds().size.height - p.y))
    }

    fn header_controls_then(&self, rows: Option<Retained<NSArray>>) -> Option<Retained<NSArray>> {
        let mut header = self
            .subviews()
            .to_vec()
            .into_iter()
            .filter(|view| view.downcast_ref::<NSTableRowView>().is_none() && !view.isHidden())
            .collect::<Vec<_>>();
        if header.is_empty() {
            return rows;
        }
        header.sort_by(|a, b| {
            let (a, b) = (a.frame().origin, b.frame().origin);
            a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
        });
        let mut children = Vec::new();
        for view in header {
            if view.isAccessibilityElement() {
                let object: Retained<objc2::runtime::AnyObject> =
                    Retained::into_super(Retained::into_super(Retained::into_super(view)));
                children.push(object);
            } else if let Some(inner) = view.accessibilityChildren() {
                children.extend(inner.to_vec());
            }
        }
        children.extend(rows.iter().flat_map(|rows| rows.to_vec()));
        Some(NSArray::from_retained_slice(&children))
    }

    fn tab_after_selection(&self, back: bool) -> Option<u64> {
        let rows = self.ivars().ivars().rows.borrow();
        rows.next_tab_stop(usize::try_from(self.selectedRow()).ok(), back)
    }

    fn menu_mark_hit(&self, event: &NSEvent) -> Option<(isize, NSPoint)> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let index = self.rowAtPoint(point);
        let rows = self.ivars().ivars().rows.borrow();
        let (trailing, width) = rows.menu_mark()?;
        let position = usize::try_from(index).ok()?;
        rows.items().get(position)?.commands.as_ref()?;
        let rect = self.rectOfRow(index);
        let column = self.tableColumns().objectAtIndex(0).width();
        let (left, span) = rows
            .card_style()
            .map_or((0., column - rows::SCROLLER_INSET), |card| {
                card.span(column)
            });
        let end = left + span - f64::from(trailing);
        let start = end - f64::from(width);
        let top = rect.origin.y + f64::from(rows.header_height_at(position));
        let bottom = rect.origin.y + rect.size.height;
        (point.x >= start && point.x < end && point.y >= top && point.y < bottom)
            .then_some((index, NSPoint::new(start, bottom)))
    }

    fn spot(&self, event: &NSEvent) -> Option<crate::RowSpot> {
        if !self.ivars().ivars().within.get() {
            return None;
        }
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let visible = self.visibleRect();
        if point.x < visible.origin.x || point.x >= visible.origin.x + visible.size.width {
            return None;
        }
        let rows = self.ivars().ivars().rows.borrow();
        let count = isize::try_from(rows.items().len()).ok()?;
        let mut index = self.rowAtPoint(point);
        if index < 0 && count > 0 {
            let last = self.rectOfRow(count - 1);
            let below = point.y >= last.origin.y + last.size.height
                && point.y < visible.origin.y + visible.size.height;
            index = if below { count - 1 } else { return None };
        }
        let rect = self.rectOfRow(index);
        let item = rows.items().get(usize::try_from(index).ok()?)?;
        Some(crate::RowSpot {
            id: item.id,
            after: point.y >= rect.origin.y + rect.size.height / 2.,
        })
    }

    fn draggable(&self, input: &Input) -> Option<u64> {
        let Input::Open(id) = *input else {
            return None;
        };
        let rows = self.ivars().ivars().rows.borrow();
        let header = rows.position(id).and_then(|i| rows.disclosure_at(i));
        header.is_none().then_some(id)
    }

    fn row_hit(&self, event: &NSEvent) -> Option<Input> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let index = self.rowAtPoint(point);
        let rows = self.ivars().ivars().rows.borrow();
        let item = rows.items().get(usize::try_from(index).ok()?)?;

        let rect = self.rectOfRow(index);
        if !self.mouse_inRect(point, rect) {
            return None;
        }
        if item.is_disclosure() {
            return Some(Input::Open(item.id));
        }
        match item.checked {
            Some(checked)
                if self.mouse_inRect(
                    point,
                    rows::check_rect(rect, item, rows.check_style.is_some()),
                ) =>
            {
                Some(Input::Check(item.id, !checked))
            }
            Some(_) => Some(Input::Open(item.id)),
            None => self
                .ivars()
                .ivars()
                .transfer
                .get()
                .then_some(Input::Open(item.id)),
        }
    }
}
