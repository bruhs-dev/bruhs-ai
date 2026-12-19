use gpui::{Keystroke, Window};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Movement {
    By { x: f64, y: f64 },
    Center,
}

impl Movement {
    pub(super) fn from_key(key: &Keystroke) -> Option<Self> {
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.platform
            || key.modifiers.function
        {
            return None;
        }
        let step = if key.modifiers.shift { 40.0 } else { 10.0 };
        // AppKit's screen coordinates grow upward, unlike GPUI's content coordinates.
        match key.key.as_str() {
            "left" => Some(Self::By { x: -step, y: 0.0 }),
            "right" => Some(Self::By { x: step, y: 0.0 }),
            "up" => Some(Self::By { x: 0.0, y: step }),
            "down" => Some(Self::By { x: 0.0, y: -step }),
            "home" => Some(Self::Center),
            _ => None,
        }
    }
}

#[cfg(all(target_os = "macos", not(test)))]
pub(super) fn move_window(window: &Window, movement: Movement) -> Result<(), String> {
    let panel = super::native_panel(window)?;
    let screen = panel
        .screen()
        .ok_or("Meeting dock display is unavailable")?;
    let visible = screen.visibleFrame();
    let frame = panel.frame();
    let origin = match movement {
        Movement::By { x, y } => objc2_foundation::NSPoint::new(
            bounded_axis(
                frame.origin.x + x,
                visible.origin.x,
                visible.size.width,
                frame.size.width,
            ),
            bounded_axis(
                frame.origin.y + y,
                visible.origin.y,
                visible.size.height,
                frame.size.height,
            ),
        ),
        Movement::Center => objc2_foundation::NSPoint::new(
            visible.origin.x + (visible.size.width - frame.size.width).max(0.0) / 2.0,
            visible.origin.y + (visible.size.height - frame.size.height).max(0.0) / 2.0,
        ),
    };
    // Only our own panel moves, immediately and without activating another app.
    panel.setFrameOrigin(origin);
    Ok(())
}

#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn move_window(_window: &Window, _movement: Movement) -> Result<(), String> {
    Err("Keyboard dock movement requires macOS".into())
}

#[cfg(any(target_os = "macos", test))]
fn bounded_axis(value: f64, min: f64, available: f64, extent: f64) -> f64 {
    value.clamp(min, min + (available - extent).max(0.0))
}

#[cfg(test)]
mod tests;
