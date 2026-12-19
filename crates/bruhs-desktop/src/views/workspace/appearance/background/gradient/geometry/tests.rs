use super::*;
fn resolve(family: &str, prelude: &str) -> Projection {
    Shape::initial(family)
        .unwrap()
        .with_prelude(prelude)
        .unwrap()
        .resolve(200., 100., 1.)
}
#[test]
fn radial_extents_use_distances_from_the_authored_center() {
    for (keyword, rx, ry) in [
        ("closest-side", 50., 25.),
        ("farthest-side", 150., 75.),
        (
            "closest-corner",
            50. * std::f32::consts::SQRT_2,
            25. * std::f32::consts::SQRT_2,
        ),
        (
            "farthest-corner",
            150. * std::f32::consts::SQRT_2,
            75. * std::f32::consts::SQRT_2,
        ),
    ] {
        let p = resolve("radial-gradient", &format!("{keyword} at 25% 25%"));
        assert!((p.span() - rx).abs() < 0.001);
        assert!((p.at(50., 25. + ry) - rx).abs() < 0.001);
    }
    let circle = resolve("radial-gradient", "circle farthest-corner at left top");
    assert!((circle.span() - 200_f32.hypot(100.)).abs() < 0.001);
    let ellipse = resolve("radial-gradient", "40% 10px at right 20px bottom 10%");
    assert_eq!(ellipse.at(180., 90.), 0.);
    assert_eq!(ellipse.at(180., 100.), 80.);
    let slim = resolve("radial-gradient", "0px 10px at center");
    assert!(matches!(slim, Projection::Collapsed));
}

#[test]
fn conic_starts_at_twelve_and_rotates_clockwise() {
    let p = resolve("conic-gradient", "from -0.25turn at right 10px top 20px");
    for ((x, y), degrees) in [
        ((180., 20.), 0.),
        ((190., 10.), 90.),
        ((200., 20.), 180.),
        ((190., 30.), 270.),
    ] {
        assert!((p.at(x, y) - degrees).abs() < 0.001);
    }
}
