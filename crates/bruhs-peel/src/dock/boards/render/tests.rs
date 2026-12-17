use super::*;
use board::{Asset, BoardDocument, BoardEditor, BoardTool, Endpoint};

fn scene(shapes: impl IntoIterator<Item = Shape>) -> BoardDocument {
    let mut doc = BoardDocument::empty(
        "00000000-0000-0000-0000-000000000001".into(),
        "/synthetic".into(),
        "Board".into(),
        0,
    );
    for shape in shapes {
        doc.shapes.insert(shape.id.clone(), shape);
    }
    doc
}

fn render(input: &BoardInput) -> Drawing {
    Projection::default().drawing(input, &BTreeMap::new(), 320., 200.)
}

#[test]
fn drag_preview_repositions_bound_arrow_and_selection_without_committing() {
    let doc = board::benchmark_scene(4).unwrap();
    let mut input = BoardInput::new(BoardEditor::new(doc).unwrap());
    input.editor.selection.insert("node-00000".into());
    input.editor.start_move();
    input.editor.preview_move(Point::new(12., 16.)).unwrap();
    let frame = render(&input);
    assert_eq!(frame.background, [249, 250, 251, 255]);
    let DrawItem::Path { points, .. } = &frame.items[0] else {
        panic!()
    };
    assert_eq!(points[0], (12., 16.));
    let DrawItem::Text {
        bounds,
        centered,
        text,
        ..
    } = &frame.items[1]
    else {
        panic!()
    };
    assert!(centered);
    assert_eq!(text, "N0");
    assert_eq!(bounds.x + bounds.width / 2., 72.);
    assert_eq!(bounds.y + bounds.height / 2., 48.);
    let DrawItem::Path {
        points,
        closed: false,
        ..
    } = &frame.items[5]
    else {
        panic!()
    };
    assert_eq!(points, &[(132., 48.), (180., 32.)]);
    let DrawItem::Path {
        points,
        fill: Some(_),
        stroke: None,
        ..
    } = &frame.items[6]
    else {
        panic!()
    };
    assert_eq!(points[0], (180., 32.));
    assert_eq!(points.len(), 3);
    let DrawItem::Path {
        points,
        fill: None,
        stroke: Some((_, width)),
        ..
    } = &frame.items[7]
    else {
        panic!()
    };
    assert_eq!(*width, 1.);
    assert_eq!(points[0], (12., 16.));
    assert_eq!(input.editor.document().revision, 0);
    assert_eq!(input.editor.document().shapes["node-00000"].rect.x, 0.);
    input.cancel();
    let DrawItem::Path { points, .. } = &render(&input).items[0] else {
        panic!()
    };
    assert_eq!(points[0], (0., 0.));
}

#[test]
fn viewport_culls_offscreen_shapes_but_includes_drafts_and_marquee() {
    let mut input =
        BoardInput::new(BoardEditor::new(board::benchmark_scene(1000).unwrap()).unwrap());
    input.editor.camera = board::Camera {
        x: -1000.,
        y: -2000.,
        zoom: 2.,
    };
    assert!(render(&input).items.is_empty());
    input.set_tool(BoardTool::Ellipse);
    input.snapping = false;
    input
        .pointer_down(Point::new(10., 10.), false, false)
        .unwrap();
    input.pointer_move(Point::new(110., 70.)).unwrap();
    let frame = render(&input);
    let [DrawItem::Path {
        closed: true,
        points,
        stroke: Some((_, width)),
        fill: Some(_),
    }] = &*frame.items
    else {
        panic!()
    };
    assert_eq!(*width, 4.);
    assert!((16..=1024).contains(&points.len()));
    assert_eq!(points[0], (110., 40.));
    assert_eq!(points[points.len() / 2], (10., 40.));
    input.set_tool(BoardTool::Select);
    input
        .pointer_down(Point::new(110., 70.), false, false)
        .unwrap();
    input.pointer_move(Point::new(10., 10.)).unwrap();
    let frame = render(&input);
    let [DrawItem::Path {
        closed: true,
        points,
        stroke: Some((_, width)),
        fill: Some(color),
    }] = &*frame.items
    else {
        panic!()
    };
    assert_eq!(*width, 1.);
    assert_eq!(color[3], 32);
    assert_eq!(points, &[(10., 10.), (110., 10.), (110., 70.), (10., 70.)]);
}

#[test]
fn huge_dashed_arrow_keeps_original_phase_and_limits_work_to_viewport() {
    let mut arrow = Shape::node(
        "edge".into(),
        ShapeKind::Arrow {
            start: Endpoint::free(Point::new(-1_000_000_003., 16.)),
            end: Endpoint::free(Point::new(1_000_000_000., 16.)),
        },
        Rect::default(),
        1,
        String::new(),
    );
    arrow.style.dashed = true;
    let input = BoardInput::new(BoardEditor::new(scene([arrow])).unwrap());
    let frame = render(&input);
    assert!(frame.items.len() < 40);
    let DrawItem::Path {
        points,
        closed: false,
        ..
    } = &frame.items[1]
    else {
        panic!()
    };
    assert_eq!(points, &[(7., 16.), (13., 16.)]);
}

