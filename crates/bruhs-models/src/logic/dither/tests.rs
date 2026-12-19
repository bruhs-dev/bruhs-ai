use super::*;

fn nearest(dots: &[Dot], x: f32, y: f32) -> Dot {
    *dots
        .iter()
        .min_by(|a, b| {
            let da = (a.x - x).hypot(a.y - y);
            let db = (b.x - x).hypot(b.y - y);
            da.total_cmp(&db)
        })
        .expect("a Bruh has dots")
}

#[test]
fn the_sphere_is_lit_from_the_upper_left_and_keeps_its_shadow_side() {
    assert!(shade(-0.3, -0.4).unwrap() > shade(0.5, 0.5).unwrap());
    assert!(shade(0.9, 0.3).unwrap() > 0.1);
    assert_eq!(shade(0.8, 0.8), None);
}

#[test]
fn the_grid_scales_with_the_face() {
    assert!((pitch_for(150.0) - 10.0).abs() < 1e-4);
    assert!((pitch_for(40.0) - 40.0 / 9.0).abs() < 1e-4);
}

#[test]
fn a_bruh_is_round_symmetric_and_lit_with_eye_holes_and_a_one_row_mouth() {
    let size = 360.0;
    let dots = bruh_dots(size);
    let (c, r) = (size / 2.0, size * 0.42);
    assert!(dots.iter().all(|d| (d.x - c).hypot(d.y - c) <= r + 1e-3));
    let left = dots.iter().filter(|d| d.x < c - 1.0).count();
    let right = dots.iter().filter(|d| d.x > c + 1.0).count();
    assert!(left.abs_diff(right) <= 2, "left {left} vs right {right}");
    assert!(
        nearest(&dots, c - 0.4 * r, c - 0.5 * r).radius
            > nearest(&dots, c + 0.5 * r, c + 0.6 * r).radius
    );
    // Eye slits: one row, mirror images (every face dot has a twin).
    let eye_y = c + EYE_Y * r;
    let in_slit = |d: &&Dot, side: f32| {
        (d.y - eye_y).abs() < 1e-3 && (d.x - (c + side * EYE_X * r)).abs() <= EYE_RX * r
    };
    assert!(!dots.iter().any(|d| in_slit(&d, -1.0) || in_slit(&d, 1.0)));
    let mouth_y = c + MOUTH.1 * r;
    let face: Vec<&Dot> = dots
        .iter()
        .filter(|d| d.kind == DotKind::Face && (d.y - mouth_y).abs() > 1e-3)
        .collect();
    assert!(face.iter().all(|d| face
        .iter()
        .any(|t| (t.x - (2.0 * c - d.x)).abs() < 0.01 && (t.y - d.y).abs() < 0.01)));
    let mouth: Vec<&Dot> = dots.iter().filter(|d| d.kind == DotKind::Mouth).collect();
    assert!(mouth.len() >= 6);
    assert!(mouth.iter().all(|d| (d.y - mouth[0].y).abs() < 1e-3));
    assert!(bruh_dots(0.0).is_empty());
}

#[test]
fn the_eye_and_mouth_lines_land_exactly_where_the_logo_has_them() {
    for size in [48.0, 96.0, 180.0, 360.0, 720.0] {
        let (c, r) = (size / 2.0, size * 0.42);
        let grid = grid_for(r);
        assert!(grid.pitch <= pitch_for(r) + 1e-4, "{size}: never coarser");
        let dots = bruh_dots(size);
        let on_row = |y: f32| dots.iter().any(|d| (d.y - y).abs() < 1e-3);
        assert!(on_row(c + EYE_Y * r), "{size}: a row on the eye line");
        assert!(on_row(c + MOUTH.1 * r), "{size}: a row on the mouth line");
        let mouth: Vec<&Dot> = dots.iter().filter(|d| d.kind == DotKind::Mouth).collect();
        assert!(!mouth.is_empty(), "{size}: a mouth");
        assert!(
            mouth.iter().all(|d| (d.y - (c + MOUTH.1 * r)).abs() < 1e-3),
            "{size}: red off the mouth line"
        );
    }
}

