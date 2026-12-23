//! Desktop page zoom steps shared by the Mac and GPUI workspaces.
//! Below 67% the header would be shorter than the macOS window controls.
//! GPUI scales design lengths with `px` and AppKit scales the content view.

#[cfg(feature = "gpui")]
use gpui::{App, Pixels};
#[cfg(feature = "gpui")]
use std::cell::Cell;

#[cfg(feature = "gpui")]
thread_local! {
    // The window's page zoom. One per UI thread: gpui draws every window
    // on the main thread, and tests each run on their own.
    static ZOOM: Cell<f32> = const { Cell::new(DEFAULT) };
}

#[cfg(feature = "gpui")]
/// The page zoom now in effect (1.0 is 100%).
pub fn zoom() -> f32 {
    ZOOM.with(Cell::get)
}

#[cfg(feature = "gpui")]
/// A design length: CSS pixels, drawn at the page zoom. Use it for every
/// size the web writes in CSS (padding, gaps, text sizes, radii).
#[inline]
pub fn px(css: f32) -> Pixels {
    gpui::px(css * zoom())
}

#[cfg(feature = "gpui")]
/// A length in window points, which the zoom never scales: bounds, mouse
/// positions, scroll offsets, and window chrome (traffic lights, the window
/// border, resize edges).
#[inline]
pub fn window_px(points: f32) -> Pixels {
    gpui::px(points)
}

#[cfg(feature = "gpui")]
/// A measured length (window points) in CSS pixels, for comparing it with a
/// design length or a web breakpoint.
#[inline]
pub fn css_px(points: Pixels) -> f32 {
    f32::from(points) / zoom()
}

#[cfg(feature = "gpui")]
/// Draw the window's design lengths at `zoom`. Rem-based styles follow the
/// theme's font size, which this rescales. Non-finite and non-positive zooms
/// are ignored.
pub fn set_zoom(zoom: f32, cx: &mut App) {
    if !(zoom.is_finite() && zoom > 0.0) || (zoom - self::zoom()).abs() < f32::EPSILON {
        return;
    }
    let old = self::zoom();
    ZOOM.with(|cell| cell.set(zoom));
    // The rem size follows the theme's font size (see `Root`), so rem-based
    // styles scale too.
    if cx.has_global::<crate::theme::Theme>() {
        let theme = crate::theme::Theme::global_mut(cx);
        theme.font_size *= zoom / old;
    }
}

/// The zoom steps, smallest first.
pub const LEVELS: [f32; 12] = [
    0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];
/// 100%.
pub const DEFAULT: f32 = 1.0;
const EPSILON: f32 = 0.001;

/// The next step up from `current`, or the largest.
pub fn zoom_in(current: f32) -> f32 {
    LEVELS
        .into_iter()
        .find(|level| *level > current + EPSILON)
        .unwrap_or(LEVELS[LEVELS.len() - 1])
}

/// The next step down from `current`, or the smallest.
pub fn zoom_out(current: f32) -> f32 {
    LEVELS
        .into_iter()
        .rev()
        .find(|level| *level < current - EPSILON)
        .unwrap_or(LEVELS[0])
}

/// A saved zoom, or 100% when it is missing or outside the steps' range.
pub fn restore(saved: Option<f32>) -> f32 {
    saved
        .filter(|zoom| {
            zoom.is_finite()
                && *zoom >= LEVELS[0] - EPSILON
                && *zoom <= LEVELS[LEVELS.len() - 1] + EPSILON
        })
        .unwrap_or(DEFAULT)
}

/// Whether `zoom` is 100%, so it need not be saved.
pub fn is_default(zoom: f32) -> bool {
    (zoom - DEFAULT).abs() < EPSILON
}

/// The traffic lights' top, in window points, that keeps them centred in a
/// header `header_px` content points tall: 15pt at 100% for the 44pt header.
pub fn traffic_light_top(header_px: f32, zoom: f32) -> f32 {
    15.0 + header_px / 2.0 * (zoom - 1.0)
}

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "gpui"))]
mod length_tests;
