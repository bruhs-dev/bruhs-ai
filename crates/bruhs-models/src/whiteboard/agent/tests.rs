use super::*;
#[test]
fn page_cursor_is_bounded_and_private_boards_refuse_reads() {
    let mut board = benchmark_scene(1000).unwrap();
    let project = board.project_path.clone();
    assert!(shared_board(&board, &project).is_err());
    board.agent_read = true;
    assert!(shared_board(&board, "another").is_err());
    assert!(shared_board(&board, &project).is_ok());
    let first = board_page(&board, None, Some(3)).unwrap();
    assert_eq!(first["shapes"].as_array().unwrap().len(), 3);
    let second = board_page(&board, first["next_cursor"].as_str(), Some(3)).unwrap();
    assert_ne!(first["shapes"][0]["id"], second["shapes"][0]["id"]);
    assert!(proposal_operations(
        &board,
        r#"{"mermaid":"flowchart LR\n a-->b","source_path":"../secret"}"#,
        0
    )
    .is_err());
}
