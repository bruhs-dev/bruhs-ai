use super::*;
#[test]
fn pointer_preview_does_not_mutate_document_and_one_commit_undoes_the_whole_selection() {
    let document = benchmark_scene(1000).unwrap();
    let before = document.clone();
    let mut editor = BoardEditor::new(document).unwrap();
    editor.select_all();
    editor.start_move();
    for step in 0..100 {
        editor
            .preview_move(Point::new(f64::from(step), 20.0))
            .unwrap();
        assert_eq!(editor.document().revision, 0);
    }
    assert_eq!(editor.document(), &before);
    editor.commit_move(1).unwrap();
    assert_eq!(editor.document().revision, 1);
    assert_ne!(&editor.document().shapes, &before.shapes);
    editor.undo(2).unwrap();
    assert_eq!(editor.document().shapes, before.shapes);
    editor.redo(3).unwrap();
    assert_eq!(editor.document().revision, 3);
}
#[test]
fn invalid_or_stale_edit_is_atomic_and_undo_keeps_only_changed_records() {
    let document = benchmark_scene(1000).unwrap();
    let mut editor = BoardEditor::new(document).unwrap();
    let before = editor.document().clone();
    let mut shape = before.shapes["node-00000"].clone();
    shape.rect.x = f64::NAN;
    assert!(editor
        .transaction(
            BoardTransaction {
                base_revision: 0,
                operations: vec![BoardOperation::shape(shape)]
            },
            1
        )
        .is_err());
    assert_eq!(editor.document(), &before);
    editor
        .transaction(
            BoardTransaction {
                base_revision: 0,
                operations: vec![BoardOperation::Title {
                    title: "New title".into(),
                }],
            },
            1,
        )
        .unwrap();
    assert_eq!(editor.history[0].undo.len(), 1);
    assert!(matches!(
        editor.transaction(
            BoardTransaction {
                base_revision: 0,
                operations: vec![]
            },
            2
        ),
        Err(BoardError::Conflict)
    ));
}
