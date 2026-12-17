use super::*;

define_class!(
    // SAFETY: NSTableView creates and reuses cells on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelTemplateCell"]
    #[ivars=RefCell<Vec<crate::Background>>]
    struct Cell;
    impl Cell {
        #[unsafe(method(drawRect:))]
        fn paint(&self,_dirty:NSRect){
            paint_fills(&self.ivars().borrow(),self.bounds().size.height);
        }
    }
);

pub(super) fn render(
    table: &NSTableView,
    layout: crate::View<()>,
    item: &crate::Item,
    theme: Theme,
    height: u16,
) -> Option<Retained<NSView>> {
    let key = objc2_foundation::ns_string!("PeelTemplateCell");
    let mtm = table.mtm();
    let width = table.tableColumns().objectAtIndex(0).width();
    let height = f64::from(height);
    let frame = NSRect::new(NSPoint::default(), NSSize::new(width, height));
    // SAFETY: Only instances of this NSView subclass use this identifier.
    let cell: Retained<Cell> = unsafe {
        if let Some(view) = table.makeViewWithIdentifier_owner(key, None) {
            view.downcast().expect("template cell")
        } else {
            let view: Retained<Cell> = msg_send![super(Cell::alloc(mtm).set_ivars(RefCell::default())),initWithFrame:frame];
            view.setIdentifier(Some(key));
            view.setAccessibilityElement(true);
            view.setAccessibilityRole(Some(NSAccessibilityStaticTextRole));
            view
        }
    };
    cell.setFrameSize(frame.size);
    cell.setAccessibilityLabel(Some(&NSString::from_str(&item.display_text(", "))));
    let mut old = cell.subviews().to_vec().into_iter();
    let mut fills = cell.ivars().borrow_mut();
    fills.clear();
    let mut supported = true;
    layout.place(
        crate::Rect {
            width: (width - super::rows::SCROLLER_INSET).max(0.),
            height,
            ..Default::default()
        },
        &mut fills,
        None,
        None,
        &mut Vec::new(),
        &mut |_, control, b, _| {
            let Control::Label {
                text,
                style: hints,
                heading,
                rich: None,
            } = control
            else {
                supported = false;
                return;
            };
            if hints
                .as_ref()
                .is_some_and(|s| s.image.is_some() || s.svg.is_some())
            {
                supported = false;
                return;
            }
            let label = old.next().map_or_else(
                || {
                    let label = NSTextField::labelWithString(&NSString::new(), mtm);
                    label.setAccessibilityElement(false);
                    cell.addSubview(&label);
                    label
                },
                |v| v.downcast().expect("template label"),
            );
            let font = hints
                .as_ref()
                .map_or(if heading { theme.heading } else { theme.body }, |s| s.text);
            let lines = hints
                .as_ref()
                .and_then(|s| s.cell_lines)
                .unwrap_or(1)
                .max(1);
            label.setUsesSingleLineMode(lines == 1);
            label.setMaximumNumberOfLines(isize::from(lines));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label.setAlignment(if hints.as_ref().is_some_and(|s| s.centered) {
                NSTextAlignment::Center
            } else {
                NSTextAlignment::Natural
            });
            label.setFont(Some(&style::font(font)));
            label.setTextColor(
                font.foreground
                    .or(theme.body.foreground)
                    .map(style::color)
                    .as_deref(),
            );
            label.setStringValue(&NSString::from_str(&text));
            label.setFrame(NSRect::new(
                NSPoint::new(b.x, height - b.y - b.height),
                NSSize::new(b.width, b.height),
            ));
        },
    );
    drop(fills);
    for view in old {
        view.removeFromSuperview();
    }
    cell.setNeedsDisplay(true);
    supported.then(|| cell.into_super())
}
