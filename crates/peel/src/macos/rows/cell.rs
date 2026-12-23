use super::*;

impl Target {
    pub(in crate::macos) fn switch_accessibility(
        cell: &NSView,
        check: &NSButton,
        item: &crate::Item,
    ) {
        let summary = item.switch.then(|| {
            let row = crate::Item {
                checked: None,
                check_label: None,
                ..item.clone()
            };
            NSString::from_str(&row.display_text(", "))
        });
        cell.setAccessibilityLabel(summary.as_deref());
        if let Some(button) = check.cell() {
            let name = item
                .switch
                .then(|| NSString::from_str(item.check_label.as_deref().unwrap_or(&item.label)));
            button.setAccessibilityLabel(name.as_deref());
        }
    }

    pub(in crate::macos) fn cell(
        &self,
        table: &NSTableView,
        index: isize,
    ) -> Option<Retained<NSView>> {
        let state = self.ivars();
        let rows = state.rows.borrow();
        let position = usize::try_from(index).ok()?;
        let item = rows.items().get(position)?;
        if let (Some(style), Some(_)) = (rows.disclosure_style(), state.theme.get()) {
            if item.is_disclosure() {
                let hovered = state.hover.get().is_some_and(|(id, _)| id == item.id);
                let cell = self.disclosure_cell(table, item, style, hovered);
                super::tooltip::set(&cell, &rows, item);
                return Some(cell);
            }
        }
        let palette = rows
            .check_style
            .filter(|_| item.checked.is_some())
            .map(|mut palette| {
                if let Some(color) = item.check_color {
                    palette.selected = color;
                }
                palette
            });
        if let (Some(theme), Some(height), false) = (
            state.theme.get(),
            rows.cell_height_at(position),
            item.switch && (palette.is_none() || !rows.plain_checks()),
        ) {
            if let Some(layout) = rows.cell(position, theme) {
                if let Some(view) =
                    super::super::cells::render(table, layout, item, theme, height, self, palette)
                {
                    super::tooltip::set(&view, &rows, item);
                    return Some(view);
                }
            }
        }
        let (prefix, suffix) = button_widths(&rows, item);
        let reserved = prefix + suffix;
        let split = item
            .detail_end
            .as_ref()
            .filter(|_| item.detail.is_some() && reserved == 0. && item.checked.is_none());
        let id = if split.is_some() {
            ns_string!("PeelSplitDetailCell")
        } else if reserved > 0. {
            ns_string!("PeelListButtonCell")
        } else if palette.is_some() {
            ns_string!("PeelStyledCheckCell")
        } else if item.checked.is_some() {
            ns_string!("PeelCheckedListCell")
        } else {
            ns_string!("PeelListCell")
        };
        // SAFETY: Only programmatic instances with the identifier below are reused.
        let cell = unsafe { table.makeViewWithIdentifier_owner(id, None) }.unwrap_or_else(|| {
            let cell = NSView::new(self.mtm());
            cell.setIdentifier(Some(id));
            let add_label = |idx| {
                let label = NSTextField::labelWithString(&NSString::new(), self.mtm());
                if item.checked.is_none() && reserved == 0. {
                    label.setAccessibilityElement(true);
                }
                label.setUsesSingleLineMode(true);
                label.setMaximumNumberOfLines(1);
                label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                if idx == 2 || idx == 3 || idx == CONTROLS + 1 {
                    if idx != CONTROLS + 1 {
                        label.setAlignment(NSTextAlignment::Right);
                    }
                    label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                } else {
                    label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                }
                cell.addSubview(&label);
            };
            for idx in 0..FIELDS {
                add_label(idx);
            }
            for mask in [
                NSAutoresizingMaskOptions::empty(),
                NSAutoresizingMaskOptions::ViewMinXMargin,
                NSAutoresizingMaskOptions::ViewMinXMargin,
                NSAutoresizingMaskOptions::ViewMinXMargin,
            ] {
                let image = NSImageView::new(self.mtm());
                image.setAutoresizingMask(mask);
                image.setAccessibilityElement(false);
                cell.addSubview(&image);
            }
            if split.is_some() {
                let icon = NSImageView::new(self.mtm());
                icon.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                cell.addSubview(&icon);
                add_label(CONTROLS + 1);
            }
            if item.checked.is_some() {
                let check = self.make_check(palette, item.switch);
                cell.addSubview(&check);
            }
            cell
        });
        let width = table.tableColumns().objectAtIndex(0).width();
        let height = card_height(item, state.theme.get().is_some(), &rows, table.rowHeight());
        cell.setFrameSize(NSSize::new(width, height));
        let fields = cell.subviews();
        if let Some(value) = item.checked {
            let check = fields
                .objectAtIndex(CONTROLS)
                .downcast::<NSButton>()
                .expect("row checkbox");
            Self::sync_check(&check, cell.bounds(), item, value, palette);
            Self::switch_accessibility(&cell, &check, item);
        }
        let start = leading(item, palette.is_some());
        let leading = start + prefix;
        let available = (width - leading - trailing(item, palette.is_some()) - suffix).max(0.);
        if reserved > 0. {
            self.inline_buttons(&cell, &rows, item, CONTROLS, start, leading + available);
        }
        let note_width = trailing_width(item, available);
        let body = state
            .theme
            .get()
            .map(|theme| theme.body)
            .unwrap_or_default();
        let detail = state.theme.get().map_or(body, |theme| theme.secondary);
        let set_image = |idx, icon: Option<&crate::SvgIcon>, x, center, size, gap| {
            let view = fields
                .objectAtIndex(idx)
                .downcast::<NSImageView>()
                .expect("row image");
            let mark = item
                .detail_mark
                .as_ref()
                .filter(|_| idx == FIELDS && item.detail.is_some());
            let image = if available < 64. {
                None
            } else if let Some(mark) = mark {
                Some(style::mark(mark))
            } else {
                icon.and_then(|icon| style::template(icon.bytes))
            };
            view.setImage(image.as_deref());
            view.setHidden(image.is_none());
            let alt = icon
                .filter(|icon| image.is_some() && !icon.alt.is_empty())
                .map(|icon| NSString::from_str(icon.alt));
            view.setAccessibilityElement(alt.is_some());
            view.setAccessibilityLabel(alt.as_deref());
            if image.is_some() {
                view.setFrame(NSRect::new(
                    NSPoint::new(x, height - center - size / 2.),
                    NSSize::new(size, size),
                ));
                view.setContentTintColor(
                    detail
                        .foreground
                        .filter(|_| mark.is_none())
                        .map(style::color)
                        .as_deref(),
                );
                size + gap
            } else {
                0.
            }
        };
        let detail_x = leading + 1.;
        let detail_icon = item.detail_icon.filter(|_| item.detail.is_some());
        let badge = item.badge.filter(|_| item.detail.is_some());
        let left = set_image(FIELDS, detail_icon, detail_x + 1., 44., 14., 5.);
        let right = set_image(
            FIELDS + 1,
            badge,
            width - suffix - SCROLLER_INSET - 23.,
            44.,
            12.,
            6.,
        );
        let set_line = |idx, text: &str, top: f64, font: crate::TextStyle| {
            let label = fields
                .objectAtIndex(idx)
                .downcast::<NSTextField>()
                .expect("row label");
            label.setFont(Some(&style::font(font)));
            if let Some(ink) = font.foreground {
                label.setTextColor(Some(&style::color(ink)));
            }
            label.setStringValue(&NSString::from_str(text));
            let (x, w) = match idx {
                0 if note_width > 0. => (leading, (available - note_width - 2.).max(0.)),
                1 => (detail_x + left, (available - left - right).max(0.)),
                2 => (leading + available - note_width, note_width),
                _ => (leading, available),
            };
            label.setFrame(NSRect::new(
                NSPoint::new(x, height - top - 20.),
                NSSize::new(w, 20.),
            ));
            label.setHidden(text.is_empty());
        };
        let compact = compact_card(item, state.theme.get().is_some(), &rows);
        let top = if item.detail.is_some() || compact {
            11.5
        } else {
            (table.rowHeight() - 20.) / 2. + if palette.is_some() { 1.5 } else { 0. }
        };
        let body = if palette.is_some() {
            crate::TextStyle {
                size: detail.size,
                ..body
            }
        } else {
            body
        };
        let title = match state.theme.get().and_then(|theme| theme.heading.foreground) {
            Some(ink) if item.emphasized => crate::TextStyle {
                foreground: Some(ink),
                ..body
            },
            _ => body,
        };
        let heading = if item.is_disclosure() {
            item.primary_text()
        } else {
            item.title()
        };
        set_line(0, &heading, top, title);
        let missing = (left == 0. && detail_icon.is_some())
            || (right == 0. && badge.is_some())
            || (item.detail_end.is_some() && split.is_none());
        if missing {
            set_line(
                1,
                &item.detail_text().unwrap_or_default(),
                DETAIL_TOP,
                detail,
            );
        } else {
            set_line(1, item.detail.as_deref().unwrap_or(""), DETAIL_TOP, detail);
        }
        set_line(2, item.trailing.as_deref().unwrap_or(""), top, detail);
        let label = |idx| {
            fields
                .objectAtIndex(idx)
                .downcast::<NSTextField>()
                .expect("row label")
        };
        let dot = fields
            .objectAtIndex(STATUS)
            .downcast::<NSImageView>()
            .expect("row status");
        let status = item
            .status
            .filter(|_| note_width > 0. && available >= 64.)
            .and_then(|color| Some((color, style::svg(DOT_SVG, true, 9, 0, 0)?)));
        dot.setHidden(status.is_none());
        super::pulse::apply(&dot, status.is_some() && item.status_pulse);
        dot.setAccessibilityElement(status.is_some());
        if let Some((color, image)) = status {
            label(2).setHidden(true);
            dot.setImage(Some(&image));
            dot.setContentTintColor(Some(&style::color(color)));
            // SAFETY: AppKit defines this immutable role string constant.
            dot.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
            dot.setAccessibilityLabel(item.trailing.as_deref().map(NSString::from_str).as_deref());
            dot.setFrame(NSRect::new(
                NSPoint::new(
                    leading + available - LABEL_INSET - DOT,
                    height - top - 10. - DOT / 2.,
                ),
                NSSize::new(DOT, DOT),
            ));
        }
        let footer_top = if compact {
            FOOTER_TOP - 24.
        } else {
            FOOTER_TOP
        };
        let footer = item.footer.as_deref().unwrap_or("");
        let lead = item
            .footer
            .as_ref()
            .and(item.footer_lead.as_deref())
            .unwrap_or("");
        set_line(3, footer, footer_top, detail);
        set_line(4, lead, footer_top, detail);
        let measure = |idx: usize, text: &str| {
            if text.is_empty() {
                return 0.;
            }
            fields
                .objectAtIndex(idx)
                .downcast::<NSTextField>()
                .ok()
                .and_then(|label| label.cell())
                .map_or(0., |cell| {
                    (cell.cellSize().width - 2. * LABEL_INSET).max(0.).ceil()
                })
        };
        if let Some(end) = split {
            let slot = CONTROLS + 1;
            set_line(slot, &end.text, DETAIL_TOP, detail);
            let field = label(slot);
            let detail_field = label(1);
            let mut bounds = detail_field.frame();
            let line = bounds.size.width - 2. * LABEL_INSET;
            let content = (available - 2. * LABEL_INSET).max(0.);
            let cap = (content * f64::from(end.max_percent) / 100.).round();
            let mark = if end.icon.is_some() {
                FOOTER_MARK + ROW_GAP
            } else {
                0.
            };
            let room = line - mark - ROW_GAP - 24.;
            let width = measure(slot, &end.text).min(cap).min(room);
            let x = bounds.origin.x + line - width;
            let show = !missing && width >= 1.;
            let icon = set_image(
                CONTROLS,
                end.icon.filter(|_| show),
                x + LABEL_INSET - mark,
                44.,
                FOOTER_MARK,
                ROW_GAP,
            );
            if show {
                bounds.size.width = line - width - icon - ROW_GAP + 2. * LABEL_INSET;
                detail_field.setFrame(bounds);
                field.setFrame(NSRect::new(
                    NSPoint::new(x, bounds.origin.y),
                    NSSize::new(width + 2. * LABEL_INSET, bounds.size.height),
                ));
            } else {
                field.setHidden(true);
                set_line(
                    1,
                    &item.detail_text().unwrap_or_default(),
                    DETAIL_TOP,
                    detail,
                );
            }
        }
        let tag = item.footer_tag.as_deref().filter(|_| item.footer.is_some());
        let tags = if reserved > 0. {
            [None, None]
        } else {
            [
                self.footer_field(
                    &cell,
                    ns_string!("PeelFooterSuffix"),
                    tag.and_then(|t| t.suffix.as_deref()),
                    detail,
                    u16::MAX,
                ),
                self.footer_field(
                    &cell,
                    ns_string!("PeelFooterTag"),
                    tag.map(|t| t.text.as_ref()),
                    crate::TextStyle {
                        foreground: tag.and_then(|t| t.ink).or(detail.foreground),
                        ..detail
                    },
                    tag.map_or(0, |t| t.max),
                ),
            ]
        };
        let reserved_text = tags.iter().flatten().map(|(_, w)| w + ROW_GAP).sum::<f64>();
        let layout = FooterLayout::new(
            item,
            available,
            measure(3, footer),
            measure(4, lead) + reserved_text,
        );
        let end = leading + layout.end;
        let mut remaining = layout.lead;
        for (field, natural) in tags.into_iter().flatten() {
            let width = natural.min(remaining);
            remaining -= width;
            field.setHidden(width == 0.);
            field.setFrame(NSRect::new(
                NSPoint::new(leading + remaining, height - footer_top - 20.),
                NSSize::new(width + 2. * LABEL_INSET, 20.),
            ));
            remaining = (remaining - ROW_GAP).max(0.);
        }
        if !footer.is_empty() {
            let field = label(3);
            field.setHidden(!layout.text);
            field.setFrame(NSRect::new(
                NSPoint::new(end + LABEL_INSET - available, height - footer_top - 20.),
                NSSize::new(available, 20.),
            ));
        }
        if !lead.is_empty() {
            label(4).setFrame(NSRect::new(
                NSPoint::new(leading, height - footer_top - 20.),
                NSSize::new(remaining + 2. * LABEL_INSET, 20.),
            ));
        }
        set_image(
            FIELDS + 2,
            item.footer_icon.filter(|_| layout.mark),
            end - layout.group,
            footer_top + 8.5,
            FOOTER_MARK,
            0.,
        );
        let reveal = self.reveal(&rows, item);
        self.layout_actions(
            &cell,
            &rows,
            item,
            reveal,
            ActionBounds {
                width,
                height,
                end: leading + available - LABEL_INSET,
            },
        );
        if reveal.is_some() {
            label(2).setHidden(true);
            fields.objectAtIndex(FIELDS + 1).setHidden(true);
            dot.setHidden(true);
        }
        super::tooltip::set(&cell, &rows, item);
        Some(cell)
    }

