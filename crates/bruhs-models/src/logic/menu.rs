//! Floating menu rules shared by web and desktop: where a menu opens beside
//! the button that opened it, and how the arrow keys move through its items.

/// Gap between a menu and the button that opened it.
pub const MENU_GAP_PX: f64 = 4.0;
/// Room kept between a menu and the window edges.
pub const MENU_WINDOW_MARGIN_PX: f64 = 8.0;

/// A box in window coordinates: CSS pixels on web, GPUI pixels on desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Top-left corner of a `menu_width` × `menu_height` menu opened from
/// `trigger` in a `viewport_width` × `viewport_height` window: under the
/// trigger's left edge, above it when the window has no room below, and
/// clamped into the window margins.
pub fn menu_origin(
    trigger: MenuRect,
    (menu_width, menu_height): (f64, f64),
    (viewport_width, viewport_height): (f64, f64),
) -> (f64, f64) {
    let margin = MENU_WINDOW_MARGIN_PX;
    let max_top = (viewport_height - margin - menu_height).max(margin);
    let below = trigger.top + trigger.height + MENU_GAP_PX;
    let above = trigger.top - MENU_GAP_PX - menu_height;
    let top = if below <= max_top {
        below
    } else if above >= margin {
        above
    } else {
        max_top
    };
    let max_left = (viewport_width - margin - menu_width).max(margin);
    (trigger.left.max(margin).min(max_left), top)
}

/// Item to focus after `key` in a menu of `count` items, from the focused
/// item `current`: Down and Up wrap, Home and End jump. `None` for other keys
/// and for an empty menu. Takes web key names (`ArrowDown`) and GPUI key
/// names (`down`).
pub fn menu_step(current: Option<usize>, count: usize, key: &str) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "down" | "ArrowDown" => {
            Some(current.map_or(0, |index| if index >= last { 0 } else { index + 1 }))
        }
        "up" | "ArrowUp" => Some(current.map_or(last, |index| {
            if index == 0 || index > last {
                last
            } else {
                index - 1
            }
        })),
        "home" | "Home" => Some(0),
        "end" | "End" => Some(last),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
