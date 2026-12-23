use super::*;
use tokio::time::{timeout, Duration};

#[tokio::test]
async fn usage_subscription_wakes_for_journal_changes_and_ends_on_directory_error() {
    let runtime = tokio::runtime::Handle::current();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().to_owned();
    let next = subscribe(&runtime, move || Ok(root));
    assert!(timeout(Duration::from_secs(5), next()).await.unwrap());
    assert!(timeout(Duration::from_millis(40), next()).await.is_err());
    std::fs::write(dir.path().join("usage.jsonl"), "{}\n").unwrap();
    assert!(timeout(Duration::from_secs(5), next()).await.unwrap());
    let missing = subscribe(&runtime, || Err(std::io::Error::other("unavailable")));
    assert!(!timeout(Duration::from_secs(5), missing()).await.unwrap());
}
