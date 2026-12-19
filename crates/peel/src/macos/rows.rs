use super::{style, Target};
use objc2::{rc::Retained, DefinedClass, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{ns_string, NSPoint, NSRect, NSSize, NSString};

pub(super) const SCROLLER_INSET: f64 = crate::view::scrollbar::TRACK - 2.;
pub(super) const LEADING: f64 = 9.;
pub(super) const CHECK: f64 = 24.;
const FOOTER: f64 = 20.;
const FIELDS: usize = 5;
const IMAGES: usize = 3;
const CONTROLS: usize = FIELDS + IMAGES;

const SWITCH: f64 = 36.;
const SWITCH_INSET: f64 = crate::view::scrollbar::TRACK;

pub(super) fn check_rect(frame: NSRect, item: &crate::Item, styled: bool) -> NSRect {
    let (x, width, height) = if item.switch && styled {
        (
            (frame.size.width - SWITCH_INSET - SWITCH).max(0.),
            SWITCH,
            20.,
        )
    } else {
        (5. + f64::from(item.indent), CHECK, CHECK)
    };
    NSRect::new(
        NSPoint::new(
            frame.origin.x + x,
            frame.origin.y + (frame.size.height - height) / 2.,
        ),
        NSSize::new(width, height),
    )
}

fn leading(item: &crate::Item, styled: bool) -> f64 {
    let check = item.checked.is_some() && !(item.switch && styled);
    LEADING + f64::from(item.indent) + if check { CHECK } else { 0. }
}

fn trailing(item: &crate::Item, styled: bool) -> f64 {
    if item.switch && styled {
        SWITCH_INSET + SWITCH + 6.
    } else {
        SCROLLER_INSET + TRAILING
    }
}
const TRAILING: f64 = 10.;
const DETAIL_TOP: f64 = 35.5;
const LABEL_INSET: f64 = 2.;
const NOTE_GAP: f64 = 8.;
const FOOTER_TOP: f64 = 57.5;
const FOOTER_GAP: f64 = 4.;
const FOOTER_MARK: f64 = 12.;
const FOOTER_LEAD_GAP: f64 = 6.;
const FOOTER_TRAILING_SHIFT: f64 = 1.;

fn buttons<'a>(
    rows: &'a crate::Rows,
    item: &'a crate::Item,
) -> impl DoubleEndedIterator<Item = (&'a crate::RowButton, &'a crate::RowCommand)> {
    rows.buttons().iter().filter_map(move |b| {
        if item.checked.is_some() || b.width == 0 {
            return None;
        }
        let command = item.commands.as_ref()?.iter().find(|c| c.key == b.key)?;
        item.command_enabled(command.key).then_some((b, command))
    })
}

fn button_width(rows: &crate::Rows, item: &crate::Item) -> f64 {
    buttons(rows, item)
        .map(|(b, _)| f64::from(b.width) + 6.)
        .sum()
}

fn trailing_width(item: &crate::Item, available: f64) -> f64 {
    if let Some(note) = &item.trailing {
        if item.switch {
            let count = u8::try_from(note.chars().take(48).count()).expect("bounded length");
            return (6. + f64::from(count) * 8.).min((available - 84.).max(0.));
        }
        let count = u8::try_from(note.chars().take(10).count()).expect("bounded length");
        (4. + f64::from(count) * 8.).max(36.).min(available / 3.)
    } else {
        0.
    }
}

