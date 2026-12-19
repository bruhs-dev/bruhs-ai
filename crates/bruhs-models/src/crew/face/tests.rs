use super::*;
use crate::crew::{BruhColor, Look};

#[test]
fn working_sweeps_at_most_once_per_two_seconds() {
    const { assert!(SWEEP_PERIOD_MS >= 2000) };
    assert!(sweep_look_x(0).abs() < 1e-6);
    assert!((sweep_look_x(600) - 0.6).abs() < 1e-4);
    assert!((sweep_look_x(1800) + 0.6).abs() < 1e-4);
}

#[test]
fn each_status_has_its_expression() {
    let look = BruhLook {
        look: Look::Right,
        ..BruhLook::default()
    };
    let now = 600;
    let view = |status, reduced| face_view(&look, status, now, reduced);

    let asleep = view(BruhStatus::Asleep, false);
    assert_eq!(asleep.style.eyes, Eyes::Closed);
    assert!(!asleep.animates);
    assert_eq!(asleep.style.look_x, look.look.look_x());

    let working = view(BruhStatus::Working, false);
    assert!(working.animates);
    assert_eq!(working.style.look_x, sweep_look_x(now));
    assert_eq!(working.style.eyes, Eyes::Open);

    let still = view(BruhStatus::Working, true);
    assert!(!still.animates);
    assert_eq!(still.style.look_x, look.look.look_x());

    let needs = view(BruhStatus::NeedsYou, false);
    assert_eq!(needs.style.look_x, 0.0);
    assert_eq!(needs.style.eyes, Eyes::Open);
    assert_eq!(needs.ring_rgb, Some(BruhColor::Bruh.rgb()));
    assert!(!needs.animates);

    let paused = view(BruhStatus::Paused, false);
    assert_eq!(paused.style.look_x, 0.0);
    let (full, dark) = (
        channels(BruhColor::Bruh.rgb()),
        channels(paused.style.face_rgb),
    );
    assert!(full.iter().zip(dark).all(|(f, d)| d < *f));

    let off = view(BruhStatus::Off, false).style;
    for rgb in [off.face_rgb, off.mouth_rgb] {
        let [r, g, b] = channels(rgb);
        assert!(r == g && g == b);
    }
}

#[test]
fn dim_and_desaturate_keep_the_extremes() {
    assert_eq!(dim(0x00ff_ffff, 0.0), 0);
    assert_eq!(dim(0x00ff_ffff, 1.0), 0x00ff_ffff);
    assert_eq!(desaturate(0x00ff_ffff), 0x00ff_ffff);
    assert_eq!(desaturate(0), 0);
}
