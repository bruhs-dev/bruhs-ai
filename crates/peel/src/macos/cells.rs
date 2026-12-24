use super::*;
mod commands;

define_class!(
    // SAFETY: NSTableView creates and reuses cells on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelTemplateCell"]
    #[ivars=RefCell<Vec<crate::Background>>]
    struct Cell;
    impl Cell {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if self.identifier().as_deref() == Some(objc2_foundation::ns_string!("PeelTooltip")) {
                None
            } else {
                // SAFETY: Standard cells keep NSView hit testing in the original coordinate space.
                unsafe { msg_send![super(self), hitTest: point] }
            }
        }
        #[unsafe(method(drawRect:))]
        fn paint(&self,_dirty:NSRect){
            paint_fills(&self.ivars().borrow(),Some(self.bounds().size.height));
        }
    }
);

pub(super) fn render(
    table: &NSTableView,
    layout: crate::View<()>,
    item: &crate::Item,
    theme: Theme,
    height: u16,
    target: &Target,
    palette: Option<crate::CheckStyle>,
) -> Option<Retained<NSView>> {
    let key = match (item.checked, palette) {
        (Some(_), Some(_)) if item.switch => {
            objc2_foundation::ns_string!("PeelStyledSwitchTemplate")
        }
        (Some(_), Some(_)) => objc2_foundation::ns_string!("PeelStyledCheckTemplate"),
        (Some(_), None) => objc2_foundation::ns_string!("PeelCheckTemplate"),
        _ if item.cell_commands.is_some() => objc2_foundation::ns_string!("PeelTemplateButtons"),
        _ => objc2_foundation::ns_string!("PeelTemplateCell"),
    };
    let mtm = table.mtm();
    let width = table.tableColumns().objectAtIndex(0).width();
    let height = f64::from(height);
    let rows = target.ivars().rows.borrow();
    let (prefix, suffix) = rows::button_widths(&rows, item);
    let (left, span) = match rows.card_style() {
        Some(card) => card.span(width),
        None if rows.full_width_cells() => (0., width),
        None => (0., width - rows::SCROLLER_INSET),
    };
    let padding = rows::LEADING - rows::LABEL_INSET;
    let end = left + span - padding - suffix;
    let start = left + padding + prefix;
    let shell = (prefix + suffix > 0. && end > start).then(|| {
        let id = objc2_foundation::ns_string!("PeelInlineTemplate");
        // SAFETY: This identifier belongs only to containers with a template followed by native buttons.
        let shell = unsafe { table.makeViewWithIdentifier_owner(id, None) }.unwrap_or_else(|| {
            let view = NSView::new(mtm);
            view.setIdentifier(Some(id));
            view
        });
        shell.setFrameSize(NSSize::new(width, height));
        shell
    });
    let frame = if shell.is_some() {
        NSRect::new(NSPoint::new(start, 0.), NSSize::new(end - start, height))
    } else {
        NSRect::new(NSPoint::default(), NSSize::new(width, height))
    };
    // SAFETY: Only instances of this NSView subclass use this identifier.
    let cell: Retained<Cell> = unsafe {
        let reusable = match &shell {
            Some(shell) => shell.subviews().firstObject(),
            None => table.makeViewWithIdentifier_owner(key, None),
        };
        if let Some(view) = reusable {
            view.downcast().expect("template cell")
        } else {
            let view: Retained<Cell> = msg_send![super(Cell::alloc(mtm).set_ivars(RefCell::default())),initWithFrame:frame];
            view.setIdentifier(Some(key));
            if item.checked.is_some() {
                view.addSubview(&target.make_check(palette, item.switch));
            } else {
                view.setAccessibilityElement(true);
                view.setAccessibilityRole(Some(NSAccessibilityStaticTextRole));
            }
            view
        }
    };
    cell.setFrame(frame);
    if !item.switch {
        cell.setAccessibilityLabel(Some(&NSString::from_str(&item.display_text(", "))));
    }
    let mut content_end = left + span;
    let mut old = cell.subviews().to_vec().into_iter();
    let inset = if let Some(value) = item.checked {
        let check = old
            .next()
            .expect("checked cell")
            .downcast::<NSButton>()
            .expect("checkbox");
        Target::sync_check(&check, cell.bounds(), item, value, palette);
        if item.switch {
            Target::switch_accessibility(&cell, &check, item);
        } else if item.check_label.is_none() && !rows.plain_checks() {
            check.setAccessibilityLabel(cell.accessibilityLabel().as_deref());
        }
        if item.switch && palette.is_some() {
            content_end = content_end.min(check.frame().origin.x - 6.);
            0.
        } else {
            super::rows::LEADING + super::rows::CHECK + f64::from(item.indent)
        }
    } else {
        0.
    };
    let (left, span) = if shell.is_some() {
        (0., frame.size.width)
    } else {
        (left, content_end - left)
    };
    let bounds = crate::Rect {
        x: left + inset,
        width: (span - inset).max(0.),
        height,
        ..Default::default()
    };
    let content = populate(
        (mtm, style::scale(table)),
        cell,
        layout,
        bounds,
        theme,
        old,
        Some((target, item)),
    )?;
    let Some(shell) = shell else {
        return Some(content);
    };
    if !content.isDescendantOf(&shell) {
        shell.addSubview(&content);
    }
    target.inline_buttons(&shell, &rows, item, 1, start - prefix, end);
    Some(shell)
}

