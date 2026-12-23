pub(super) mod anchor;
mod cell;
pub(super) mod pulse;
mod table_row;
pub(super) mod tooltip;

use super::{style, Target};
use objc2::{rc::Retained, DefinedClass, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{ns_string, NSPoint, NSRect, NSSize, NSString};
use table_row::action_at;
pub(super) use table_row::{row, set_hover_fill, table_of, track_rows};

pub(super) const SCROLLER_INSET: f64 = crate::view::scrollbar::TRACK - 2.;
pub(super) const LEADING: f64 = 9.;
pub(super) const CHECK: f64 = 24.;
const FOOTER: f64 = 20.;
const FIELDS: usize = 5;
const IMAGES: usize = 4;
const STATUS: usize = FIELDS + 3;
const DOT: f64 = 9.;
static DOT_SVG: &[u8] =
    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><circle cx="9" cy="9" r="9"/></svg>"#;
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
pub(super) const LABEL_INSET: f64 = 2.;
const NOTE_GAP: f64 = 8.;
const FOOTER_TOP: f64 = 57.5;
const FOOTER_GAP: f64 = 4.;
const FOOTER_MARK: f64 = 12.;
const ROW_GAP: f64 = 6.;
const FOOTER_TRAILING_SHIFT: f64 = 1.;

fn buttons<'a>(
    rows: &'a crate::Rows,
    item: &'a crate::Item,
) -> impl DoubleEndedIterator<Item = (bool, &'a crate::RowButton, &'a crate::RowCommand)> {
    rows.buttons()
        .iter()
        .enumerate()
        .filter_map(move |(index, b)| {
            if item.checked.is_some() || b.width == 0 {
                return None;
            }
            let command = item.commands.as_ref()?.iter().find(|c| c.key == b.key)?;
            let leading = index < rows.leading_buttons;
            (leading || item.command_enabled(command.key)).then_some((leading, b, command))
        })
}

pub(super) fn button_widths(rows: &crate::Rows, item: &crate::Item) -> (f64, f64) {
    let mut widths = (0., 0.);
    for (leading, button, _) in buttons(rows, item) {
        let edge = if leading {
            &mut widths.0
        } else {
            &mut widths.1
        };
        *edge += f64::from(button.width) + ROW_GAP;
    }
    widths
}

fn shows_dot(item: &crate::Item, available: f64) -> bool {
    item.status.is_some() && item.trailing.is_some() && !item.switch && available >= 64.
}