#[test]
fn frames_ink_rotated_images_and_multiline_text_paint_in_order() {
    let bounds = Rect::new(30., 30., 100., 48.);
    let mut image = Shape::node(
        "image".into(),
        ShapeKind::Image {
            asset_id: "local".into(),
        },
        bounds,
        2,
        String::new(),
    );
    image.rotation = std::f64::consts::FRAC_PI_2;
    let frame = Shape::node(
        "frame".into(),
        ShapeKind::Frame,
        bounds,
        0,
        "Line 1\nLine 2".into(),
    );
    let ink = Shape::node(
        "path".into(),
        ShapeKind::Freehand {
            points: vec![Point::new(10., 12.), Point::new(21., 42.)],
        },
        bounds,
        1,
        String::new(),
    );
    let group = Shape::node("group".into(), ShapeKind::Group, bounds, 3, String::new());
    let mut doc = scene([image, frame, ink, group]);
    doc.assets.insert(
        "local".into(),
        Asset {
            id: "local".into(),
            mime: "image/png".into(),
            bytes: 3,
            width: 1,
            height: 1,
            sha256: "a".repeat(64),
        },
    );
    let input = BoardInput::new(BoardEditor::new(doc).unwrap());
    let images = BTreeMap::from([("local".to_owned(), Arc::<[u8]>::from([1, 2, 3]))]);
    let result = Projection::default().drawing(&input, &images, 320., 200.);
    let [DrawItem::Path {
        closed: true,
        fill: None,
        ..
    }, DrawItem::Text {
        bounds: first,
        centered: false,
        text,
        ..
    }, DrawItem::Text {
        bounds: second,
        centered: false,
        ..
    }, DrawItem::Path {
        points,
        closed: false,
        fill: None,
        ..
    }, DrawItem::Image {
        bounds,
        rotation,
        bytes,
    }] = &*result.items
    else {
        panic!()
    };
    assert_eq!(text, "Line 1");
    assert_eq!(first.x, 30.);
    assert!((second.y - first.y - 18. * 1.35).abs() < 1e-8);
    assert_eq!(points, &[(10., 12.), (21., 42.)]);
    assert!(Arc::ptr_eq(bytes, &images["local"]));
    assert_eq!(*rotation, std::f64::consts::FRAC_PI_2);
    assert_eq!(
        (bounds.x, bounds.y, bounds.width, bounds.height),
        (30., 30., 100., 48.)
    );
    assert_eq!(render(&input).items.len(), 4);
}

#[test]
fn rotated_note_and_its_lines_share_the_preview_transform() {
    let mut note = Shape::node(
        "note".into(),
        ShapeKind::Note,
        Rect::new(40., 30., 60., 20.),
        0,
        "A\nB".into(),
    );
    note.rotation = std::f64::consts::FRAC_PI_2;
    note.style.font_size = 20.;
    note.style.fill = Some(board::Color {
        r: 21,
        g: 19,
        b: 17,
        a: 76,
    });
    let mut input = BoardInput::new(BoardEditor::new(scene([note])).unwrap());
    input.editor.selection.insert("note".into());
    input.editor.start_move();
    input.editor.preview_move(Point::new(10., 5.)).unwrap();
    let frame = render(&input);
    let DrawItem::Path { points, fill, .. } = &frame.items[0] else {
        panic!()
    };
    assert_eq!(*fill, Some([21, 19, 17, 76]));
    assert!((points[0].0 - 90.).abs() < 1e-8 && (points[0].1 - 15.).abs() < 1e-8);
    for (index, x) in [(1, 93.5), (2, 66.5)] {
        let DrawItem::Text {
            bounds,
            rotation,
            centered: true,
            ..
        } = &frame.items[index]
        else {
            panic!()
        };
        assert_eq!(*rotation, std::f64::consts::FRAC_PI_2);
        assert!((bounds.x + bounds.width / 2. - x).abs() < 1e-8);
        assert!((bounds.y + bounds.height / 2. - 45.).abs() < 1e-8);
    }
}

#[test]
fn projection_matches_full_order_for_bound_arrows_previews_edits_and_undo() {
    let mut editor = BoardEditor::new(board::benchmark_scene(100).unwrap()).unwrap();
    let mut projection = Projection::default();
    let mut verify = |editor: &BoardEditor| {
        projection.sync(editor);
        for x in [-450., 0., 190., 720., 1640.] {
            let viewport = Rect::new(x, 0., 180., 480.);
            let full = editor
                .ordered()
                .filter(|s| {
                    !matches!(s.kind, ShapeKind::Group)
                        && board::display_bounds(editor, s).intersects(viewport)
                })
                .map(|s| &s.id);
            assert!(projection.visible(editor, viewport).map(|s| &s.id).eq(full));
        }
        let selected = editor.selected_bounds().map(|bounds| {
            editor
                .movement
                .as_ref()
                .map_or(bounds, |drag| bounds.translated(drag.delta))
        });
        assert_eq!(projection.selection(editor), selected);
    };
    verify(&editor);
    for node in ["node-00000", "node-00001"] {
        editor.selection = std::collections::BTreeSet::from([node.into()]);
        editor.start_move();
        for dx in [-550., 215., 1600.] {
            editor.preview_move(Point::new(dx, 24.)).unwrap();
            verify(&editor);
        }
        editor.commit_move(10).unwrap();
        verify(&editor);
        editor.undo(11).unwrap();
        verify(&editor);
    }
}