    pub(in crate::macos) fn inline_buttons(
        &self,
        cell: &NSView,
        rows: &crate::Rows,
        item: &crate::Item,
        mut slot: usize,
        mut left: f64,
        end: f64,
    ) {
        let fields = cell.subviews();
        let height = cell.bounds().size.height;
        let mut right = end + ROW_GAP;
        for (leading, spec, command) in buttons(rows, item) {
            let button = if slot < fields.count() {
                fields
                    .objectAtIndex(slot)
                    .downcast::<NSButton>()
                    .expect("inline row button")
            } else {
                // SAFETY: The table retains the main-thread target implementing peelInline: for NSButton.
                let button = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::new(),
                        Some(self),
                        Some(objc2::sel!(peelInline:)),
                        self.mtm(),
                    )
                };

                cell.addSubview(&button);
                button
            };
            slot += 1;
            let w = f64::from(spec.width);
            let h = height.min(32.);
            let x = if leading { &mut left } else { &mut right };
            button.setAutoresizingMask(if leading {
                NSAutoresizingMaskOptions::empty()
            } else {
                NSAutoresizingMaskOptions::ViewMinXMargin
            });
            button.setEnabled(item.command_enabled(command.key));
            button.setHidden(false);
            button.setFrame(NSRect::new(
                NSPoint::new(*x, (height - h) / 2.),
                NSSize::new(w, h),
            ));
            *x += w + ROW_GAP;
            button.setIdentifier(Some(&NSString::from_str(command.key)));
            button.setTag(isize::from_ne_bytes(item.id.to_ne_bytes()));
            let title = NSString::from_str(&command.label);
            button.setTitle(&title);
            let image = spec.icon.and_then(style::template);
            button.setImage(image.as_deref());
            button.setImagePosition(if image.is_some() {
                NSCellImagePosition::ImageOnly
            } else {
                NSCellImagePosition::NoImage
            });
            button.setBordered(image.is_none());
            button.setToolTip(image.is_some().then_some(&title));
            let name = NSString::from_str(&format!("{} {}", command.label, item.label));
            button.setAccessibilityLabel(Some(&name));
            if let Some(cell) = button.cell() {
                cell.setAccessibilityLabel(Some(&name));
            }
            if let Some(theme) = self.ivars().theme.get() {
                button.setFont(Some(&style::font(theme.secondary)));
                button.setContentTintColor(theme.secondary.foreground.map(style::color).as_deref());
            }
        }
        for index in slot..fields.count() {
            fields.objectAtIndex(index).setHidden(true);
        }
    }

    fn footer_field(
        &self,
        cell: &NSView,
        identifier: &NSString,
        text: Option<&str>,
        style: crate::TextStyle,
        max: u16,
    ) -> Option<(Retained<NSTextField>, f64)> {
        let subviews = cell.subviews();
        let existing = (CONTROLS..subviews.count())
            .map(|i| subviews.objectAtIndex(i))
            .find(|view| view.identifier().is_some_and(|id| &*id == identifier))
            .and_then(|view| view.downcast::<NSTextField>().ok());
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            if let Some(field) = existing {
                field.setHidden(true);
            }
            return None;
        };
        let field = existing.unwrap_or_else(|| {
            let field = NSTextField::labelWithString(&NSString::new(), self.mtm());
            field.setIdentifier(Some(identifier));
            field.setUsesSingleLineMode(true);
            field.setMaximumNumberOfLines(1);
            field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            field.setAccessibilityElement(true);
            cell.addSubview(&field);
            field
        });
        field.setHidden(false);
        field.setFont(Some(&style::font(style)));
        if let Some(ink) = style.foreground {
            field.setTextColor(Some(&style::color(ink)));
        }
        field.setStringValue(&NSString::from_str(text));
        let natural = field.cell().map_or(0., |cell| {
            (cell.cellSize().width - 2. * LABEL_INSET).max(0.).ceil()
        });
        Some((field, natural.min(f64::from(max))))
    }

    fn reveal(&self, rows: &crate::Rows, item: &crate::Item) -> Option<Reveal> {
        rows.row_actions()?;
        item.commands.as_ref()?;
        let state = self.ivars();
        if let Some(held) = state.held.get() {
            return (held.id == item.id)
                .then_some(held.opened_by.map_or(Reveal::Menu, Reveal::Action));
        }
        if let Some(id) = state.menu_open.get() {
            return (id == item.id).then_some(Reveal::Menu);
        }
        let (id, hovered) = state.hover.get()?;
        (id == item.id).then_some(Reveal::Hover(hovered))
    }

    fn layout_actions(
        &self,
        cell: &NSView,
        rows: &crate::Rows,
        item: &crate::Item,
        reveal: Option<Reveal>,
        bounds: ActionBounds,
    ) {
        let subviews = cell.subviews();
        let existing = (0..subviews.count())
            .map(|i| subviews.objectAtIndex(i))
            .find(|view| {
                view.identifier()
                    .is_some_and(|id| &*id == ns_string!("PeelRowActions"))
            });
        let (Some(reveal), Some(style)) = (reveal, rows.row_actions()) else {
            if let Some(view) = existing {
                view.setHidden(true);
            }
            return;
        };
        let container = existing.unwrap_or_else(|| {
            let view = NSView::new(self.mtm());
            view.setIdentifier(Some(ns_string!("PeelRowActions")));
            view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            cell.addSubview(&view);
            view
        });
        container.setHidden(false);
        let quick = if reveal == Reveal::Menu {
            Vec::new()
        } else {
            quick_actions(item)
        };
        let size = f64::from(style.size);
        let top = f64::from(style.inset);
        let (frame, widths) = if quick.is_empty() {
            let x = bounds.width - SCROLLER_INSET - f64::from(style.inset) - 1. - size;
            (
                NSRect::new(
                    NSPoint::new(x, bounds.height - top - size),
                    NSSize::new(size, size),
                ),
                vec![size],
            )
        } else {
            let widths: Vec<f64> = quick.iter().map(|(a, _)| f64::from(a.width)).collect();
            let total = widths.iter().sum::<f64>()
                + ACTION_GAP * f64::from(u8::try_from(widths.len() - 1).unwrap_or(u8::MAX));
            (
                NSRect::new(
                    NSPoint::new(bounds.end - total, bounds.height - top - size),
                    NSSize::new(total, size),
                ),
                widths,
            )
        };
        container.setFrame(frame);
        let title = subviews.objectAtIndex(0);
        let mut bounds = title.frame();
        bounds.size.width = (frame.origin.x - bounds.origin.x - ROW_GAP + LABEL_INSET).max(0.);
        title.setFrame(bounds);
        let buttons = container.subviews();
        let mut x = 0.;
        for (index, width) in widths.iter().copied().enumerate() {
            let button = if index < buttons.count() {
                buttons
                    .objectAtIndex(index)
                    .downcast::<NSButton>()
                    .expect("row action button")
            } else {
                // SAFETY: The table retains the main-thread target implementing peelRowAction:.
                let button = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::new(),
                        Some(self),
                        Some(objc2::sel!(peelRowAction:)),
                        self.mtm(),
                    )
                };
                button.setBordered(false);
                button.setWantsLayer(true);
                container.addSubview(&button);
                button
            };
            button.setHidden(false);
            button.setFrame(NSRect::new(NSPoint::new(x, 0.), NSSize::new(width, size)));
            x += width + ACTION_GAP;
            let (filled, lit) = reveal.lights(&quick, index);
            if let Some(layer) = button.layer() {
                layer.setCornerRadius(f64::from(style.radius));
                let fill = filled.then(|| style::color(style.button_fill).CGColor());
                layer.setBackgroundColor(fill.as_deref());
            }
            button.setTag(isize::from_ne_bytes(item.id.to_ne_bytes()));
            match quick.get(index) {
                None => {
                    button.setIdentifier(Some(ns_string!("peel-row-menu")));
                    button.setTitle(&NSString::new());
                    let image = style::svg(style.menu.bytes, true, style.image, 0, 0);
                    button.setImage(image.as_deref());
                    button.setImagePosition(NSCellImagePosition::ImageOnly);
                    let name = NSString::from_str(style.menu.alt);
                    button.setToolTip(Some(&name));
                    button.setAccessibilityLabel(Some(&name));
                    button.setContentTintColor(Some(&style::color(if lit {
                        style.hover_ink
                    } else {
                        style.menu_ink
                    })));
                }
                Some((action, command)) => {
                    button.setIdentifier(Some(&NSString::from_str(action.key)));
                    let image = style::svg(action.icon, true, style.caption.size, 0, 0);
                    button.setImage(image.as_deref());
                    let ink = style::color(if lit {
                        style.hover_ink
                    } else {
                        style.action_ink
                    });
                    if action.caption {
                        button.setImagePosition(NSCellImagePosition::ImageLeading);
                        button.setAttributedTitle(&caption(&command.label, style.caption, &ink));
                        button.setToolTip(None);
                    } else {
                        button.setTitle(&NSString::new());
                        button.setImagePosition(NSCellImagePosition::ImageOnly);
                        button.setToolTip(Some(&NSString::from_str(&command.label)));
                    }
                    button.setContentTintColor(Some(&ink));
                    button.setAccessibilityLabel(Some(&NSString::from_str(&format!(
                        "{} {}",
                        command.label, item.label
                    ))));
                }
            }
        }
        for index in widths.len()..buttons.count() {
            buttons.objectAtIndex(index).setHidden(true);
        }
    }
}

