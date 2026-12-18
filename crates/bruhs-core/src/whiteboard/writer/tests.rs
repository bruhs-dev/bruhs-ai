use super::*;
#[test]
fn pending_edits_coalesce_to_the_latest_revision() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = BoardStore::open(dir.path().to_owned()).unwrap();
    let mut board = benchmark_scene(1000).unwrap();
    let lease = Arc::new(store.lease(&board.id).unwrap());
    let version = lease.save(&board, None).unwrap();
    let writer = BoardWriter::new(store.clone(), lease, version);
    let payloads = Arc::new(BTreeMap::new());
    board.revision = 1;
    board.title = "First".into();
    assert!(writer
        .submit(Arc::new(board.clone()), payloads.clone(), false)
        .unwrap());
    board.revision = 2;
    board.title = "Latest".into();
    assert!(!writer
        .submit(Arc::new(board.clone()), payloads, false)
        .unwrap());
    writer.run().unwrap();
    assert_eq!(store.load(&board.id).unwrap().title, "Latest");
    assert_eq!(writer.status().unwrap().revision, 2);
    assert!(!writer.status().unwrap().busy);
}