fn trailing_width(item: &crate::Item, available: f64) -> f64 {
    if let Some(note) = &item.trailing {
        if item.switch {
            let count = u8::try_from(note.chars().take(48).count()).expect("bounded length");
            return (6. + f64::from(count) * 8.).min((available - 84.).max(0.));
        }
        if shows_dot(item, available) {
            return DOT + NOTE_GAP;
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
            let size = f64::from(palette.size).min(CHECK);
            let margin = (CHECK - size) / 2.;
            let edge = if checked { 0. } else { 0.5 };
            let inset = margin + edge;
            let rect = NSRect::new(NSPoint::new(inset, inset), NSSize::new(CHECK - 2.*inset, CHECK - 2.*inset));
            let radius = 4. - edge;
            let box_path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
            style::color(if checked { palette.selected } else { palette.background }).setFill();
            box_path.fill();
            if checked {
                let tick = NSBezierPath::bezierPath();
                let scaled = |v: f64| margin + v * size / CHECK;
                let point = |x, y| NSPoint::new(scaled(x), scaled(if self.isFlipped() { y } else { CHECK - y }));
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
        let (prefix, suffix) = button_widths(&rows, item);
        let leading = leading(item, styled) + prefix;
        let mut frame = table.rectOfRow(isize::try_from(index).ok()?);
        let available = (table.tableColumns().objectAtIndex(0).width()
            - leading
            - trailing(item, styled)
            - suffix)
            .max(0.);
        let note = trailing_width(item, available);
        let row = isize::try_from(index).ok()?;
        let note_text = item
            .trailing
            .as_ref()
            .filter(|_| !shows_dot(item, available))
            .and_then(|_| table.viewAtColumn_row_makeIfNecessary(0, row, false))
            .and_then(|cell| cell.subviews().to_vec().into_iter().nth(2))
            .and_then(|view| view.downcast::<NSTextField>().ok())
            .and_then(|label| label.cell())
            .map(|cell| cell.cellSize().width - LABEL_INSET);
        frame.origin.x += leading + LABEL_INSET;
        frame.origin.y += if item.detail.is_some()
            || compact_card(item, self.target.ivars().theme.get().is_some(), &rows)
        {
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

fn compact_card(item: &crate::Item, themed: bool, rows: &crate::Rows) -> bool {
    themed && item.detail.is_none() && rows.row_actions().is_some() && rows.cell_height().is_none()
}

pub(super) fn card_height(item: &crate::Item, themed: bool, rows: &crate::Rows, base: f64) -> f64 {
    let body = if compact_card(item, themed, rows) {
        42.
    } else {
        base
    };
    if item.footer.is_some() && !(themed && rows.cell_height().is_some()) {
        body + FOOTER
    } else {
        body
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
            if rows.cell_height().is_some()
                || item.is_disclosure()
                || item.checked.is_some()
                || !rows.buttons().is_empty()
            {
                return true;
            }
            let inset = leading(item, false) + trailing(item, false);
            let old = previous - inset;
            let new = width - inset;
            let narrow = old.min(new);
            let footer_changes = item.footer.is_some()
                && (item.footer_lead.is_some()
                    || item.footer_tag.is_some()
                    || item.footer_max == 0
                    || narrow < f64::from(item.footer_max) + 2. * LABEL_INSET + ROW_GAP);
            footer_changes || narrow < 64. || trailing_width(item, old) != trailing_width(item, new)
        });
    }

    pub(super) fn refresh_pulses(&self, table: &NSTableView) {
        let rows = self.ivars().rows.borrow();
        refresh_visible(table, |i| {
            rows.items().get(i).is_some_and(|item| item.status_pulse)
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
                || previous.items().get(i).is_some_and(|p| p.detail.is_some())
                    != next.items()[i].detail.is_some()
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
        let mut changed_heights = None;
        for (i, (old, new)) in previous.items().iter().zip(next.items()).enumerate() {
            if old.footer.is_some() != new.footer.is_some() {
                changed_heights
                    .get_or_insert_with(objc2_foundation::NSMutableIndexSet::new)
                    .addIndex(i);
            }
        }
        if let Some(rows) = changed_heights {
            NSAnimationContext::runAnimationGroup(&block2::StackBlock::new(
                |_: std::ptr::NonNull<NSAnimationContext>| {
                    NSAnimationContext::currentContext().setDuration(0.);
                    table.noteHeightOfRowsWithIndexesChanged(&rows);
                },
            ));
            if let Some(row) = grown_footer(&previous, next) {
                reveal_bottom_edge(table, row);
            }
        }
        let refresh_all = previous.cell_height().is_some()
            || next.cell_height().is_some()
            || previous.check_style != next.check_style
            || previous.buttons() != next.buttons()
            || previous.leading_buttons != next.leading_buttons;
        refresh_visible(table, |i| {
            i < common && (refresh_all || previous.items()[i] != next.items()[i])
        });
        if previous.row_actions() != next.row_actions() || previous.hover_fill != next.hover_fill {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Held {
    pub id: u64,
    pub opened_by: Option<crate::Key>,
}

impl Target {
    pub(super) fn hover_fill(&self, rows: &crate::Rows, index: usize) -> Option<crate::Rgb> {
        let fill = rows.hover_fill.or_else(|| rows.row_actions()?.row_fill)?;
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
        if rows.hover_fill.is_some()
            && rows.row_actions().is_none()
            && !rows.items()[index].is_disclosure()
        {
            return;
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
            if rows.row_actions().is_none()
                && rows.hover_fill.is_none()
                && !rows.has_disclosures()
                && rows.hover_delay().is_none()
            {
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
            if rows.row_actions().is_none() || item.commands.is_none() {
                return (rows.hover_fill.is_some() || rows.hover_delay().is_some())
                    .then_some((item.id, None));
            }
            Some((item.id, action_at(table, row, location)))
        });
        let previous = self.ivars().hover.replace(next);
        if previous == next {
            return;
        }
        if let Some(delay) = self.ivars().rows.borrow().hover_delay() {
            let id = next.and_then(|(id, button)| button.is_none().then_some(id));
            tooltip::track(self.ivars().key, id, delay);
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
        if id.is_some() {
            tooltip::dismiss();
        }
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

pub(super) struct Command {
    owner: objc2::rc::Weak<Target>,
    row: u64,
    key: crate::Key,
    binding: Option<std::sync::Arc<[crate::RowCommand]>>,
}

impl Command {
    pub(super) fn new(owner: &Target, row: &crate::Item, key: crate::Key) -> Self {
        Self {
            owner: objc2::rc::Weak::new(owner),
            row: row.id,
            key,
            binding: row.cell_commands.clone(),
        }
    }

    pub(super) fn invoke(&self) -> bool {
        let Some(owner) = self.owner.load() else {
            return false;
        };
        if let Some(binding) = &self.binding {
            let rows = owner.ivars().rows.borrow();
            let same = rows
                .position(self.row)
                .and_then(|i| rows.items()[i].cell_commands.as_ref())
                .is_some_and(|now| std::sync::Arc::ptr_eq(now, binding));
            if !same {
                return false;
            }
        }
        super::send(super::Event::Input(
            owner.ivars().key,
            crate::Input::ContextMenu(self.row, self.key),
        ))
    }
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
            self.ivars().invoke();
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
            let target =
                CommandTarget::alloc(self.mtm()).set_ivars(Command::new(self, row, command.key));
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
                if let Some(ink) = rows.danger_ink(command.key) {
                    danger_title(&item, &command.label, ink);
                }
            }
        }
        Some(menu)
    }
}

fn danger_title(item: &NSMenuItem, label: &str, ink: crate::Rgb) {
    use objc2::AnyThread;
    use objc2_foundation::{NSMutableAttributedString, NSRange};
    let text = NSString::from_str(label);
    let title =
        NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &text);
    let range = NSRange::new(0, text.length());
    // SAFETY: The font and color use their declared AppKit types, and the
    // range covers the entire UTF-16 title.
    unsafe {
        title.addAttribute_value_range(NSFontAttributeName, &NSFont::menuFontOfSize(0.), range);
        title.addAttribute_value_range(NSForegroundColorAttributeName, &style::color(ink), range);
    }
    item.setAttributedTitle(Some(&title));
}

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_preview(&mut self) {
        let Some(preview) = self.ui.row_preview() else {
            if let Some((view, ..)) = self.preview.take() {
                view.removeFromSuperview();
            }
            return;
        };
        if self
            .preview
            .as_ref()
            .is_some_and(|(_, _, badge)| *badge != preview.badge)
        {
            if let Some((view, ..)) = self.preview.take() {
                view.removeFromSuperview();
            }
        }
        let (view, width, _) = self.preview.get_or_insert_with(|| {
            let mtm = self.window.mtm();
            let view = NSView::new(mtm);
            view.setAccessibilityIdentifier(Some(ns_string!("peel-row-preview")));
            view.setAccessibilityElement(false);
            view.setWantsLayer(true);
            let text = |value: &str, ink: Option<crate::Rgb>| {
                let label = NSTextField::labelWithString(&NSString::from_str(value), mtm);
                label.setAccessibilityElement(false);
                label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                if let Some(t) = self.theme {
                    label.setFont(Some(&style::font(t.secondary)));
                    if let Some(c) = ink.or(t.body.foreground) {
                        label.setTextColor(Some(&style::color(c)));
                    }
                }
                label.sizeToFit();
                label
            };
            let label = text(&preview.item.title(), None);
            let size = label.frame().size;
            let badge = preview.badge.map(|badge| {
                let accent = preview.accent.or(self.theme.map(|t| t.selection));
                let label = text(badge, accent);
                let width = label.frame().size.width;
                (label, width)
            });
            let extra = badge.as_ref().map_or(0., |(_, width)| width + 8.);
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
            let bounds = preview.bounds(size.width + extra);
            view.setFrameSize(NSSize::new(bounds.width, bounds.height));
            let text_width = (bounds.width - 24. - extra).max(0.);
            label.setFrame(NSRect::new(
                NSPoint::new(12., (bounds.height - size.height) * 0.5),
                NSSize::new(text_width, size.height),
            ));
            label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            view.addSubview(&label);
            if let Some((badge, width)) = badge {
                badge.setFrame(NSRect::new(
                    NSPoint::new(12. + text_width + 8., (bounds.height - size.height) * 0.5),
                    NSSize::new(width, size.height),
                ));
                badge.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                view.addSubview(&badge);
            }
            self.content.addSubview(&view);
            (view, size.width + extra, preview.badge)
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
    use super::{trailing_width, DOT, NOTE_GAP};

    #[test]
    fn a_status_dot_leaves_the_title_everything_but_its_own_width() {
        let red = crate::Rgb::from_hex(0x00ff_0000);
        let status = crate::Item::new(1, "A long thread title").status(red, "Waiting for approval");
        assert_eq!(trailing_width(&status, 300.), DOT + NOTE_GAP);
        let text = crate::Item::new(2, "A long thread title").trailing("Waiting for approval");
        assert_eq!(trailing_width(&text, 300.), 84.);
        assert_eq!(
            trailing_width(&status, 60.),
            20.,
            "too narrow for the dot, the note shows as text"
        );
    }
}