fn caption(
    text: &str,
    font: crate::TextStyle,
    ink: &NSColor,
) -> Retained<objc2_foundation::NSAttributedString> {
    use objc2::AllocAnyThread;
    let title = objc2_foundation::NSMutableAttributedString::initWithString(
        objc2_foundation::NSMutableAttributedString::alloc(),
        &NSString::from_str(text),
    );
    let range = objc2_foundation::NSRange::new(0, title.length());
    // SAFETY: AppKit's attribute keys are process-lifetime constants and
    // take a font and a color respectively.
    unsafe {
        title.addAttribute_value_range(NSFontAttributeName, &style::font(font), range);
        title.addAttribute_value_range(NSForegroundColorAttributeName, ink, range);
    }
    title.into_super()
}

const ACTION_GAP: f64 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reveal {
    Hover(Option<usize>),
    Menu,
    Action(crate::Key),
}

impl Reveal {
    fn lights(
        self,
        quick: &[(crate::RowAction, &crate::RowCommand)],
        index: usize,
    ) -> (bool, bool) {
        match self {
            Self::Hover(hovered) => (hovered == Some(index), hovered == Some(index)),
            Self::Menu => (true, true),
            Self::Action(_) if quick.is_empty() => (true, true),
            Self::Action(key) => (
                quick
                    .get(index)
                    .is_some_and(|(action, _)| action.key == key),
                false,
            ),
        }
    }
}

