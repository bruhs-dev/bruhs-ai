use super::*;

#[test]
fn releasing_writer_does_not_leave_its_lock_on_an_inherited_descriptor() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    let held = acquire_lock(&path).unwrap();
    let inherited = held.file.try_clone().unwrap();
    drop(held);
    let next = acquire_lock(&path).expect("completed writer must release its lock explicitly");
    drop(next);
    drop(inherited);
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn install_with_backup_keeps_the_previous_primary() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    install_with_backup(&path, b"one", true).unwrap();
    assert!(!backup_path(&path).exists());
    install_with_backup(&path, b"two", false).unwrap();
    assert_eq!(read(&path), b"two");
    assert_eq!(read(&backup_path(&path)), b"one");
    let error = install_with_backup(&path, b"three", true).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(read(&path), b"two");
    let names: Vec<_> = fs::read_dir(fixture.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        names.iter().all(|name| !name.ends_with(".tmp")),
        "{names:?}"
    );
}

#[cfg(unix)]
#[test]
fn installed_files_are_private_and_symlinks_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    install_with_backup(&path, b"one", false).unwrap();
    install_with_backup(&path, b"two", false).unwrap();
    for file in [&path, &backup_path(&path)] {
        let mode = fs::metadata(file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{}", file.display());
    }
    let target = fixture.path().join("target.json");
    fs::write(&target, b"keep").unwrap();
    let link = fixture.path().join("link.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(install_with_backup(&link, b"x", false).is_err());
    assert!(install(&link, b"x", false).is_err());
    let backed = fixture.path().join("backed.json");
    fs::write(&backed, b"old").unwrap();
    std::os::unix::fs::symlink(&target, backup_path(&backed)).unwrap();
    assert!(install_with_backup(&backed, b"new", false).is_err());
    assert_eq!(read(&target), b"keep");
    assert_eq!(read(&backed), b"old");
    assert!(matches!(
        commit_patch(&link, &CommitOptions::default(), |_| Ok(b"x".to_vec())),
        Err(SaveError::Io(_))
    ));
}

#[test]
fn commit_patch_writes_a_missing_file_and_skips_unchanged_bytes() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("nested").join("state.json");
    let options = CommitOptions {
        missing: br#"{"threads":[]}"#,
        ..CommitOptions::default()
    };
    let first = commit_patch(&path, &options, |bytes| {
        assert_eq!(bytes, br#"{"threads":[]}"#);
        Ok(b"[1]".to_vec())
    })
    .unwrap();
    assert!(first.changed);
    assert_eq!(first.attempts, 1);
    assert_eq!(first.version, DiskVersion::of_bytes(b"[1]"));
    assert!(!backup_path(&path).exists());
    let same = commit_patch(&path, &options, |bytes| Ok(bytes.to_vec())).unwrap();
    assert!(!same.changed);
    assert_eq!(same.bytes, b"[1]");
    assert!(!backup_path(&path).exists());
    commit_patch(&path, &options, |_| Ok(b"[2]".to_vec())).unwrap();
    assert_eq!(read(&path), b"[2]");
    assert_eq!(read(&backup_path(&path)), b"[1]");
}

#[test]
fn commit_patch_reapplies_after_a_conflict() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    fs::write(&path, b"a").unwrap();
    let mut seen = Vec::new();
    let committed = commit_patch(&path, &CommitOptions::default(), |bytes| {
        seen.push(bytes.to_vec());
        if seen.len() == 1 {
            fs::write(&path, b"b").unwrap();
        }
        let mut next = bytes.to_vec();
        next.push(b'+');
        Ok(next)
    })
    .unwrap();
    assert_eq!(seen, [b"a".to_vec(), b"b".to_vec()]);
    assert_eq!(committed.attempts, 2);
    assert_eq!(read(&path), b"b+");
    assert_eq!(read(&backup_path(&path)), b"b");
}

