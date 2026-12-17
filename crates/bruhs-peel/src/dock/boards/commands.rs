use bruhs_models::whiteboard::{
    BoardAction, BoardError, BoardInput, BoardResult, BoardTool, Point, ShapeKind,
};
use peel::DrawEvent;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Effect {
    None,
    Commands,
    Image,
    Action(BoardAction),
}

pub(super) fn handle(
    input: &mut BoardInput,
    event: DrawEvent,
    width: f64,
    height: f64,
    now: i64,
) -> BoardResult<Effect> {
    let before = input.editor.camera;
    let result = match event {
        DrawEvent::Press {
            x, y, shift, pan, ..
        } => input.pointer_down(Point::new(x, y), shift, pan),
        DrawEvent::Drag { x, y } => input.pointer_move(Point::new(x, y)),
        DrawEvent::Release { x, y } => input.pointer_up(Point::new(x, y), now).map(|_| ()),
        DrawEvent::Cancel => {
            input.cancel();
            Ok(())
        }
        DrawEvent::Scroll { x, y, dx, dy, zoom } => {
            if ![x, y, dx, dy].into_iter().all(f64::is_finite) {
                return Err(BoardError::Invalid(
                    "The scroll position is invalid.".into(),
                ));
            }
            let camera = &mut input.editor.camera;
            if zoom {
                let scale = (camera.zoom * (-dy * 0.002).exp()).clamp(0.05, 8.);
                camera.zoom_at(Point::new(x, y), scale)
            } else {
                camera.x -= dx / camera.zoom;
                camera.y -= dy / camera.zoom;
                Ok(())
            }
        }
        DrawEvent::Key {
            key,
            primary,
            shift,
        } => {
            return keyboard(
                input,
                &key,
                primary,
                shift,
                Point::new(width / 2., height / 2.),
                now,
            )
        }
    };
    if !input.editor.camera.x.is_finite() || !input.editor.camera.y.is_finite() {
        input.editor.camera = before;
        input.cancel();
        return Err(BoardError::Invalid(
            "The camera position is invalid.".into(),
        ));
    }
    if let Err(error) = result {
        input.cancel();
        return Err(error);
    }
    Ok(Effect::None)
}

pub(super) fn shortcut(key: &str, shift: bool) -> Option<Effect> {
    use BoardAction::*;
    let action = match key {
        "k" => return Some(Effect::Commands),
        "z" if shift => Redo,
        "z" => Undo,
        "a" => SelectAll,
        "c" => Copy,
        "v" => Paste,
        "s" => Save,
        "g" if shift => Ungroup,
        "g" => Group,
        _ => return None,
    };
    Some(Effect::Action(action))
}

fn keyboard(
    input: &mut BoardInput,
    key: &str,
    primary: bool,
    shift: bool,
    center: Point,
    now: i64,
) -> BoardResult<Effect> {
    use BoardAction::*;
    if primary {
        return Ok(shortcut(key, shift).unwrap_or(Effect::None));
    }
    match key {
        "escape" => input.cancel(),
        "delete" | "backspace" => return Ok(Effect::Action(Delete)),
        "c" => return Ok(Effect::Action(ConnectNext)),
        "enter" => {
            if let Some(kind) = input.tool.kind() {
                if !center.finite() || center.x <= 0. || center.y <= 0. {
                    return Err(BoardError::Invalid(
                        "The board viewport is unavailable.".into(),
                    ));
                }
                let at = input
                    .editor
                    .camera
                    .world(Point::new(center.x - 90., center.y - 40.));
                input.editor.add_node(kind, at, String::new(), now)?;
                input.set_tool(BoardTool::Select);
            }
            return Ok(Effect::Action(EditText));
        }
        "tab" => {
            input.editor.focus_next(shift);
        }
        "left" | "right" | "up" | "down" => {
            let amount = if shift { 10. } else { 1. };
            let delta = match key {
                "left" => Point::new(-amount, 0.),
                "right" => Point::new(amount, 0.),
                "up" => Point::new(0., -amount),
                _ => Point::new(0., amount),
            };
            input.editor.nudge(delta, now)?;
        }
        _ => {
            if let Some(tool) = BoardTool::ALL.into_iter().find(|tool| tool.key() == key) {
                if tool == BoardTool::Image {
                    return Ok(Effect::Image);
                }
                input.set_tool(tool);
            } else if key.chars().count() == 1 && !key.contains(char::is_control) {
                let at = input.editor.camera.world(Point::new(240., 160.));
                input
                    .editor
                    .add_node(ShapeKind::Text, at, key.into(), now)?;
                return Ok(Effect::Action(EditText));
            }
        }
    }
    Ok(Effect::None)
}