struct ActionBounds {
    width: f64,
    height: f64,
    end: f64,
}

fn quick_actions(item: &crate::Item) -> Vec<(crate::RowAction, &crate::RowCommand)> {
    let (Some(actions), Some(commands)) = (&item.actions, &item.commands) else {
        return Vec::new();
    };
    actions
        .iter()
        .filter_map(|action| {
            let command = commands.iter().find(|c| c.key == action.key)?;
            item.command_enabled(command.key)
                .then_some((*action, command))
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct FooterLayout {
    end: f64,
    group: f64,
    lead: f64,
    text: bool,
    mark: bool,
}

impl FooterLayout {
    fn new(item: &crate::Item, available: f64, width: f64, lead: f64) -> Self {
        let content = (available - 2. * LABEL_INSET).max(0.);
        let room = content - lead - ROW_GAP;
        let limit = match item.footer_max {
            0 => room,
            max => room.min(f64::from(max)),
        };
        let image = FOOTER_MARK + FOOTER_GAP;
        let (text, mark) = match item.footer_icon {
            None => (true, false),
            Some(_) if width + image <= limit => (true, true),
            Some(_) => (false, FOOTER_MARK <= content),
        };
        let group = match (text, mark) {
            (true, true) => width + image,
            (true, false) => width,
            (false, _) => FOOTER_MARK,
        };
        Self {
            end: LABEL_INSET + content + FOOTER_TRAILING_SHIFT,
            group,
            lead: (content + FOOTER_TRAILING_SHIFT - group - ROW_GAP).max(0.),
            text,
            mark,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FooterLayout, Reveal};

    #[test]
    fn row_actions_light_the_quick_action_that_opened_a_dialog() {
        let action = |key| crate::RowAction {
            key,
            width: 24,
            icon: b"<svg/>",
            caption: false,
        };
        let snooze = crate::RowCommand {
            key: "snooze",
            label: "Snooze".into(),
        };
        let settle = crate::RowCommand {
            key: "settle",
            label: "Settle".into(),
        };
        let quick = [(action("snooze"), &snooze), (action("settle"), &settle)];
        let held = Reveal::Action("snooze");
        assert_eq!(held.lights(&quick, 0), (true, false));
        assert_eq!(held.lights(&quick, 1), (false, false));
        assert_eq!(Reveal::Hover(Some(1)).lights(&quick, 1), (true, true));
        assert_eq!(Reveal::Hover(None).lights(&quick, 0), (false, false));
        assert_eq!(Reveal::Menu.lights(&[], 0), (true, true));
        assert_eq!(
            held.lights(&[], 0),
            (true, true),
            "without quick actions the menu button stands in, open"
        );
    }

    static MARK: crate::SvgIcon = crate::SvgIcon {
        bytes: b"<svg/>",
        alt: "Claude",
    };

    #[test]
    fn list_footer_keeps_the_mark_and_drops_a_name_that_does_not_fit() {
        let item = crate::Item::new(1, "Title")
            .footer("Sonnet 4.6", Some(&MARK))
            .footer_max(138);
        let wide = FooterLayout::new(&item, 200., 72., 0.);
        assert!(wide.text && wide.mark);
        assert_eq!((wide.end, wide.group), (199., 88.));
        let capped = FooterLayout::new(&item, 400., 130., 0.);
        assert!(
            !capped.text && capped.mark,
            "past the cap only the mark stays"
        );
        assert_eq!(capped.group, 12.);
        let branch = FooterLayout::new(&item, 200., 72., 120.);
        assert!(
            !branch.text && branch.mark,
            "a long branch takes the name's room"
        );
        assert_eq!(branch.lead, 200. - 4. + 1. - 12. - 6.);
        let plain = crate::Item::new(2, "Title").footer("Sonnet 4.6", None);
        let narrow = FooterLayout::new(&plain, 40., 72., 0.);
        assert!(
            narrow.text && !narrow.mark,
            "text without a mark always shows"
        );
    }
}
