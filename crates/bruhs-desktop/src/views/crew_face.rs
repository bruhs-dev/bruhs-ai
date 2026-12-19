//! A bruh's face on desktop: the dithered Bruh drawn for its look and status.
//! A working bruh sweeps its gaze, unless the system asks for reduced motion.
//!
//! The sweep steps on one app-wide clock at about 12 frames a second
//! ([`FACE_STEP_MS`]). A working face that is painted inside the visible
//! part of its window asks the clock for its next step; the clock notifies
//! only the views that asked, and only when the step changes. A face scrolled
//! out of view, folded away or on a hidden page asks for nothing, so it
//! costs nothing until it shows again.

use std::time::{Duration, Instant};

use bruhs_models::crew::{
    face_portrait, face_view, BruhLook, BruhStatus, FaceView, SWEEP_FRAME_MS, SWEEP_PERIOD_MS,
};
use bruhs_models::num::{ToFloatLossy, ToIntSaturating};
use gpui::prelude::*;
use gpui::{canvas, div, AnyElement, App, EntityId, Global, SharedString};

use super::braille::braille_face;

/// One step of the sweep: 80 ms, so 12.5 frames a second.
pub(crate) const FACE_STEP_MS: u64 = SWEEP_FRAME_MS;
/// Steps in one sweep.
const SWEEP_STEPS: u64 = SWEEP_PERIOD_MS.unsigned_abs() / FACE_STEP_MS;

/// The face at `progress` (0 to 1) through one sweep.
pub(crate) fn face_at(
    look: &BruhLook,
    status: BruhStatus,
    progress: f32,
    reduced: bool,
) -> FaceView {
    let now_ms = (progress * SWEEP_PERIOD_MS.to_f32_lossy())
        .round()
        .to_i64_saturating();
    face_view(look, status, now_ms, reduced)
}

/// The step `elapsed` falls on, 0 to `SWEEP_STEPS - 1`.
fn step_at(elapsed: Duration) -> u64 {
    let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    (millis / FACE_STEP_MS) % SWEEP_STEPS.max(1)
}

/// How far through the sweep `step` is, 0 to 1.
fn progress_of(step: u64) -> f32 {
    step.to_f32_lossy() / SWEEP_STEPS.max(1).to_f32_lossy()
}

/// The sweep's clock: when it started, the step last drawn, and the views
/// that painted a visible working face since then.
struct FaceClock {
    started: Instant,
    step: u64,
    waiting: Vec<EntityId>,
    ticking: bool,
}

impl Global for FaceClock {}

impl FaceClock {
    /// The step now, on the executor's clock (which tests can move).
    fn step_now(cx: &App) -> u64 {
        cx.try_global::<FaceClock>()
            .map_or(0, |clock| clock.step_at_now(cx))
    }

    fn step_at_now(&self, cx: &App) -> u64 {
        step_at(
            cx.background_executor()
                .now()
                .saturating_duration_since(self.started),
        )
    }

    /// `view` painted a visible working face: redraw it at the next step.
    fn wake(view: EntityId, cx: &mut App) {
        if cx.try_global::<FaceClock>().is_none() {
            let started = cx.background_executor().now();
            cx.set_global(FaceClock {
                started,
                step: 0,
                waiting: Vec::new(),
                ticking: false,
            });
        }
        let clock = cx.global_mut::<FaceClock>();
        if !clock.waiting.contains(&view) {
            clock.waiting.push(view);
        }
        if clock.ticking {
            return;
        }
        clock.ticking = true;
        cx.spawn(async move |cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(FACE_STEP_MS))
                .await;
            let go_on = cx.update(|cx| {
                let step = FaceClock::step_now(cx);
                let clock = cx.global_mut::<FaceClock>();
                if step == clock.step {
                    return true;
                }
                clock.step = step;
                let views = std::mem::take(&mut clock.waiting);
                if views.is_empty() {
                    // Nothing visible sweeps: stop until a face asks again.
                    clock.ticking = false;
                    return false;
                }
                for view in views {
                    cx.notify(view);
                }
                true
            });
            if !go_on {
                break;
            }
        })
        .detach();
    }
}

/// Whether the clock is running, for tests.
#[cfg(test)]
pub(crate) fn sweep_ticking(cx: &App) -> bool {
    cx.try_global::<FaceClock>()
        .is_some_and(|clock| clock.ticking)
}

/// A bruh's face as it looks ([`face_portrait`]). `key` names it as in
/// [`bruh_face`].
pub fn bruh_portrait(key: &str, size_px: f32, look: &BruhLook) -> AnyElement {
    let selector = format!("desktop-bruh-face-{key}");
    div()
        .debug_selector(move || selector)
        .flex_none()
        .child(braille_face(size_px, &face_portrait(look)))
        .into_any_element()
}

/// A bruh's face `size_px` square. `key` names it for selectors; it must be
/// unique among faces on screen.
pub fn bruh_face(
    key: SharedString,
    size_px: f32,
    look: BruhLook,
    status: BruhStatus,
    cx: &App,
) -> AnyElement {
    let reduced = crate::motion::reduce_motion(cx);
    let face_key = key.clone();
    let still = face_at(&look, status, 0.0, reduced);
    let face = div()
        .debug_selector(move || format!("desktop-bruh-face-{face_key}"))
        .flex_none();
    if !still.animates {
        return face.child(braille_face(size_px, &still)).into_any_element();
    }
    let now = face_at(&look, status, progress_of(FaceClock::step_now(cx)), false);
    face.child(
        div()
            .debug_selector(move || format!("desktop-bruh-face-sweep-{key}"))
            .relative()
            .flex_none()
            .child(braille_face(size_px, &now))
            .child(
                canvas(
                    |bounds, window, cx| {
                        // Only a face inside the visible part of the window
                        // asks for its next step.
                        if window.content_mask().bounds.intersects(&bounds) {
                            FaceClock::wake(window.current_view(), cx);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            ),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests;
