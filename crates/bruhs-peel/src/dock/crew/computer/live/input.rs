use super::*;
use bruhs_models::local_tools::{
    to_viewport, to_viewport_clamped, wheel_input, KeyKind, MouseButton, MouseKind, MODIFIER_SHIFT,
};
use peel::DrawEvent;

pub(super) fn event(ev: DrawEvent) -> Option<Action> {
    if matches!(&ev, DrawEvent::Key{key,..} if key=="\u{f709}") {
        return None;
    }
    if matches!(ev, DrawEvent::Key { primary: true, .. } | DrawEvent::Cancel) {
        return None;
    }
    Some(msg(Message::Draw(ev)))
}

fn key_name(key: &str, shift: bool) -> Option<String> {
    let name = match key {
        "escape" => "Escape",
        "tab" => "Tab",
        "enter" => "Enter",
        "delete" => "Delete",
        "backspace" => "Backspace",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "home" => "Home",
        "end" => "End",
        k if k.chars().count() == 1 && !k.chars().any(char::is_control) => {
            return Some(if shift {
                k.to_uppercase()
            } else {
                k.to_owned()
            })
        }
        _ => return None,
    };
    Some(name.to_owned())
}

impl Live {
    pub(super) fn draw_input(&mut self, state: &ComputerState, event: DrawEvent) {
        let size = self.size.get();
        let viewport = state.viewport;
        let mouse = |kind, (x, y), clicks, modifiers| ComputerInput::Mouse {
            kind,
            x,
            y,
            button: MouseButton::Left,
            clicks,
            modifiers,
        };
        match event {
            DrawEvent::Press {
                x,
                y,
                clicks,
                shift,
                pan: false,
            } => {
                if let Some(point) = to_viewport(x, y, size, viewport) {
                    self.held = true;
                    self.send(
                        state,
                        mouse(
                            MouseKind::Down,
                            point,
                            u8::try_from(clicks.clamp(1, 3)).unwrap_or(1),
                            if shift { MODIFIER_SHIFT } else { 0 },
                        ),
                    );
                }
            }
            DrawEvent::Drag { x, y } if self.held => {
                if let Some(point) = to_viewport_clamped(x, y, size, viewport) {
                    self.send(state, mouse(MouseKind::Move, point, 0, 0));
                }
            }
            DrawEvent::Release { x, y } if self.held => {
                self.held = false;
                if let Some(point) = to_viewport_clamped(x, y, size, viewport) {
                    self.send(state, mouse(MouseKind::Up, point, 1, 0));
                }
            }
            DrawEvent::Scroll {
                x,
                y,
                dx,
                dy,
                zoom: false,
            } => {
                if let Some(scroll) = wheel_input(None, x, y, size, (-dx, -dy), viewport) {
                    self.send(state, scroll);
                }
            }
            DrawEvent::Key {
                key,
                primary: false,
                shift,
            } => {
                if let Some(key) = key_name(&key, shift) {
                    for kind in [KeyKind::Down, KeyKind::Up] {
                        self.send(
                            state,
                            ComputerInput::Key {
                                key: key.clone(),
                                code: String::new(),
                                kind,
                                modifiers: if shift { MODIFIER_SHIFT } else { 0 },
                            },
                        );
                    }
                }
            }
            _ => {}
        }
    }
}
