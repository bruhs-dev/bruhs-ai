use super::*;
#[test]
fn previews_require_grant_and_tampered_stale_or_replayed_edits_cannot_apply() {
    let mut board = benchmark_scene(1000).unwrap();
    let requester = BoardRequester {
        thread_id: "thread-a".into(),
        turn_id: "turn-a".into(),
    };
    let ops = vec![BoardOperation::Title {
        title: "Proposed".into(),
    }];
    assert!(BoardProposal::new(&board, requester.clone(), "Rename".into(), ops.clone()).is_err());
    board.agent_read = true;
    let proposal = BoardProposal::new(&board, requester, "Rename".into(), ops).unwrap();
    let mut editor = BoardEditor::new(board).unwrap();
    assert_ne!(editor.document().title, "Proposed");
    assert_eq!(
        proposal.preview(editor.document(), 1).unwrap().title,
        "Proposed"
    );
    let mut altered = proposal.clone();
    altered.description = "Changed".into();
    assert!(altered.accept(&mut editor, 1).is_err());
    proposal.accept(&mut editor, 1).unwrap();
    assert!(proposal.accept(&mut editor, 2).is_err());
    assert_eq!(editor.document().title, "Proposed");
}
