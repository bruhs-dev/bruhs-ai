use super::*;
#[test]
fn keyboard_connect_delete_and_undo_keep_bindings_valid() {
    let mut editor = BoardEditor::new(BoardDocument::empty(
        crate::Uuid::new_v4().to_string(),
        "/repo".into(),
        "Design".into(),
        0,
    ))
    .unwrap();
    let a = editor.connect_next("A".into(), 1).unwrap();
    let b = editor.connect_next("B".into(), 2).unwrap();
    assert_eq!(editor.document().shapes.len(), 3);
    editor.selection = BTreeSet::from([a.clone()]);
    editor.delete_selection(3).unwrap();
    editor.document().validate().unwrap();
    assert!(editor
        .document()
        .shapes
        .values()
        .any(|s| matches!(&s.kind,ShapeKind::Arrow{start,..}if start.binding.is_none())));
    editor.undo(4).unwrap();
    assert!(editor.document().shapes.contains_key(&a));
    assert!(editor.document().shapes.contains_key(&b));
    editor.document().validate().unwrap();
}
#[test]
fn paste_remaps_internal_bindings_and_detaches_external_ones() {
    let mut editor = BoardEditor::new(benchmark_scene(1000).unwrap()).unwrap();
    editor.selection = BTreeSet::from(["node-00000".into(), "arrow-00000".into()]);
    let copy = editor.copy_selection().unwrap();
    editor.paste(&copy, Point::new(24.0, 24.0), 1).unwrap();
    assert_eq!(editor.document().shapes.len(), 1002);
    editor.document().validate().unwrap();
    assert_eq!(editor.selection.len(), 2);
}