objc2::define_class!(
    // SAFETY: Keep native checkbox tracking, keyboard and accessibility.
    // AppKit invokes the drawing override on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelRowCheckbox"]
    #[ivars=std::cell::Cell<(crate::CheckStyle, bool)>]
    struct Checkbox;

    impl Checkbox {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _dirty: NSRect) {
            let (palette, switch) = self.ivars().get();
            let checked = self.state() == NSControlStateValueOn;
            if switch {
                let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), 10., 10.);
                style::color(if checked { palette.selected } else { palette.background }).setFill();
                track.fill();
                if !checked {
                    style::color(palette.border).setStroke();
                    track.stroke();
                }
                let x = if checked { SWITCH - 18. } else { 2. };
                style::color(if checked { palette.mark } else { palette.border }).setFill();
                NSBezierPath::bezierPathWithOvalInRect(NSRect::new(NSPoint::new(x, 2.), NSSize::new(16., 16.))).fill();
                return;
            }
            let inset = if checked { 0. } else { 0.5 };
            let rect = NSRect::new(NSPoint::new(inset, inset), NSSize::new(CHECK - 2.*inset, CHECK - 2.*inset));
            let radius = 4. - inset;
            let box_path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
            style::color(if checked { palette.selected } else { palette.background }).setFill();
            box_path.fill();
            if checked {
                let tick = NSBezierPath::bezierPath();
                let point = |x, y| NSPoint::new(x, if self.isFlipped() { y } else { CHECK - y });
                tick.moveToPoint(point(7., 12.));
                tick.lineToPoint(point(10.5, 15.));
                tick.lineToPoint(point(17., 8.));
                style::color(palette.mark).setStroke();
                tick.stroke();
            } else {
                style::color(palette.border).setStroke();
                box_path.stroke();
            }
        }
    }
);

impl super::Mounted {
    pub(super) fn title_frame(&self, id: u64) -> Option<(Retained<NSTableView>, NSRect)> {
        let super::Widget::List(_, table) = &self.widget else {
            return None;
        };
        let rows = self.target.ivars().rows.borrow();
        let index = rows.position(id)?;
        let item = rows.items().get(index)?;
        let styled = rows.check_style.is_some();
        let leading = leading(item, styled);
        let mut frame = table.rectOfRow(isize::try_from(index).ok()?);
        let available = (table.tableColumns().objectAtIndex(0).width()
            - leading
            - trailing(item, styled)
            - button_width(&rows, item))
        .max(0.);
        let note = trailing_width(item, available);
        let row = isize::try_from(index).ok()?;
        let note_text = item
            .trailing
            .as_ref()
            .and_then(|_| table.viewAtColumn_row_makeIfNecessary(0, row, false))
            .and_then(|cell| cell.subviews().to_vec().into_iter().nth(2))
            .and_then(|view| view.downcast::<NSTextField>().ok())
            .and_then(|label| label.cell())
            .map(|cell| cell.cellSize().width - LABEL_INSET);
        frame.origin.x += leading + LABEL_INSET;
        frame.origin.y += if item.detail.is_some() {
            11.
        } else {
            (frame.size.height - 20.) / 2.
        };
        frame.size.width = match note_text {
            Some(text) => available - LABEL_INSET - text - NOTE_GAP,
            None => available - note - if note > 0. { 2. } else { 0. },
        }
        .max(0.);
        frame.size.height = 20.;
        Some((table.clone(), frame))
    }
}

pub(super) fn footer_height(item: &crate::Item, themed: bool, rows: &crate::Rows) -> f64 {
    if item.footer.is_some() && !(themed && rows.cell_height().is_some()) {
        FOOTER
    } else {
        0.
    }
}

fn refresh_visible(table: &NSTableView, include: impl Fn(usize) -> bool) {
    use objc2_foundation::{NSIndexSet, NSMutableIndexSet};
    let dirty = NSMutableIndexSet::new();
    table.enumerateAvailableRowViewsUsingBlock(&block2::StackBlock::new(
        |_: std::ptr::NonNull<NSTableRowView>, row: isize| {
            let Ok(i) = usize::try_from(row) else { return };
            if include(i) {
                dirty.addIndex(i);
            }
        },
    ));
    if dirty.count() != 0 {
        table.reloadDataForRowIndexes_columnIndexes(&dirty, &NSIndexSet::indexSetWithIndex(0));
    }
}