#[test]
fn mouth_dots_blend_from_face_yellow_to_mouth_red() {
    let dot = |mix: f32| Dot {
        x: 0.0,
        y: 0.0,
        radius: 1.0,
        kind: DotKind::Face,
        mix,
    };
    assert_eq!(dot(0.0).rgb(), BRUH_FACE_RGB);
    assert_eq!(dot(1.0).rgb(), BRUH_MOUTH_RGB);
    let half = dot(0.5).rgb();
    assert!(half != BRUH_FACE_RGB && half != BRUH_MOUTH_RGB);
    assert_eq!(dot(0.49).rgb(), half);
}

#[test]
fn turning_moves_the_features_toward_the_turn() {
    let size = 180.0;
    let at = |x: f32| {
        bruh_dots_styled(
            size,
            &FaceStyle {
                look_x: x,
                ..Default::default()
            },
        )
    };
    let mouth_x = |dots: &[Dot]| {
        let m: Vec<_> = dots.iter().filter(|d| d.kind == DotKind::Mouth).collect();
        m.iter().map(|d| d.x).sum::<f32>() / m.len().to_f32_lossy()
    };
    let (left, front, right) = (at(-0.6), at(0.0), at(0.6));
    assert!(mouth_x(&right) > mouth_x(&front) + 1.0);
    assert!(mouth_x(&left) < mouth_x(&front) - 1.0);
    assert_eq!(bruh_dots(size), front);
}

#[test]
fn closed_eyes_draw_a_thin_line_instead_of_a_hole() {
    let size = 180.0;
    let (c, r) = (size / 2.0, size * 0.42);
    let closed = FaceStyle {
        eyes: Eyes::Closed,
        ..Default::default()
    };
    let open = bruh_dots(size);
    let shut = bruh_dots_styled(size, &closed);
    assert!(shut.len() > open.len());
    let pitch = grid_for(r).pitch;
    let eye_y = c + EYE_Y * r;
    let slit: Vec<&Dot> = shut
        .iter()
        .filter(|d| {
            (d.y - eye_y).abs() < 1e-3
                && [-1.0, 1.0]
                    .iter()
                    .any(|s| (d.x - (c + s * EYE_X * r)).abs() <= EYE_RX * r)
        })
        .collect();
    assert!(!slit.is_empty());
    assert!(slit
        .iter()
        .all(|d| d.radius <= CLOSED_EYE_SCALE * pitch / 2.0 * 0.92 + 1e-3));
}

#[test]
fn styled_colours_blend_face_to_mouth() {
    let style = FaceStyle {
        face_rgb: 0x0087_be52,
        mouth_rgb: 0x00fc_4141,
        ..Default::default()
    };
    let dot = |mix: f32| Dot {
        x: 0.0,
        y: 0.0,
        radius: 1.0,
        kind: DotKind::Face,
        mix,
    };
    assert_eq!(dot(0.0).rgb_in(&style), 0x0087_be52);
    assert_eq!(dot(1.0).rgb_in(&style), 0x00fc_4141);
    assert_eq!(dot(0.5).rgb(), dot(0.5).rgb_in(&FaceStyle::default()));
}

#[test]
fn look_is_clamped() {
    let at = |x: f32| {
        bruh_dots_styled(
            120.0,
            &FaceStyle {
                look_x: x,
                ..Default::default()
            },
        )
    };
    assert_eq!(at(5.0), at(1.0));
    assert_eq!(at(-5.0), at(-1.0));
}

#[test]
fn the_meter_fills_from_the_bottom_on_a_square_root_scale() {
    let lit: Vec<u8> = [0.0, 0.05, 0.25, 0.6, 1.0, 2.0, f32::NAN, -1.0]
        .map(meter_dots)
        .to_vec();
    assert_eq!(lit, [0, 1, 2, 3, 4, 4, 0, 0]);
    assert_eq!(meter_column(0.25), [false, false, true, true]);
    assert_eq!(meter_column(0.0), [false; 4]);
}
