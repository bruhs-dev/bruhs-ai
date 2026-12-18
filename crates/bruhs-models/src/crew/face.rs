//! How a bruh's face is drawn: the style the dot renderer takes, and the
//! expression each status gives it. Both apps draw from this, so they agree.

use crate::logic::dither::{BRUH_FACE_RGB, BRUH_MOUTH_RGB};
use crate::num::{ToFloatLossy, ToIntSaturating};

use super::{BruhLook, BruhStatus};

/// One full sweep of a working bruh's gaze, in milliseconds (never faster
/// than once per two seconds). The single source for sweep timing.
pub const SWEEP_PERIOD_MS: i64 = 2400;
/// Time between two drawn steps of a sweep: 12.5 frames a second, so a
/// sweep is 30 steps. Both apps draw a working face no more often.
pub const SWEEP_FRAME_MS: u64 = 80;
/// How far a working bruh's gaze swings to either side.
pub const SWEEP_LOOK_X: f32 = 0.6;

/// Face size in the rail, in px.
pub const RAIL_FACE_PX: f32 = 20.0;
/// Face size on a bruh's page, in px.
pub const PAGE_FACE_PX: f32 = 48.0;
/// Face size in the look editor, in px.
pub const EDITOR_FACE_PX: f32 = 96.0;
/// Face size of each state preview, in px.
pub const STATE_PREVIEW_PX: f32 = 32.0;
/// Stroke of the needs-you ring, in px.
pub const RING_STROKE_PX: f32 = 1.5;
/// Radius of the needs-you ring, as a share of the face box.
pub const RING_RADIUS: f32 = 0.48;

/// Whether the eyes are open holes or thin closed lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Eyes {
    #[default]
    Open,
    Closed,
}

/// How to draw one face: where it looks, its colours and its eyes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceStyle {
    /// -1 turns the head fully left, 1 fully right.
    pub look_x: f32,
    /// -1 tilts it up, 1 down.
    pub look_y: f32,
    pub face_rgb: u32,
    pub mouth_rgb: u32,
    pub eyes: Eyes,
}

impl Default for FaceStyle {
    fn default() -> Self {
        Self {
            look_x: 0.0,
            look_y: 0.0,
            face_rgb: BRUH_FACE_RGB,
            mouth_rgb: BRUH_MOUTH_RGB,
            eyes: Eyes::Open,
        }
    }
}

/// What to draw for a bruh right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FaceView {
    pub style: FaceStyle,
    /// A ring around the face, in this colour.
    pub ring_rgb: Option<u32>,
    /// Whether the face changes over time (so the surface should redraw).
    pub animates: bool,
}

/// Gaze of a working bruh at `now_ms`: a slow sine sweep, one per
/// [`SWEEP_PERIOD_MS`].
#[must_use]
pub fn sweep_look_x(now_ms: i64) -> f32 {
    let phase = now_ms.rem_euclid(SWEEP_PERIOD_MS).to_f32_lossy() / SWEEP_PERIOD_MS.to_f32_lossy();
    SWEEP_LOOK_X * (std::f32::consts::TAU * phase).sin()
}

/// A bruh as it looks, eyes open and still: for lists that say who a bruh
/// is rather than what it is doing.
#[must_use]
pub fn face_portrait(look: &BruhLook) -> FaceView {
    // A working face under reduced motion is the bare look.
    face_view(look, BruhStatus::Working, 0, true)
}

/// The face for a bruh with this look and status.
#[must_use]
pub fn face_view(
    look: &BruhLook,
    status: BruhStatus,
    now_ms: i64,
    reduced_motion: bool,
) -> FaceView {
    let own = FaceStyle {
        look_x: look.look.look_x(),
        face_rgb: look.face.rgb(),
        mouth_rgb: look.mouth.rgb(),
        ..FaceStyle::default()
    };
    match status {
        BruhStatus::Asleep => FaceView {
            style: FaceStyle {
                eyes: Eyes::Closed,
                ..own
            },
            ..FaceView::default()
        },
        BruhStatus::Working if reduced_motion => FaceView {
            style: own,
            ..FaceView::default()
        },
        BruhStatus::Working => FaceView {
            style: FaceStyle {
                look_x: sweep_look_x(now_ms),
                ..own
            },
            ring_rgb: None,
            animates: true,
        },
        BruhStatus::NeedsYou => FaceView {
            style: FaceStyle { look_x: 0.0, ..own },
            ring_rgb: Some(own.face_rgb),
            animates: false,
        },
        BruhStatus::Paused => FaceView {
            style: FaceStyle {
                look_x: 0.0,
                face_rgb: dim(own.face_rgb, 0.55),
                mouth_rgb: dim(own.mouth_rgb, 0.55),
                ..own
            },
            ..FaceView::default()
        },
        BruhStatus::Off => FaceView {
            style: FaceStyle {
                face_rgb: desaturate(own.face_rgb),
                mouth_rgb: desaturate(own.mouth_rgb),
                ..own
            },
            ..FaceView::default()
        },
    }
}

fn channels(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| f32::from(u8::try_from((rgb >> shift) & 0xff).unwrap_or(0)))
}

fn pack([r, g, b]: [f32; 3]) -> u32 {
    let byte = |c: f32| u32::from(c.round().to_u8_saturating());
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// `rgb` with each channel scaled by `factor`.
#[must_use]
pub fn dim(rgb: u32, factor: f32) -> u32 {
    pack(channels(rgb).map(|c| c * factor))
}

/// The grey of the same brightness (Rec. 601 luma).
#[must_use]
pub fn desaturate(rgb: u32) -> u32 {
    let [r, g, b] = channels(rgb);
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    pack([luma; 3])
}

#[cfg(test)]
mod tests;