fn grown_footer(previous: &crate::Rows, next: &crate::Rows) -> Option<isize> {
    let index = next.items().iter().position(|item| {
        item.footer.is_some()
            && previous
                .position(item.id)
                .is_some_and(|i| previous.items()[i].footer.is_none())
    })?;
    isize::try_from(index).ok()
}

fn reveal_bottom_edge(table: &NSTableView, row: isize) {
    let rect = table.rectOfRow(row);
    let visible = table.visibleRect();
    let bottom = visible.origin.y + visible.size.height;
    if rect.origin.y < bottom && rect.origin.y + rect.size.height > bottom {
        table.scrollRowToVisible(row);
    }
}

impl Target {
    pub(super) fn resize_rows(&self, table: &NSTableView) {
        let width = table.tableColumns().objectAtIndex(0).width();
        let previous = self.ivars().column_width.replace(width);
        if previous == width {
            return;
        }
        let rows = self.ivars().rows.borrow();
        refresh_visible(table, |i| {
            let Some(item) = rows.items().get(i) else {
                return false;
            };
            if rows.cell_height().is_some() || item.checked.is_some() || !rows.buttons().is_empty()
            {
                return true;
            }
            let inset = leading(item, false) + trailing(item, false);
            let old = previous - inset;
            let new = width - inset;
            old.min(new) < 64. || trailing_width(item, old) != trailing_width(item, new)
        });
    }

    pub(super) fn sync_rows(&self, table: &NSTableView, next: &crate::Rows, height_changed: bool) {
        self.replace_rows(table, next, height_changed);
        self.retrack_hover(table);
    }

    fn replace_rows(&self, table: &NSTableView, next: &crate::Rows, height_changed: bool) {
        use objc2_foundation::{NSIndexSet, NSRange};
        let prior = usize::try_from(table.numberOfRows()).expect("nonnegative row count");
        let previous = self.ivars().rows.replace(next.clone());
        let count = next.items().len();
        let common = prior.min(count);
        let heights_moved = (previous.has_variable_cells() || next.has_variable_cells())
            && (0..common).any(|i| previous.cell_height_at(i) != next.cell_height_at(i));
        let cards_moved = (0..common).any(|i| {
            previous.card_at(i) != next.card_at(i)
                || previous.disclosure_at(i).is_some() != next.disclosure_at(i).is_some()
                || previous.items().get(i).map(|item| item.footer.is_some())
                    != next.items().get(i).map(|item| item.footer.is_some())
        });
        if prior != previous.items().len()
            || (common > 0
                && (height_changed
                    || heights_moved
                    || cards_moved
                    || previous.check_style.is_some() != next.check_style.is_some()))
        {
            table.reloadData();
            if let Some(row) = grown_footer(&previous, next) {
                reveal_bottom_edge(table, row);
            }
            return;
        }
        if prior != count {
            let tail =
                NSIndexSet::indexSetWithIndexesInRange(NSRange::new(common, prior.abs_diff(count)));
            if prior > count {
                table.removeRowsAtIndexes_withAnimation(
                    &tail,
                    NSTableViewAnimationOptions::EffectNone,
                );
            } else {
                table.insertRowsAtIndexes_withAnimation(
                    &tail,
                    NSTableViewAnimationOptions::EffectNone,
                );
            }
        }
        if common == 0 {
            return;
        }
        let refresh_all = previous.cell_height().is_some()
            || next.cell_height().is_some()
            || previous.check_style != next.check_style
            || previous.buttons() != next.buttons();
        refresh_visible(table, |i| {
            i < common && (refresh_all || previous.items()[i] != next.items()[i])
        });
        if previous.row_actions() != next.row_actions() {
            let state = self.ivars();
            for id in [
                state.menu_open.get(),
                state.held.get().map(|held| held.id),
                state.hover.get().map(|(id, _)| id),
            ]
            .into_iter()
            .flatten()
            {
                self.refresh_row(table, id);
            }
        }
    }

