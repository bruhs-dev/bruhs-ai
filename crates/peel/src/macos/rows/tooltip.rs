use objc2_app_kit::NSView;
use objc2_foundation::NSString;

use super::super::{cells, send, Event, Host, Widget};
use crate::{App, Key};
use objc2::{rc::Retained, DefinedClass, MainThreadOnly};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::time::Duration;

pub(super) fn set(view: &NSView, rows: &crate::Rows, item: &crate::Item) {
    let tip = item
        .tooltip
        .as_deref()
        .map(NSString::from_str)
        .or_else(|| rows.tooltips().then(|| NSString::from_str(&item.title())));
    view.setToolTip(tip.as_deref());
}

pub(in crate::macos) enum Signal {
    Track(Key, u64, Duration),
    Show(u64),
    Dismiss,
}

pub(super) fn track(list: Key, row: Option<u64>, delay: Duration) {
    send(Event::RowTooltip(match row {
        Some(id) => Signal::Track(list, id, delay),
        None => Signal::Dismiss,
    }));
}

pub(in crate::macos) fn dismiss() {
    send(Event::RowTooltip(Signal::Dismiss));
}

#[derive(Default)]
pub(in crate::macos) struct State {
    generation: u64,
    target: Option<(Key, u64, NSRect)>,
    view: Option<Retained<NSView>>,
}

impl State {
    pub(in crate::macos) fn dismiss(&mut self) {
        self.target = None;
        if let Some(view) = self.view.take() {
            view.removeFromSuperview();
        }
    }
}

impl<M: App> Host<M> {
    fn tooltip_anchor(&self, list: Key, id: u64) -> Option<NSRect> {
        if self.covered.is_some() || self.ui.row_preview().is_some() {
            return None;
        }
        let control = self.mounted.get(list)?;
        let Widget::List(_, table) = &control.widget else {
            return None;
        };
        let state = control.target.ivars();
        if state.hover.get() != Some((id, None))
            || state.menu_open.get().is_some()
            || state.held.get().is_some()
        {
            return None;
        }
        let rows = state.rows.borrow();
        rows.hover_delay()?;
        let index = rows.position(id)?;
        if rows.disclosure_at(index).is_some() {
            return None;
        }
        let row = table.rectOfRow(isize::try_from(index).ok()?);
        let visible = table.visibleRect();
        if row.origin.y >= visible.origin.y + visible.size.height
            || row.origin.y + row.size.height <= visible.origin.y
        {
            return None;
        }
        Some(table.convertRect_toView(row, Some(&self.content)))
    }

    pub(in crate::macos) fn check_row_tooltip(&mut self) {
        if let Some((key, id, prior)) = self.tooltip.target {
            if self.tooltip_anchor(key, id) != Some(prior) {
                self.tooltip.dismiss();
            }
        }
    }

    pub(in crate::macos) fn row_tooltip(&mut self, signal: Signal) {
        match signal {
            Signal::Dismiss => self.tooltip.dismiss(),
            Signal::Track(key, id, delay) => {
                self.tooltip.dismiss();
                let Some(anchor) = self.tooltip_anchor(key, id) else {
                    return;
                };
                let Ok(deadline) = dispatch2::DispatchTime::try_from(delay) else {
                    return;
                };
                self.tooltip.generation = self.tooltip.generation.wrapping_add(1);
                let generation = self.tooltip.generation;
                self.tooltip.target = Some((key, id, anchor));
                if dispatch2::DispatchQueue::main()
                    .after(deadline, move || {
                        send(Event::RowTooltip(Signal::Show(generation)));
                    })
                    .is_err()
                {
                    self.tooltip.dismiss();
                }
            }
            Signal::Show(generation) => {
                if generation != self.tooltip.generation {
                    return;
                }
                self.check_row_tooltip();
                let Some((key, id, anchor)) = self.tooltip.target else {
                    return;
                };
                let Some(theme) = self.theme else { return };
                let Some(tip) = self.ui.model().row_tooltip(key, id) else {
                    return;
                };
                let window = self.content.bounds().size;
                let width = f64::from(tip.width).min(window.width - 16.);
                let height = f64::from(tip.height).min(window.height - 16.);
                if width <= 0. || height <= 0. {
                    return;
                }
                let right = anchor.origin.x + anchor.size.width + 6.;
                let x = if right + width <= window.width - 8. {
                    right
                } else {
                    anchor.origin.x - width - 6.
                };
                let y = anchor.origin.y + anchor.size.height - height;
                let frame = NSRect::new(
                    NSPoint::new(
                        x.clamp(8., window.width - width - 8.),
                        y.clamp(8., window.height - height - 8.),
                    ),
                    NSSize::new(width, height),
                );
                if let Some(view) = cells::tooltip(self.window.mtm(), tip, frame, theme) {
                    self.content.addSubview(&view);
                    self.tooltip.view = Some(view);
                }
            }
        }
    }
}