pub(super) fn tooltip(
    mtm: MainThreadMarker,
    tip: crate::RowTooltip,
    frame: NSRect,
    theme: Theme,
) -> Option<Retained<NSView>> {
    // SAFETY: Cell has initialized ivars and inherits NSView's designated initializer.
    let cell: Retained<Cell> = unsafe {
        msg_send![super(Cell::alloc(mtm).set_ivars(RefCell::default())), initWithFrame:frame]
    };
    cell.setIdentifier(Some(objc2_foundation::ns_string!("PeelTooltip")));
    cell.setAccessibilityIdentifier(Some(objc2_foundation::ns_string!("peel-row-tooltip")));
    cell.setAccessibilityElement(true);
    cell.setAccessibilityLabel(Some(&NSString::from_str(&tip.label)));
    // SAFETY: This process-lifetime role is defined by AppKit.
    cell.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
    let bounds = crate::Rect {
        width: frame.size.width,
        height: frame.size.height,
        ..Default::default()
    };
    populate(
        (mtm, 2.),
        cell,
        tip.content,
        bounds,
        theme,
        std::iter::empty(),
        None,
    )
}

fn populate(
    (mtm, scale): (MainThreadMarker, f64),
    cell: Retained<Cell>,
    layout: crate::View<()>,
    bounds: crate::Rect,
    theme: Theme,
    mut old: impl Iterator<Item = Retained<NSView>>,
    row: Option<(&Target, &crate::Item)>,
) -> Option<Retained<NSView>> {
    let height = bounds.height;
    let mut fills = cell.ivars().borrow_mut();
    fills.clear();
    let mut supported = true;
    let mut buttons = commands::Buttons::new(row);
    layout.place(
        bounds,
        &mut fills,
        None,
        Default::default(),
        &mut Vec::new(),
        &mut |key, control, b, _| {
            buttons.visit(key, b);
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
            if hints.as_ref().is_some_and(|s| s.image.is_some()) {
                supported = false;
                return;
            }
            if let Some(style) = hints
                .as_ref()
                .filter(|s| s.svg.is_some() || s.row_mark.is_some())
            {
                let tint = style
                    .text
                    .foreground
                    .filter(|_| !style.preserve_svg_color && style.row_mark.is_none());
                let size = style.svg_size.unwrap_or(16);
                let image = style
                    .row_mark
                    .as_ref()
                    .map(style::mark)
                    .or_else(|| style::svg(style.svg?, tint.is_some(), size, 0, 0));
                let Some(image) = image else {
                    supported = false;
                    return;
                };
                let view = match old.next().map(|v| v.downcast::<NSImageView>()) {
                    Some(Ok(view)) => view,
                    other => {
                        if let Some(Err(stale)) = other {
                            stale.removeFromSuperview();
                        }
                        let view = NSImageView::new(mtm);
                        view.setAccessibilityElement(false);
                        cell.addSubview(&view);
                        view
                    }
                };
                view.setImage(Some(&image));
                view.setContentTintColor(tint.map(style::color).as_deref());
                let side = f64::from(size);
                view.setFrame(NSRect::new(
                    NSPoint::new(
                        b.x + (b.width - side) / 2.,
                        height - b.y - b.height + (b.height - side) / 2.,
                    ),
                    NSSize::new(side, side),
                ));
                return;
            }
            let label = match old.next().map(|v| v.downcast::<NSTextField>()) {
                Some(Ok(label)) => label,
                other => {
                    if let Some(Err(stale)) = other {
                        stale.removeFromSuperview();
                    }
                    let label = NSTextField::labelWithString(&NSString::new(), mtm);
                    label.setAccessibilityElement(false);
                    cell.addSubview(&label);
                    label
                }
            };
            let font = hints
                .as_ref()
                .map_or(if heading { theme.heading } else { theme.body }, |s| s.text);
            let lines = hints
                .as_ref()
                .and_then(|s| s.cell_lines)
                .unwrap_or(1)
                .max(1);
            let line_height = hints.as_ref().and_then(|s| s.line_height);
            let wraps = lines > 1 && hints.as_ref().is_some_and(|s| s.wrap_label);
            label.setUsesSingleLineMode(lines == 1 && line_height.is_none());
            label.setMaximumNumberOfLines(isize::from(lines));
            label.setLineBreakMode(if wraps {
                NSLineBreakMode::ByWordWrapping
            } else {
                NSLineBreakMode::ByTruncatingTail
            });
            style::end_cut_text_with_ellipsis(&label, wraps);
            label.setAlignment(if hints.as_ref().is_some_and(|s| s.centered) {
                NSTextAlignment::Center
            } else if hints.as_ref().is_some_and(|s| s.trailing) {
                NSTextAlignment::Right
            } else {
                NSTextAlignment::Natural
            });
            let face = style::font(font);
            label.setFont(Some(&face));
            label.setTextColor(
                font.foreground
                    .or(theme.body.foreground)
                    .map(style::color)
                    .as_deref(),
            );
            let value = NSString::from_str(&text);
            if line_height.is_some()
                || font.strikethrough
                || font.underline
                || font.background.is_some()
            {
                use objc2::AnyThread;
                use objc2_foundation::NSMutableAttributedString;
                let attrs = apple_text::attributes(crate::TextStyle {
                    foreground: font.foreground.or(theme.body.foreground),
                    ..font
                });
                // SAFETY: The attributes use AppKit keys with their corresponding native objects.
                let decorated = unsafe {
                    NSMutableAttributedString::initWithString_attributes(
                        NSMutableAttributedString::alloc(),
                        &value,
                        Some(&attrs),
                    )
                };
                if let Some(height) = line_height {
                    style::center_lines(&decorated, &face, height, &label, scale);
                }
                label.setAttributedStringValue(&decorated);
            } else {
                label.setStringValue(&value);
            }
            let visible = if wraps {
                let line = line_height.unwrap_or_else(|| style::line(&face));
                b.height.min(f64::from(lines) * line)
            } else {
                b.height
            };
            label.setFrame(NSRect::new(
                NSPoint::new(b.x, height - b.y - visible),
                NSSize::new(b.width, visible),
            ));
        },
    );
    drop(fills);
    for view in old {
        view.removeFromSuperview();
    }
    buttons.mount(&cell);
    cell.setNeedsDisplay(true);
    supported.then(|| cell.into_super())
}

#[cfg(test)]
mod tests;
