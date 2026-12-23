use super::{Document, NSPoint, NSRange, NSRect, TextSnapshot};

impl Document {
    pub(in crate::macos) fn remember_position(&self) {
        if let Some(text) = self.shown.borrow().as_ref() {
            self.remember_text(text);
        }
    }

    fn first_visible(&self, top: f64) -> usize {
        let x = self.view.textContainerOrigin().x + 1.;
        self.view
            .characterIndexForInsertionAtPoint(NSPoint::new(x, top + 8.))
    }

    pub(super) fn remember_text(&self, text: &TextSnapshot) {
        let Some(position) = text.reading_position() else {
            return;
        };
        let origin = self.view.visibleRect().origin;
        let at = self.first_visible(origin.y);
        if let Some(line) = self.line_y(at) {
            position.record(text, at, origin.x, line - origin.y);
        }
    }

    pub(super) fn restore_position(&self, text: &TextSnapshot, horizontal: bool) {
        let Some((at, x, offset)) = text.reading_position().and_then(|p| p.resolve(text)) else {
            return;
        };
        self.view.scrollRangeToVisible(NSRange::new(at, 0));
        self.place_line(at, if horizontal { x } else { 0. }, offset);
    }

    pub(super) fn finish_layout_through(&self, end: usize) {
        // SAFETY: The attached view owns this manager and no storage edit is active.
        if let Some(layout) = unsafe { self.view.layoutManager() } {
            let end = end.min(self.view.string().length());
            layout.ensureLayoutForCharacterRange(NSRange::new(0, end));
        }
    }

    pub(super) fn place_line(&self, at: usize, x: f64, offset: f64) {
        let Some(y) = self.line_y(at) else { return };
        let mut origin = NSPoint::new(x, (y - offset).max(0.));
        let viewport = self.scroll.contentSize();
        if origin.y + viewport.height > self.view.bounds().size.height {
            // SAFETY: The attached view owns its layout manager and container.
            // No text storage edit is active during viewport placement.
            let (Some(layout), Some(container)) =
                (unsafe { (self.view.layoutManager(), self.view.textContainer()) })
            else {
                return;
            };
            layout.ensureLayoutForBoundingRect_inTextContainer(
                NSRect::new(origin, viewport),
                &container,
            );
            origin.y = (self.line_y(at).unwrap_or(y) - offset).max(0.);
        }
        self.view.scrollPoint(origin);
    }
}
