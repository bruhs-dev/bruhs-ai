use super::*;
use bruhs_ui::zoom::{is_default, restore, zoom_in, zoom_out, DEFAULT};
use peel::{Shortcut, ShortcutKey};

const LESS: Key = "zoom-less";
const MORE: Key = "zoom-more";
const RESET: Key = "zoom-reset";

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

    pub(super) fn zoom_settings(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let current = self.zoom();
        let display = format!("{:.0}%", current * 100.);
        let step = |key, title, name, direction, enabled| {
            button(
                key,
                title,
                action(Event::Zoom(Change {
                    direction,
                    button: Some(key),
                })),
            )
            .enabled(enabled)
            .width(32)
            .height(32)
            .background(Rgb::from_hex(appearance::prose().palette.surface[2]))
            .corner_radius(7)
            .control_style(ControlStyle {
                text: if enabled { theme.body } else { theme.secondary },
                accessibility_label: Some(format!("{name}, currently {display}")),
                ..Default::default()
            })
        };
        let mut controls = vec![
            step(
                LESS,
                "−",
                "Zoom out",
                Direction::Out,
                zoom_out(current) < current,
            ),
            label("zoom-value", &display)
                .width(50)
                .height(20)
                .control_style(ControlStyle {
                    text: theme.body,
                    line_height: Some(20.),
                    centered: true,
                    ..Default::default()
                }),
            step(
                MORE,
                "+",
                "Zoom in",
                Direction::In,
                zoom_in(current) > current,
            ),
        ];
        if !is_default(current) {
            controls.push(step(
                RESET,
                "↺",
                "Reset zoom to 100%",
                Direction::Reset,
                true,
            ));
        }
        let heading = parts::title("zoom-label", "Zoom");
        let row_width = if is_default(current) { 128 } else { 166 };
        let choices = row(controls)
            .gap(6)
            .center_items()
            .height(32)
            .width(row_width);
        if width < 264. {
            column([heading, choices]).gap(4).height(60)
        } else {
            row([heading, choices]).center_items().gap(6).height(36)
        }
    }
}
