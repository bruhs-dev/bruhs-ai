use super::*;
#[tokio::test]
async fn remote_sync_restart_scopes_and_corruption() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let open = |scope| Replay::new(Some(temp.path()), scope, "thread");
    let view = View::encode(&"private content".repeat(200), 8192).unwrap();
    let cursor = view.cursor();
    open("phone").save(&view).unwrap().await.unwrap().unwrap();
    let fresh = open("phone");
    assert!(fresh.lookup(cursor).await.is_some());
    assert!(open("stranger").lookup(cursor).await.is_none());
    let (path, _) = fresh.slot(cursor).unwrap();
    let disk = std::fs::read_to_string(&path).unwrap();
    assert!(!disk.contains("private content") && !disk.contains("phone"));
    std::fs::write(path, b"incomplete").unwrap();
    assert!(fresh.lookup(cursor).await.is_none());
}
