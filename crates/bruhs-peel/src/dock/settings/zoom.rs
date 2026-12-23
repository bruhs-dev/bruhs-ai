use super::*;
use bruhs_ui::zoom::{is_default, restore, zoom_in, zoom_out, DEFAULT};
use peel::{Shortcut, ShortcutKey};

const LESS: Key = "zoom-less";
const MORE: Key = "zoom-more";
const RESET: Key = "zoom-reset";
const STEP: u16 = 26;

#[derive(Clone, Copy)]
enum Direction {
    In,
    Out,
    Reset,
}

#[derive(Clone)]
pub(crate) struct Change {
    direction: Direction,
    button: Option<Key>,
}

impl Sidebar {
    pub(crate) fn zoom(&self) -> f32 {
        restore(self.layout.zoom)
    }

    fn zoom_active(&self) -> bool {
        matches!(self.dock.overlay, Overlay::Settings(_))
            && self.dock.settings.appearance_active()
            && self.dock.settings.palette.is_none()
    }

    pub(crate) fn settings_zoom_shortcut(&self, key: Shortcut) -> Option<Action> {
        if !self.zoom_active() {
            return None;
        }
        Self::zoom_shortcut(key)
    }

    pub(crate) fn zoom_shortcut(key: Shortcut) -> Option<Action> {
        if !key.primary || key.alt {
            return None;
        }
        let direction = match key.key {
            ShortcutKey::Character('=' | '+') => Direction::In,
            ShortcutKey::Character('-') if !key.shift => Direction::Out,
            ShortcutKey::Character('0') if !key.shift => Direction::Reset,
            _ => return None,
        };
        Some(action(Event::Zoom(Change {
            direction,
            button: None,
        })))
    }

    pub(super) fn zoom_key(&self) -> Key {
        if zoom_in(self.zoom()) > self.zoom() {
            MORE
        } else {
            LESS
        }
    }

    pub(super) fn reset_zoom(&mut self, cx: &mut Context<Action>) {
        self.change_zoom(
            Change {
                direction: Direction::Reset,
                button: None,
            },
            cx,
        );
    }

    pub(in crate::dock) fn change_zoom(&mut self, change: Change, cx: &mut Context<Action>) {
        if change.button.is_some() && !self.zoom_active() {
            return;
        }
        let current = self.zoom();
        let next = match change.direction {
            Direction::In => zoom_in(current),
            Direction::Out => zoom_out(current),
            Direction::Reset => DEFAULT,
        };
        if current == next {
            return;
        }
        let width = self.panel.bounds.width;
        let breakpoint = bruhs_models::logic::layout::SM_BREAKPOINT;
        if width >= breakpoint && width * f64::from(current) / f64::from(next) < breakpoint {
            self.compact_detail = true;
        }
        self.layout.zoom = Some(next);
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_zoom(next, cx);
        }
        self.schedule_checkpoint(cx, false);
        if let Some(key) = change.button {
            let keep = match change.direction {
                Direction::In => zoom_in(next) > next,
                Direction::Out => zoom_out(next) < next,
                Direction::Reset => false,
            };
            cx.focus(if keep { key } else { self.zoom_key() });
        }
    }

    pub(super) fn zoom_row(&self, s: &parts::Style) -> (View<Action>, u16) {
        use bruhs_ui::controls::ButtonStyle;
        use themes::contrast::{percent, reset, PERCENT};
        let current = self.zoom();
        let display = format!("{:.0}%", current * 100.);
        let change = |key, direction| {
            action(Event::Zoom(Change {
                direction,
                button: Some(key),
            }))
        };
        let step = |key, title, name, direction, enabled| {
            let press = (change(key, direction), enabled);
            let (button, _) = parts::small(key, title, press, ButtonStyle::Outline, s);
            button
                .accessibility(format!("{name}, currently {display}"))
                .width(STEP)
        };
        let less = zoom_out(current) < current;
        let more = zoom_in(current) > current;
        let control = row([
            step(LESS, "−", "Zoom out", Direction::Out, less),
            percent("zoom-value", &display, s),
            step(MORE, "+", "Zoom in", Direction::In, more),
        ])
        .gap(8)
        .center_items()
        .height(parts::SMALL);
        let undo = (!is_default(current)).then(|| {
            let press = change(RESET, Direction::Reset);
            reset(RESET, "Reset zoom to 100%", press, s)
        });
        parts::Setting::new(("zoom-label", "zoom-detail"), "Zoom", "")
            .reset(undo)
            .view(Some(control), (2 * (STEP + 8) + PERCENT, parts::SMALL), s)
    }
}
