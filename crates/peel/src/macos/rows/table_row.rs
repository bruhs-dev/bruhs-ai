use super::*;

const OUTLINE_BOTTOM: f64 = 1.;

objc2::define_class!(
    // SAFETY: AppKit maintains the row's interaction and accessibility state.
    // The overrides only draw the card and selected background inside the row bounds.
    #[unsafe(super=NSTableRowView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelTableRow"]
    #[ivars=(
        crate::Rgb,
        bool,
        std::cell::Cell<f64>,
        std::cell::Cell<Option<crate::CardSegment>>,
        std::cell::Cell<Option<crate::SelectionStyle>>,
        std::cell::Cell<Option<crate::Rgb>>,
        std::cell::Cell<Option<crate::DisclosureStyle>>,
    )]
    struct TableRow;
    impl TableRow {
        #[unsafe(method(drawBackgroundInRect:))]
        fn background(&self, dirty:NSRect) {
            let Some(card) = self.ivars().3.get() else {
                // SAFETY: Forwards the same rectangle to NSTableRowView's own drawing.
                unsafe { objc2::msg_send![super(self), drawBackgroundInRect: dirty] }
                if let Some(fill) = self.ivars().5.get().filter(|_| !self.isSelected()) {
                    self.fill_row(fill);
                }
                return;
            };
            let outer = self.card_bounds();
            let style = card.style;
            let square = crate::SquareEdges { top: !card.first, bottom: !card.last, ..Default::default() };
            fill_flipped(outer, style.radius, square, style.ring);
            let inner = card_inner(outer, card);
            fill_flipped(inner, style.radius.saturating_sub(1), square, style.fill);
            if !card.last {
                fill_flipped(
                    crate::Rect { y: inner.y + inner.height, height: 1., ..inner },
                    0,
                    crate::SquareEdges::default(),
                    style.divider,
                );
            }
        }

        #[unsafe(method(drawSelectionInRect:))]
        fn selection(&self, _dirty:NSRect) {
            if let Some(header) = self.ivars().6.get() {
                if self.isEmphasized() || self.table_focused() {
                    super::super::disclosure::stroke_ring(header, self.bounds());
                }
                return;
            }
            if let Some(card) = self.ivars().3.get() {
                let square = crate::SquareEdges { top: !card.first, bottom: !card.last, ..Default::default() };
                let inner = card_inner(self.card_bounds(), card);
                fill_flipped(inner, card.style.radius.saturating_sub(1), square, self.ivars().0);
                return;
            }
            if let Some(flat) = self.ivars().4.get() {
                fill_flipped(self.card_bounds(), flat.radius, crate::SquareEdges::default(), flat.fill);
                return;
            }
            if !self.ivars().1 {
                self.fill_row(self.ivars().0);
                let (rect, radius) = self.inset_selection();
                let ring = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius - 0.5, radius - 0.5);
                NSColor::whiteColor().colorWithAlphaComponent(0.1).setStroke();
                ring.setLineWidth(1.);
                ring.stroke();
                return;
            }
            let size = self.bounds().size;
            let flipped_section_band = self.ivars().2.get();
            let rect = NSRect::new(NSPoint::new(0.5, 0.5 + flipped_section_band), NSSize::new(
                (size.width - SCROLLER_INSET - 1.).max(0.), (size.height - OUTLINE_BOTTOM - flipped_section_band).max(0.)
            ));
            style::color(self.ivars().0).setStroke();
            NSBezierPath::bezierPathWithRect(rect).stroke();
        }
    }
);

impl TableRow {
    fn table_focused(&self) -> bool {
        // SAFETY: AppKit calls the drawing override on the main thread and objc2 retains the superview.
        let Some(table) = (unsafe { self.superview() }) else {
            return false;
        };
        let responder = table.window().and_then(|window| window.firstResponder());
        responder.is_some_and(|responder| {
            std::ptr::eq(
                Retained::as_ptr(&responder).cast::<u8>(),
                Retained::as_ptr(&table).cast::<u8>(),
            )
        })
    }

    fn inset_selection(&self) -> (NSRect, f64) {
        let size = self.bounds().size;
        let band = self.ivars().2.get();
        let rect = NSRect::new(
            NSPoint::new(0.5, 0.5 + band),
            NSSize::new(
                (size.width - SCROLLER_INSET - 1.).max(0.),
                (size.height - 5. - band).max(0.),
            ),
        );
        (rect, 14_f64.min((rect.size.height + 1.) / 2.))
    }

    fn fill_row(&self, fill: crate::Rgb) {
        if let Some(flat) = self.ivars().4.get() {
            fill_flipped(
                self.card_bounds(),
                flat.radius,
                crate::SquareEdges::default(),
                fill,
            );
            return;
        }
        let (rect, radius) = self.inset_selection();
        let outer = NSRect::new(
            NSPoint::new(0., rect.origin.y - 0.5),
            NSSize::new(rect.size.width + 1., rect.size.height + 1.),
        );
        style::color(fill).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(outer, radius, radius).fill();
    }

