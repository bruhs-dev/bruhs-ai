use super::*;
#[test]
fn flowchart_labels_edges_and_ellipses_round_trip() {
    let board = import_mermaid(
        "flowchart LR\n A[\"API\"] -->|\"calls\"| B(\"Database\"); B --> C[\"Store\"]",
        "/repo".into(),
        "Design".into(),
        0,
    )
    .unwrap();
    assert_eq!(board.shapes.len(), 5);
    let output = export_mermaid(&board).unwrap();
    let copy = import_mermaid(&output, "/repo".into(), "Copy".into(), 0).unwrap();
    assert_eq!(copy.shapes.len(), 5);
    assert_eq!(
        copy.shapes
            .values()
            .filter(|s| matches!(s.kind, ShapeKind::Ellipse))
            .count(),
        1
    );
    assert!(copy.shapes.values().any(|s| s.text == "calls"));
    assert!(import_mermaid(
        "flowchart LR\n click A javascript:alert(1)",
        "/repo".into(),
        "Bad".into(),
        0
    )
    .is_err());
}
#[test]
fn sequence_is_editable_and_preserves_participants_message_order_and_dash() {
    let board = import_mermaid(
        "sequenceDiagram\nparticipant A as App\nactor U as User\nU->>A: Ask\nA-->>U: Answer",
        "/repo".into(),
        "Sequence".into(),
        0,
    )
    .unwrap();
    assert_eq!(board.shapes.len(), 4);
    let text = export_mermaid(&board).unwrap();
    assert!(text.contains("A-->>U: Answer"));
    let copy = import_mermaid(&text, "/repo".into(), "Copy".into(), 0).unwrap();
    assert_eq!(copy.shapes.len(), 4);
}
