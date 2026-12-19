use super::*;
#[test]
fn neutral_scene_has_exact_mix_and_bound_arrows_follow_rotated_targets() {
    for count in [1000, 10000] {
        let mut board = benchmark_scene(count).unwrap();
        assert_eq!(board.shapes.len(), count);
        assert_eq!(
            board
                .shapes
                .values()
                .filter(|s| matches!(s.kind, ShapeKind::Rectangle))
                .count(),
            count / 2
        );
        let ShapeKind::Arrow { start, .. } = &board.shapes["arrow-00000"].kind else {
            panic!()
        };
        let before = endpoint(&board, start);
        board.shapes.get_mut("node-00000").unwrap().rect.x += 25.0;
        let ShapeKind::Arrow { start, .. } = &board.shapes["arrow-00000"].kind else {
            panic!()
        };
        assert_eq!(
            endpoint(&board, start),
            before.offset(Point::new(25.0, 0.0))
        );
        board.shapes.get_mut("node-00000").unwrap().rotation = std::f64::consts::FRAC_PI_2;
        board.validate().unwrap();
    }
}
#[test]
fn camera_zoom_preserves_pointer_anchor_and_inverse() {
    let mut camera = Camera::default();
    let p = Point::new(100.0, 200.0);
    let world = camera.world(p);
    camera.zoom_at(p, 2.0).unwrap();
    assert_eq!(camera.world(p), world);
    assert_eq!(camera.screen(world), p);
}