    pub(super) fn make_check(
        &self,
        palette: Option<crate::CheckStyle>,
        switch: bool,
    ) -> Retained<NSButton> {
        if let Some(palette) = palette {
            let check =
                Checkbox::alloc(self.mtm()).set_ivars(std::cell::Cell::new((palette, switch)));
            // SAFETY: Checkbox inherits NSButton's designated initializer.
            let check: Retained<Checkbox> =
                unsafe { objc2::msg_send![super(check), initWithFrame: NSRect::default()] };
            check.setButtonType(NSButtonType::Switch);
            check.setTitle(&NSString::new());
            // SAFETY: The table retains the target for the cell's lifetime.
            // AppKit passes the button to the single-argument action.
            unsafe {
                check.setTarget(Some(self));
                check.setAction(Some(objc2::sel!(peelCheck:)));
            }
            check.into_super()
        } else {
            // SAFETY: The table retains the target while the checkbox is mounted.
            // AppKit passes the button to the single-argument action.
            unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::new(),
                    Some(self),
                    Some(objc2::sel!(peelCheck:)),
                    self.mtm(),
                )
            }
        }
    }

    pub(super) fn sync_check(
        check: &NSButton,
        frame: NSRect,
        item: &crate::Item,
        value: bool,
        palette: Option<crate::CheckStyle>,
    ) {
        check.setTag(isize::from_ne_bytes(item.id.to_ne_bytes()));
        check.setState(if value {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        check.setAccessibilityLabel(Some(&NSString::from_str(
            item.check_label.as_deref().unwrap_or(&item.label),
        )));
        check.setAutoresizingMask(if item.switch && palette.is_some() {
            NSAutoresizingMaskOptions::ViewMinXMargin
        } else {
            NSAutoresizingMaskOptions::empty()
        });
        check.setFrame(check_rect(frame, item, palette.is_some()));
        if let Some(palette) = palette {
            check
                .downcast_ref::<Checkbox>()
                .expect("styled checkbox")
                .ivars()
                .set((palette, item.switch));
            NSView::setNeedsDisplay(check, true);
        }
    }

    pub(super) fn cell(&self, table: &NSTableView, index: isize) -> Option<Retained<NSView>> {
        let state = self.ivars();
        let rows = state.rows.borrow();
        let position = usize::try_from(index).ok()?;
        let item = rows.items().get(position)?;
        if let (Some(style), Some(_)) = (rows.disclosure_style(), state.theme) {
            if item.is_disclosure() {
                let hovered = state.hover.get().is_some_and(|(id, _)| id == item.id);
                return Some(self.disclosure_cell(table, item, style, hovered));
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
        let reserved = button_width(&rows, item);
        if let (Some(theme), Some(height), false) =
            (state.theme, rows.cell_height_at(position), item.switch)
        {
            if let Some(layout) = rows.cell(position, theme) {
                if let Some(view) =
                    super::cells::render(table, layout, item, theme, height, self, palette)
                {
                    return Some(view);
                }
            }
        }
        let id = if reserved > 0. {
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
            for idx in 0..FIELDS {
                let label = NSTextField::labelWithString(&NSString::new(), self.mtm());
                label.setUsesSingleLineMode(true);
                label.setMaximumNumberOfLines(1);
                label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                if idx == 2 || idx == 3 {
                    label.setAlignment(NSTextAlignment::Right);
                    label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                } else {
                    label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                }
                cell.addSubview(&label);
            }
            for mask in [
                NSAutoresizingMaskOptions::empty(),
                NSAutoresizingMaskOptions::ViewMinXMargin,
                NSAutoresizingMaskOptions::ViewMinXMargin,
            ] {
                let image = NSImageView::new(self.mtm());
                image.setAutoresizingMask(mask);
                image.setAccessibilityElement(false);
                cell.addSubview(&image);
            }
            if item.checked.is_some() {
                let check = self.make_check(palette, item.switch);
                cell.addSubview(&check);
            }
            cell
        });
        let width = table.tableColumns().objectAtIndex(0).width();
        let height = table.rowHeight() + footer_height(item, state.theme.is_some(), &rows);
        cell.setFrameSize(NSSize::new(width, height));
        let fields = cell.subviews();
        if let Some(value) = item.checked {
            let check = fields
                .objectAtIndex(CONTROLS)
                .downcast::<NSButton>()
                .expect("row checkbox");
            Self::sync_check(&check, cell.bounds(), item, value, palette);
        }
        let leading = leading(item, palette.is_some());
        let available = (width - leading - trailing(item, palette.is_some()) - reserved).max(0.);
        if reserved > 0. {
            let mut x = leading + available + 6.;
            let mut slot = CONTROLS;
            for (spec, command) in buttons(&rows, item) {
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
                    button.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                    cell.addSubview(&button);
                    button
                };
                slot += 1;
                let w = f64::from(spec.width);
                let h = height.min(32.);
                button.setHidden(false);
                button.setFrame(NSRect::new(
                    NSPoint::new(x, (height - h) / 2.),
                    NSSize::new(w, h),
                ));
                x += w + 6.;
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
                button.setAccessibilityLabel(Some(&NSString::from_str(&format!(
                    "{} {}",
                    command.label, item.label
                ))));
                if let Some(theme) = state.theme {
                    button.setFont(Some(&style::font(theme.secondary)));
                    button.setContentTintColor(
                        theme.secondary.foreground.map(style::color).as_deref(),
                    );
                }
            }
            for index in slot..fields.count() {
                fields.objectAtIndex(index).setHidden(true);
            }
        }
        let note_width = trailing_width(item, available);
        let body = state.theme.map(|theme| theme.body).unwrap_or_default();
        let detail = state.theme.map_or(body, |theme| theme.secondary);
        let set_image = |idx, icon: Option<&crate::SvgIcon>, x, center, size, gap| {
            let view = fields
                .objectAtIndex(idx)
                .downcast::<NSImageView>()
                .expect("row image");
            let image = icon
                .filter(|_| available >= 64.)
                .and_then(|icon| style::template(icon.bytes));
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
                if let Some(ink) = detail.foreground {
                    view.setContentTintColor(Some(&style::color(ink)));
                }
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
            width - reserved - SCROLLER_INSET - 23.,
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
        let top = if item.detail.is_some() {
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
        let title = match state.theme.and_then(|theme| theme.heading.foreground) {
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
        let missing = (left == 0. && detail_icon.is_some()) || (right == 0. && badge.is_some());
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
        let footer = item.footer.as_deref().unwrap_or("");
        let lead = item
            .footer
            .as_ref()
            .and(item.footer_lead.as_deref())
            .unwrap_or("");
        set_line(3, footer, FOOTER_TOP, detail);
        set_line(4, lead, FOOTER_TOP, detail);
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
        let layout = FooterLayout::new(item, available, measure(3, footer), measure(4, lead));
        let end = leading + layout.end;
        let label = |idx| {
            fields
                .objectAtIndex(idx)
                .downcast::<NSTextField>()
                .expect("row label")
        };
        if !footer.is_empty() {
            let field = label(3);
            field.setHidden(!layout.text);
            field.setFrame(NSRect::new(
                NSPoint::new(end + LABEL_INSET - available, height - FOOTER_TOP - 20.),
                NSSize::new(available, 20.),
            ));
        }
        if !lead.is_empty() {
            label(4).setFrame(NSRect::new(
                NSPoint::new(leading, height - FOOTER_TOP - 20.),
                NSSize::new(layout.lead + 2. * LABEL_INSET, 20.),
            ));
        }
        set_image(
            FIELDS + 2,
            item.footer_icon.filter(|_| layout.mark),
            end - layout.group,
            FOOTER_TOP + 8.5,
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
        }
        Some(cell)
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
const OUTLINE_BOTTOM: f64 = 1.;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Held {
    pub id: u64,
    pub opened_by: Option<crate::Key>,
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
        let room = content - lead - FOOTER_LEAD_GAP;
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
            lead: (content + FOOTER_TRAILING_SHIFT - group - FOOTER_LEAD_GAP).max(0.),
            text,
            mark,
        }
    }
}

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
                    super::disclosure::stroke_ring(header, self.bounds());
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

pub(super) fn row(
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

pub(super) fn set_hover_fill(row: &NSTableRowView, fill: Option<crate::Rgb>) {
    if let Some(row) = row.downcast_ref::<TableRow>() {
        if row.ivars().5.replace(fill) != fill {
            row.setNeedsDisplay(true);
        }
    }
}

pub(super) fn table_of(view: &NSView) -> Option<Retained<NSTableView>> {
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

pub(super) fn track_rows(table: &NSTableView) {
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

fn action_at(table: &NSTableView, row: isize, location: NSPoint) -> Option<usize> {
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

impl Target {
    pub(super) fn hover_fill(&self, rows: &crate::Rows, index: usize) -> Option<crate::Rgb> {
        let fill = rows.row_actions()?.row_fill?;
        let item = rows
            .items()
            .get(index)
            .filter(|item| !item.is_disclosure())?;
        let state = self.ivars();
        let hovered = state.hover.get().is_some_and(|(id, _)| id == item.id);
        (hovered && state.menu_open.get().is_none() && state.held.get().is_none()).then_some(fill)
    }

    fn refresh_row(&self, table: &NSTableView, id: u64) {
        use objc2_foundation::NSIndexSet;
        let rows = self.ivars().rows.borrow();
        let Some(index) = rows.position(id) else {
            return;
        };
        let Ok(row) = isize::try_from(index) else {
            return;
        };
        if let Some(view) = table.rowViewAtRow_makeIfNecessary(row, false) {
            set_hover_fill(&view, self.hover_fill(&rows, index));
        }
        drop(rows);
        table.reloadDataForRowIndexes_columnIndexes(
            &NSIndexSet::indexSetWithIndex(index),
            &NSIndexSet::indexSetWithIndex(0),
        );
    }

    pub(super) fn track_hover(&self, table: &NSTableView, location: Option<NSPoint>) {
        let location = location.filter(|_| self.ivars().covered.get().is_none());
        let next = location.and_then(|location| {
            let rows = self.ivars().rows.borrow();
            if rows.row_actions().is_none() && !rows.has_disclosures() {
                return None;
            }
            let point = table.convertPoint_fromView(location, None);
            if !table.mouse_inRect(point, table.visibleRect()) {
                return None;
            }
            let row = table.rowAtPoint(point);
            let item = rows.items().get(usize::try_from(row).ok()?)?;
            if item.is_disclosure() {
                return Some((item.id, None));
            }
            rows.row_actions()?;
            item.commands.as_ref()?;
            Some((item.id, action_at(table, row, location)))
        });
        let previous = self.ivars().hover.replace(next);
        if previous == next {
            return;
        }
        let ids = [previous.map(|(id, _)| id), next.map(|(id, _)| id)];
        for id in ids.iter().flatten() {
            self.refresh_row(table, *id);
        }
    }

    pub(super) fn retrack_hover(&self, table: &NSTableView) {
        if self.ivars().hover.get().is_none() {
            return;
        }
        let location = table
            .window()
            .map(|window| window.mouseLocationOutsideOfEventStream());
        self.track_hover(table, location);
    }

    pub(super) fn set_covered(&self, table: &NSTableView, covered: bool) {
        let state = self.ivars();
        if covered {
            if state.covered.get().is_none() {
                state.covered.set(Some(state.hover.get().is_some()));
                self.track_hover(table, None);
            }
            return;
        }
        let Some(hovered) = state.covered.take() else {
            return;
        };
        let location = table.window().filter(|_| hovered).and_then(|window| {
            let topmost = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(
                NSEvent::mouseLocation(),
                0,
                self.mtm(),
            ) == window.windowNumber();
            topmost.then(|| window.mouseLocationOutsideOfEventStream())
        });
        self.track_hover(table, location);
    }

    pub(super) fn set_menu_open(&self, table: &NSTableView, id: Option<u64>) {
        let previous = self.ivars().menu_open.replace(id);
        if previous != id {
            self.refresh_revealed(table, [previous, id]);
        }
    }

    pub(super) fn set_held(&self, table: &NSTableView, held: Option<Held>) {
        let previous = self.ivars().held.replace(held);
        if previous != held {
            self.refresh_revealed(table, [previous.map(|h| h.id), held.map(|h| h.id)]);
        }
    }

    fn refresh_revealed(&self, table: &NSTableView, ids: [Option<u64>; 2]) {
        if self.ivars().rows.borrow().row_actions().is_none() {
            return;
        }
        let hovered = self.ivars().hover.get().map(|(id, _)| id);
        let mut seen = Vec::with_capacity(3);
        for id in ids.into_iter().chain([hovered]).flatten() {
            if !seen.contains(&id) {
                seen.push(id);
                self.refresh_row(table, id);
            }
        }
    }

    pub(super) fn pop_up_row_menu_for(&self, table: &NSTableView, id: u64) {
        let Some(index) = self
            .ivars()
            .rows
            .borrow()
            .position(id)
            .and_then(|index| isize::try_from(index).ok())
        else {
            return;
        };
        table.scrollRowToVisible(index);
        let Some(menu) = self.menu_at(index) else {
            return;
        };
        self.set_menu_open(table, Some(id));
        let button = table
            .viewAtColumn_row_makeIfNecessary(0, index, false)
            .and_then(|cell| menu_button(&cell));
        if let Some(button) = button {
            let below = if button.isFlipped() {
                button.bounds().size.height + 4.
            } else {
                -4.
            };
            menu.popUpMenuPositioningItem_atLocation_inView(
                None,
                NSPoint::new(0., below),
                Some(&button),
            );
        } else {
            let rect = table.rectOfRow(index);
            menu.popUpMenuPositioningItem_atLocation_inView(
                None,
                NSPoint::new(12., rect.origin.y + rect.size.height),
                Some(table),
            );
        }
        self.set_menu_open(table, None);
    }

    pub(super) fn pop_up_row_menu(&self, table: &NSTableView, id: u64, anchor: &NSView) {
        let Some(row) = self
            .ivars()
            .rows
            .borrow()
            .position(id)
            .and_then(|index| isize::try_from(index).ok())
        else {
            return;
        };
        let Some(menu) = self.menu_at(row) else {
            return;
        };
        self.set_menu_open(table, Some(id));
        let below = if anchor.isFlipped() {
            anchor.bounds().size.height + 4.
        } else {
            -4.
        };
        menu.popUpMenuPositioningItem_atLocation_inView(
            None,
            NSPoint::new(0., below),
            Some(anchor),
        );
        self.set_menu_open(table, None);
    }
}

fn menu_button(view: &NSView) -> Option<Retained<NSView>> {
    let subviews = view.subviews();
    (0..subviews.count()).find_map(|i| {
        let child = subviews.objectAtIndex(i);
        if child.isHidden() {
            return None;
        }
        if child
            .identifier()
            .is_some_and(|id| &*id == ns_string!("peel-row-menu"))
        {
            return Some(child);
        }
        menu_button(&child)
    })
}

struct Command {
    list: crate::Key,
    row: u64,
    key: crate::Key,
}

objc2::define_class!(
    // SAFETY: The menu keeps the target alive on AppKit's main thread.
    #[unsafe(super=objc2_foundation::NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelRowCommandTarget"]
    #[ivars=Command]
    struct CommandTarget;

    impl CommandTarget {
        #[unsafe(method(peelRowCommand:))]
        fn invoke(&self, _: &NSMenuItem) {
            let command = self.ivars();
            super::send(super::Event::Input(command.list, crate::Input::ContextMenu(command.row, command.key)));
        }
    }
);

impl Target {
    pub(super) fn menu_at(&self, index: isize) -> Option<Retained<NSMenu>> {
        let rows = self.ivars().rows.borrow();
        let row = rows.items().get(usize::try_from(index).ok()?)?;
        let commands = row.commands.as_ref()?;
        let menu = NSMenu::new(self.mtm());
        menu.setAutoenablesItems(false);
        for command in commands.iter() {
            if command.is_separator() {
                menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
                continue;
            }
            if !row.command_enabled(command.key) {
                let item = NSMenuItem::new(self.mtm());
                item.setTitle(&NSString::from_str(&command.label));
                item.setEnabled(false);
                menu.addItem(&item);
                continue;
            }
            let target = CommandTarget::alloc(self.mtm()).set_ivars(Command {
                list: self.ivars().key,
                row: row.id,
                key: command.key,
            });
            // SAFETY: NSObject init takes no arguments. The represented object
            // retains this target for the lifetime of the single-sender action.
            unsafe {
                let target: Retained<CommandTarget> = objc2::msg_send![super(target), init];
                let item = menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(&command.label),
                    Some(objc2::sel!(peelRowCommand:)),
                    &NSString::new(),
                );
                item.setRepresentedObject(Some(&target));
                item.setTarget(Some(&target));
            }
        }
        Some(menu)
    }
}

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_preview(&mut self) {
        let Some(preview) = self.ui.row_preview() else {
            if let Some((view, _)) = self.preview.take() {
                view.removeFromSuperview();
            }
            return;
        };
        let (view, width) = self.preview.get_or_insert_with(|| {
            let mtm = self.window.mtm();
            let view = NSView::new(mtm);
            view.setAccessibilityIdentifier(Some(ns_string!("peel-row-preview")));
            view.setAccessibilityElement(false);
            view.setWantsLayer(true);
            let label =
                NSTextField::labelWithString(&NSString::from_str(&preview.item.title()), mtm);
            label.setAccessibilityElement(false);
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            if let Some(t) = self.theme {
                label.setFont(Some(&style::font(t.secondary)));
                if let Some(c) = t.body.foreground {
                    label.setTextColor(Some(&style::color(c)));
                }
            }
            label.sizeToFit();
            let size = label.frame().size;
            if let Some(layer) = view.layer() {
                let surface = self
                    .theme
                    .map_or_else(NSColor::windowBackgroundColor, |t| style::color(t.surface));
                layer.setBackgroundColor(Some(&surface.CGColor()));
                layer.setCornerRadius(6.);
                if let Some(c) = preview.accent {
                    layer.setBorderColor(Some(&style::color(c).CGColor()));
                    layer.setBorderWidth(1.);
                }
            }
            let bounds = preview.bounds(size.width);
            view.setFrameSize(NSSize::new(bounds.width, bounds.height));
            label.setFrame(NSRect::new(
                NSPoint::new(12., (bounds.height - size.height) * 0.5),
                NSSize::new((bounds.width - 24.).max(0.), size.height),
            ));
            label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            view.addSubview(&label);
            self.content.addSubview(&view);
            (view, size.width)
        });
        let b = preview.bounds(*width);
        view.setFrame(NSRect::new(
            NSPoint::new(b.x, self.content.bounds().size.height - b.y - b.height),
            NSSize::new(b.width, b.height),
        ));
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
