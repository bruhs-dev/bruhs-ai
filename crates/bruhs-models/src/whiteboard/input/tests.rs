use super::*;
#[test]
fn dragging_previews_and_commits_once_and_cancellation_leaves_no_shapes() {
    let doc = BoardDocument::empty(
        crate::Uuid::new_v4().to_string(),
        "/repo".into(),
        "Design".into(),
        0,
    );
    let mut input = BoardInput::new(BoardEditor::new(doc).unwrap());
    input.set_tool(BoardTool::Rectangle);
    input
        .pointer_down(Point::new(10.0, 10.0), false, false)
        .unwrap();
    input.pointer_move(Point::new(200.0, 100.0)).unwrap();
    assert_eq!(input.editor.document().revision, 0);
    assert!(input.editor.draft.is_some());
    input.cancel();
    assert!(input.editor.document().shapes.is_empty());
    input
        .pointer_down(Point::new(10.0, 10.0), false, false)
        .unwrap();
    input.pointer_up(Point::new(200.0, 100.0), 1).unwrap();
    assert_eq!(input.editor.document().revision, 1);
    assert_eq!(input.editor.document().shapes.len(), 1);
    input.editor.undo(2).unwrap();
    assert!(input.editor.document().shapes.is_empty());
}
