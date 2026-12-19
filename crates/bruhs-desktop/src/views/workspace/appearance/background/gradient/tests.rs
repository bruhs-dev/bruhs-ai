use super::*;

#[test]
fn hard_stops_repeat_and_scale_in_css_pixels() {
    let g =
        Gradient::parse("repeating-linear-gradient(to right, red 0 2px, blue 2px 4px)").unwrap();
    let tile = g.raster(16., 10., 2., 1.);
    let pixels = tile.pixels().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(tile.dimensions(), (16, 1));
    for (i, p) in pixels.iter().enumerate() {
        assert_eq!(
            *p,
            if i % 8 < 4 {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            }
        );
    }
}

#[test]
fn transparency_unspecified_stops_and_corner_direction() {
    let g =
        Gradient::parse("linear-gradient(to top right, transparent, rgb(255 0 0 / 100%), white)")
            .unwrap();
    assert_eq!(g.resolved(100., 1.)[1].0, 50.);
    let Projection::Linear { dx: x, dy: y, .. } = g.shape.resolve(400., 100., 1.) else {
        panic!("linear gradient")
    };
    assert!((x / -y - 0.25).abs() < 0.00001);
    let fade = Gradient::parse("linear-gradient(.25turn, transparent, red)").unwrap();
    let pixel = fade.raster(1., 1., 1., 1.).get_pixel(0, 0).0;
    assert_eq!(pixel, [0, 0, 255, 128]);
}
#[test]
fn angular_stop_positions_keep_negative_and_multi_turn_angles() {
    let g =
        Gradient::parse("repeating-conic-gradient(from 15deg, #fff -50grad, red, blue 1.25turn)")
            .unwrap();
    let stops = g.resolved(360., 2.);
    assert_eq!([stops[0].0, stops[1].0, stops[2].0], [-45., 202.5, 450.]);
    for invalid in [
        "conic-gradient(red 4px, blue)",
        "radial-gradient(red 75deg, blue)",
        "radial-gradient(circle 50%, red, blue)",
        "radial-gradient(ellipse -3px 1%, red, blue)",
        "radial-gradient(ellipse circle, red, blue)",
        "conic-gradient(at right 3px right 2px, red, blue)",
    ] {
        assert!(Gradient::parse(invalid).is_none(), "{invalid}");
    }
}
#[test]
fn collapsed_radial_period_preserves_color_coverage() {
    for (source, expected) in [
        (
            "radial-gradient(0px 10px, red 10px, blue 35px)",
            [255, 0, 0, 255],
        ),
        (
            "repeating-radial-gradient(circle 0px, red 0% 10%, blue 10% 100%)",
            [230, 0, 26, 255],
        ),
        (
            "repeating-radial-gradient(10px 0px, transparent, red, blue)",
            [64, 0, 128, 191],
        ),
    ] {
        let tile = Gradient::parse(source).unwrap().raster(200., 100., 1., 2.);
        assert_eq!(tile.dimensions(), (1, 1));
        for (&actual, &want) in tile.get_pixel(0, 0).0.iter().zip(expected.iter()) {
            assert!(actual.abs_diff(want) <= 1);
        }
    }
}
