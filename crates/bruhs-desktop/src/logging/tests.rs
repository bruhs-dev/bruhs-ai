use super::{open_log_file, rotate_if_large, LOG_FILE_NAME};
use std::fs;
use std::io::Write;

#[test]
fn a_large_log_is_rotated_and_a_fresh_one_appended() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join(LOG_FILE_NAME);
    fs::write(&path, vec![b'x'; 64]).unwrap();

    rotate_if_large(&path, 32).unwrap();
    assert!(!path.exists());
    assert_eq!(
        fs::read(dir.path().join(format!("{LOG_FILE_NAME}.1")))
            .unwrap()
            .len(),
        64
    );

    let (opened, mut file) = open_log_file(dir.path()).unwrap();
    assert_eq!(opened, path);
    writeln!(file, "hello").unwrap();
    let (_, mut again) = open_log_file(dir.path()).unwrap();
    writeln!(again, "again").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "hello\nagain\n");
}

#[test]
fn retention_only_removes_expired_rotations() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let active = dir.path().join(LOG_FILE_NAME);
    let rotated = dir.path().join(format!("{LOG_FILE_NAME}.1"));
    fs::write(&active, "active").unwrap();
    fs::write(&rotated, "previous").unwrap();
    let now = std::time::SystemTime::now();
    assert!(!super::prune_rotated_log(dir.path(), 1, now).unwrap());
    assert!(
        super::prune_rotated_log(dir.path(), 1, now + std::time::Duration::from_secs(86401))
            .unwrap()
    );
    assert!(active.is_file());
    assert!(!rotated.exists());
}

#[test]
fn a_small_log_is_kept() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join(LOG_FILE_NAME);
    fs::write(&path, b"small").unwrap();
    rotate_if_large(&path, 32).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"small");
}
