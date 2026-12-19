use super::*;
#[test]
fn only_expired_browser_captures_are_pruned() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let folder = directory(tmp.path(), true).unwrap();
    let old = folder.join("1234-ab-verification.png");
    let fresh = folder.join("1235-cd-verification.png");
    let legacy = tmp.path().join("1234-ab-verification.png");
    let user = folder.join("personal.png");
    for file in [&old, &fresh, &legacy, &user] {
        fs::write(file, b"fixture").unwrap();
    }
    let now = SystemTime::now();
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(now - Duration::from_secs(2 * 86400))
        .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&legacy, folder.join("123-a-verification.png")).unwrap();
    assert_eq!(prune_in(tmp.path(), 0, now).unwrap(), 0);
    assert_eq!(prune_in(tmp.path(), 1, now).unwrap(), 1);
    assert!(!old.exists() && fresh.exists() && legacy.exists() && user.exists());
    assert_eq!(prune_in(tmp.path(), 1, now).unwrap(), 0);
}