#[test]
fn commit_patch_retries_when_another_writer_creates_the_missing_file() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    let mut seen = Vec::new();
    let options = CommitOptions {
        missing: b"{}",
        ..CommitOptions::default()
    };
    let committed = commit_patch(&path, &options, |bytes| {
        seen.push(bytes.to_vec());
        if seen.len() == 1 {
            fs::write(&path, b"x").unwrap();
        }
        Ok(b"y".to_vec())
    })
    .unwrap();
    assert_eq!(seen, [b"{}".to_vec(), b"x".to_vec()]);
    assert_eq!(committed.attempts, 2);
    assert_eq!(read(&path), b"y");
}

#[test]
fn commit_patch_gives_up_after_its_attempts() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    fs::write(&path, b"0").unwrap();
    let mut rounds = 0;
    let options = CommitOptions {
        attempts: 2,
        ..CommitOptions::default()
    };
    let result = commit_patch(&path, &options, |_| {
        rounds += 1;
        fs::write(&path, rounds.to_string()).unwrap();
        Ok(b"mine".to_vec())
    });
    assert!(matches!(result, Err(SaveError::Conflict)));
    assert_eq!(rounds, 2);
    assert_eq!(read(&path), b"2");
}

#[test]
fn commit_patch_stops_on_a_patch_error_or_a_held_lock() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    fs::write(&path, b"old").unwrap();
    let mut rounds = 0;
    let result = commit_patch(&path, &CommitOptions::default(), |_| {
        rounds += 1;
        Err(SaveError::from("unreadable"))
    });
    assert!(matches!(result, Err(SaveError::Io(message)) if message == "unreadable"));
    assert_eq!(rounds, 1);
    let held = acquire_lock(&path).unwrap();
    let result = commit_patch(&path, &CommitOptions::default(), |_| Ok(b"new".to_vec()));
    assert!(matches!(result, Err(SaveError::Busy)));
    drop(held);
    assert_eq!(read(&path), b"old");
}

#[test]
fn commit_patch_reports_its_stages_inside_the_lock() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    fs::write(&path, b"old").unwrap();
    let mut stages = Vec::new();
    commit_patch_observed(
        &path,
        &CommitOptions::default(),
        |_| Ok(b"new".to_vec()),
        |stage| {
            assert!(matches!(acquire_lock(&path), Err(SaveError::Busy)));
            stages.push(match stage {
                CommitStage::Publishing => "publishing".to_owned(),
                CommitStage::Installed(bytes) => {
                    assert_eq!(read(&path), bytes);
                    "installed".to_owned()
                }
            });
        },
    )
    .unwrap();
    assert_eq!(stages, ["publishing", "installed"]);
}

#[test]
fn owner_lease_is_exclusive_until_dropped() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("dir").join("desktop-state.json");
    let lease = OwnerLease::acquire(&path, "peel 1").unwrap();
    assert_eq!(lease.path(), path);
    assert_eq!(
        owner_path(&path),
        fixture.path().join("dir").join("desktop-state.json.owner")
    );
    assert!(matches!(
        OwnerLease::acquire(&path, "gpui 2"),
        Err(SaveError::Busy)
    ));
    #[cfg(unix)]
    assert_eq!(OwnerLease::holder(&path).as_deref(), Some("peel 1"));
    assert!(acquire_lock(&path).is_ok());
    drop(lease);
    let next = OwnerLease::acquire(&path, "gpui").unwrap();
    #[cfg(unix)]
    assert_eq!(OwnerLease::holder(&path).as_deref(), Some("gpui"));
    drop(next);
    assert!(owner_path(&path).exists());
}

#[cfg(unix)]
#[test]
fn owner_lease_refuses_a_symlinked_owner_file() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    let target = fixture.path().join("elsewhere");
    fs::write(&target, b"keep").unwrap();
    std::os::unix::fs::symlink(&target, owner_path(&path)).unwrap();
    assert!(matches!(
        OwnerLease::acquire(&path, "peel"),
        Err(SaveError::Io(_))
    ));
    assert_eq!(read(&target), b"keep");
}
