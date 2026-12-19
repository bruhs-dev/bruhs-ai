use super::*;
#[test]
fn actual_sdk_export_keeps_shape_identity_geometry_text_and_bindings() {
    let fixture = include_str!("../../../../../bench/whiteboard/fixtures/tldraw-5.6.0.tldr");
    let expected: Value = serde_json::from_str(include_str!(
        "../../../../../bench/whiteboard/fixtures/tldraw-5.6.0.expected.json"
    ))
    .unwrap();
    let imported = import_board_file(fixture, "sdk.tldr", "/project".into(), 1).unwrap();
    let board = &imported.portable.board;
    assert_eq!(board.shapes.len(), 4);
    assert!(!board.agent_read);
    for arrow in expected["arrows"].as_array().unwrap() {
        let shape = &board.shapes[&format!("shape:{}", arrow["id"].as_str().unwrap())];
        let ShapeKind::Arrow { start, end } = &shape.kind else {
            panic!("editable arrow required")
        };
        for (actual, expected) in [
            (endpoint(board, start), &arrow["start"]),
            (endpoint(board, end), &arrow["end"]),
        ] {
            let expected = point(expected).unwrap();
            assert!(
                actual.distance(expected) < 0.25,
                "{actual:?} != {expected:?}"
            );
        }
    }
    assert_eq!(board.shapes["shape:node-00000"].text, "N0");
    assert_eq!(board.shapes["shape:node-00000"].rect.w, 120.0);
}
#[test]
fn excalidraw_groups_frames_bound_text_drawings_and_local_images_remain_editable() {
    let imported = import_board_file(
        include_str!("../../../../../bench/whiteboard/fixtures/excalidraw-v2.excalidraw"),
        "legacy.excalidraw",
        "/project".into(),
        1,
    )
    .unwrap();
    let board = &imported.portable.board;
    assert_eq!(board.shapes["a"].text, "Browser");
    assert_eq!(board.shapes["a"].parent.as_deref(), Some("g"));
    assert_eq!(board.shapes["g"].parent.as_deref(), Some("frame"));
    assert_eq!(board.assets.len(), 1);
    assert_eq!(imported.portable.payloads.len(), 1);
    let ShapeKind::Arrow { start, end } = &board.shapes["edge"].kind else {
        panic!()
    };
    assert_eq!(endpoint(board, start), Point::new(120.0, 70.0));
    assert_eq!(endpoint(board, end), Point::new(240.0, 70.0));
    let mut editor = BoardEditor::new(board.clone()).unwrap();
    editor.selection.insert("a".into());
    editor.nudge(Point::new(10.0, 0.0), 2).unwrap();
    let ShapeKind::Arrow { start, .. } = &editor.document().shapes["edge"].kind else {
        panic!()
    };
    assert_eq!(endpoint(editor.document(), start), Point::new(130.0, 70.0));
    assert!(
        export_svg(editor.document(), &imported.portable.payloads, None)
            .unwrap()
            .contains("data:image/png;base64,")
    );
}
#[test]
fn remote_images_and_future_schemas_fail_without_fetching_and_cross_project_imports_reset_links() {
    let mut value: Value = serde_json::from_str(include_str!(
        "../../../../../bench/whiteboard/fixtures/excalidraw-v2.excalidraw"
    ))
    .unwrap();
    value["files"]["raster"]["dataURL"] =
        Value::String("https://example.invalid/private.png".into());
    assert!(import_board_file(
        &value.to_string(),
        "remote.excalidraw",
        "/project".into(),
        1
    )
    .is_err());
    let mut board = benchmark_scene(4).unwrap();
    board
        .shapes
        .get_mut("node-00000")
        .unwrap()
        .links
        .push(BoardLink::Thread {
            id: "thread".into(),
        });
    let copy = PortableBoard {
        board,
        payloads: BTreeMap::new(),
    }
    .import_copy("/different".into(), 2)
    .unwrap();
    assert!(copy.board.shapes.values().all(|s| s.links.is_empty()));
    let mut value: Value = serde_json::from_str(include_str!(
        "../../../../../bench/whiteboard/fixtures/tldraw-5.6.0.tldr"
    ))
    .unwrap();
    value["schema"]["sequences"]["com.tldraw.shape.geo"] = Value::from(999);
    assert!(import_board_file(&value.to_string(), "future.tldr", "/project".into(), 1).is_err());
}
