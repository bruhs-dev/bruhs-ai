use super::*;
#[test]
fn lease_cas_external_edits_and_reopen_preserve_the_original() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = BoardStore::open(dir.path().join("boards")).unwrap();
    let mut board = benchmark_scene(1000).unwrap();
    let lease = store.lease(&board.id).unwrap();
    let initial = lease.save(&board, None).unwrap();
    assert!(matches!(store.lease(&board.id), Err(StoreError::Busy)));
    board.revision = 1;
    board.title = "Edited".into();
    let edited = lease.save(&board, Some(initial)).unwrap();
    assert!(lease.save(&board, Some(initial)).is_err());
    let path = store.path(&board.id).unwrap();
    let mut external = board.clone();
    external.title = "External".into();
    fs::write(&path, serde_json::to_vec(&external).unwrap()).unwrap();
    board.revision = 2;
    assert!(lease.save(&board, Some(edited)).is_err());
    assert_eq!(store.load(&board.id).unwrap().title, "External");
    drop(lease);
    let next = store.lease(&board.id).unwrap();
    assert!(
        next.save(&board, Some(edited)).is_err(),
        "a new lease cannot authorize overwriting an unseen same-revision edit"
    );
    let (mut refreshed, version) = store.snapshot(&board.id).unwrap();
    refreshed.revision += 1;
    refreshed.title = "Reviewed edit".into();
    next.save(&refreshed, Some(version)).unwrap();
    assert_eq!(store.list(&board.project_path).unwrap().len(), 1);
}
#[test]
fn invalid_board_does_not_replace_saved_bytes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = BoardStore::open(dir.path().to_owned()).unwrap();
    let mut board = benchmark_scene(1000).unwrap();
    let lease = store.lease(&board.id).unwrap();
    let version = lease.save(&board, None).unwrap();
    let before = fs::read(store.path(&board.id).unwrap()).unwrap();
    board.revision = 1;
    board.shapes.get_mut("node-00000").unwrap().rect.x = f64::NAN;
    assert!(lease.save(&board, Some(version)).is_err());
    assert_eq!(fs::read(store.path(&board.id).unwrap()).unwrap(), before);
}
