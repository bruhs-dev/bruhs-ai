use super::*;

#[tokio::test]
async fn listeners_get_a_baseline_and_changes_written_by_another_process() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut first = watch_usage_at(root.path().to_path_buf());
    let initial = first.next().await.unwrap();
    let mut second = watch_usage_at(root.path().to_path_buf());
    assert!(Arc::ptr_eq(&first._source, &second._source));
    assert_eq!(second.next().await.as_deref(), Some(initial.as_str()));
    // A write that does not call wake, as when the desktop and server are
    // separate processes.
    std::fs::write(root.path().join(journal::FILE), b"").unwrap();
    let revised = tokio::time::timeout(Duration::from_secs(2), first.next())
        .await
        .unwrap()
        .unwrap();
    assert_ne!(revised, initial);
    assert_eq!(second.next().await, Some(revised));
}