    fn card_bounds(&self) -> crate::Rect {
        let size = self.bounds().size;
        let band = self.ivars().2.get();
        let (x, width) = self
            .ivars()
            .3
            .get()
            .map_or((0., size.width), |card| card.style.span(size.width));
        crate::Rect {
            x,
            y: band,
            width,
            height: (size.height - band).max(0.),
        }
    }
}

fn card_inner(outer: crate::Rect, card: crate::CardSegment) -> crate::Rect {
    let top = if card.first { 1. } else { 0. };
    crate::Rect {
        x: outer.x + 1.,
        y: outer.y + top,
        width: (outer.width - 2.).max(0.),
        height: (outer.height - top - 1.).max(0.),
    }
}

fn fill_flipped(bounds: crate::Rect, radius: u16, square: crate::SquareEdges, color: crate::Rgb) {
    let fill = crate::Background {
        scroll: None,
        bounds,
        color,
        radius,
        drop_list: None,
        ring: None,
        square,
        header_of: None,
        focus: None,
    };
    for layer in fill.layers() {
        let b = layer.bounds;
        style::color(layer.color).setFill();
        let rect = NSRect::new(NSPoint::new(b.x, b.y), NSSize::new(b.width, b.height));
        if layer.radius == 0 {
            NSRectFill(rect);
        } else {
            let radius = f64::from(layer.radius).min(b.width / 2.).min(b.height / 2.);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        }
    }
}

pub(in crate::macos) fn row(
    table: &NSTableView,
    selection: crate::Rgb,
    outlined: bool,
    header: u16,
    card: Option<crate::CardSegment>,
    flat: Option<crate::SelectionStyle>,
    disclosure: Option<crate::DisclosureStyle>,
) -> Retained<NSTableRowView> {
    let id = if outlined {
        ns_string!("PeelOutlinedRow")
    } else {
        ns_string!("PeelTableRow")
    };
    // SAFETY: The identifier is used exclusively by these programmatic rows.
    if let Some(reused) = unsafe { table.makeViewWithIdentifier_owner(id, None) } {
        let row: Retained<TableRow> = reused.downcast().expect("Peel table row");
        row.ivars().2.set(f64::from(header));
        row.ivars().3.set(card);
        row.ivars().4.set(flat);
        row.ivars().6.set(disclosure);
        row.setNeedsDisplay(true);
        return row.into_super();
    }
    let view = TableRow::alloc(table.mtm()).set_ivars((
        selection,
        outlined,
        std::cell::Cell::new(f64::from(header)),
        std::cell::Cell::new(card),
        std::cell::Cell::new(flat),
        std::cell::Cell::new(None),
        std::cell::Cell::new(disclosure),
    ));
    // SAFETY: TableRow inherits NSTableRowView's designated initializer.
    let view: Retained<TableRow> =
        unsafe { objc2::msg_send![super(view), initWithFrame: NSRect::default()] };
    view.setIdentifier(Some(id));
    view.into_super()
}

pub(in crate::macos) fn set_hover_fill(row: &NSTableRowView, fill: Option<crate::Rgb>) {
    if let Some(row) = row.downcast_ref::<TableRow>() {
        if row.ivars().5.replace(fill) != fill {
            row.setNeedsDisplay(true);
        }
    }
}

pub(in crate::macos) fn table_of(view: &NSView) -> Option<Retained<NSTableView>> {
    // SAFETY: AppKit keeps each superview alive while its subview is in the
    // window, and a row button only acts while its cell is in the table.
    let mut next = unsafe { view.superview() };
    while let Some(view) = next {
        match view.downcast::<NSTableView>() {
            Ok(table) => return Some(table),
            // SAFETY: As above, for each ancestor up to the table.
            Err(view) => next = unsafe { view.superview() },
        }
    }
    None
}

pub(in crate::macos) fn track_rows(table: &NSTableView) {
    use objc2::AllocAnyThread;
    use NSTrackingAreaOptions as Options;
    // SAFETY: The table owns the area and implements mouseMoved: and
    // mouseExited:, so the owner outlives every event the area sends.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::default(),
            Options::ActiveAlways
                | Options::MouseMoved
                | Options::MouseEnteredAndExited
                | Options::InVisibleRect,
            Some(table),
            None,
        )
    };
    table.addTrackingArea(&area);
}

pub(super) fn action_at(table: &NSTableView, row: isize, location: NSPoint) -> Option<usize> {
    let cell = table.viewAtColumn_row_makeIfNecessary(0, row, false)?;
    let subviews = cell.subviews();
    let container = (0..subviews.count())
        .map(|i| subviews.objectAtIndex(i))
        .find(|view| {
            view.identifier()
                .is_some_and(|id| &*id == ns_string!("PeelRowActions"))
        })
        .filter(|view| !view.isHidden())?;
    let point = container.convertPoint_fromView(location, None);
    let buttons = container.subviews();
    (0..buttons.count()).find(|&i| {
        let button = buttons.objectAtIndex(i);
        !button.isHidden() && container.mouse_inRect(point, button.frame())
    })
}
