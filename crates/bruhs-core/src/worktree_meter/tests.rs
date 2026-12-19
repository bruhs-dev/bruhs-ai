use super::*;

#[tokio::test]
async fn config_defaults_per_platform_and_rejects_typos() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("worktree-meter.json");
    assert_eq!(load(Some(&file)).await.unwrap(), MeterConfig::default());
    assert_eq!(
        MeterConfig::default().name(),
        if cfg!(target_os = "macos") {
            "pith"
        } else if cfg!(target_os = "linux") {
            "allocated"
        } else {
            "off"
        }
    );

    std::fs::write(&file, r#"{"meter":"off"}"#).unwrap();
    assert_eq!(load(Some(&file)).await.unwrap(), MeterConfig::Off {});
    std::fs::write(
        &file,
        r#"{"meter":"command","command":"/usr/bin/true","args":["frees"]}"#,
    )
    .unwrap();
    assert!(matches!(
        load(Some(&file)).await.unwrap(),
        MeterConfig::Command { .. }
    ));

    for bad in [
        r#"{"meter":"du"}"#,
        r#"{"meter":"off","extra":1}"#,
        r#"{"meter":"command","command":"relative/meter","args":[]}"#,
        "{ not json",
    ] {
        std::fs::write(&file, bad).unwrap();
        assert!(load(Some(&file)).await.is_err(), "{bad}");
    }
}

/// Any program printing Pith's `frees` line can be the meter; it gets
/// the folder as its last argument.
#[cfg(unix)]
#[tokio::test]
async fn a_command_meter_reads_the_last_line_and_its_failures_are_reported() {
    use std::os::unix::fs::PermissionsExt;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let script = dir.path().join("meter");
    std::fs::write(
            &script,
            "#!/bin/sh\necho progress\n[ -d \"$2\" ] || exit 3\necho '{\"type\":\"frees\",\"bytes\":42,\"shared\":7,\"files\":1,\"elapsedMs\":0}'\n",
        )
        .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = MeterConfig::Command {
        command: script.clone(),
        args: vec!["frees".into()],
    };
    let frees = measure(&config, dir.path()).await.unwrap().unwrap();
    assert_eq!(
        frees,
        WorktreeFrees {
            bytes: 42,
            shared: 7,
            snapshots: 0,
            unreadable: 0
        }
    );
    assert!(measure(&config, &dir.path().join("missing")).await.is_err());
    assert_eq!(
        measure(&MeterConfig::Off {}, dir.path()).await.unwrap(),
        None
    );
}

/// The built-in Pith meter counts a clone shared with another folder as
/// shared, not freed.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn pith_counts_clones_as_shared() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (checkout, worktree) = (dir.path().join("checkout"), dir.path().join("worktree"));
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::write(checkout.join("big.bin"), vec![7u8; 4 * 1024 * 1024]).unwrap();
    let status = std::process::Command::new("cp")
        .args(["-cR"])
        .arg(&checkout)
        .arg(&worktree)
        .status()
        .unwrap();
    assert!(status.success());
    let frees = measure(&MeterConfig::Pith {}, &worktree)
        .await
        .unwrap()
        .unwrap();
    if frees.shared == 0 {
        eprintln!("skipped: this volume did not clone");
        return;
    }
    assert!(frees.bytes < 1024 * 1024, "{frees:?}");
    assert!(frees.shared >= 4 * 1024 * 1024, "{frees:?}");
}

#[test]
fn mount_paths_decode_every_octal_escape() {
    assert_eq!(unescape_mount("/mnt/a\\040b\\011c\\134d"), "/mnt/a b\tc\\d");
    assert_eq!(unescape_mount("/mnt/plain\\9"), "/mnt/plain\\9");
}

#[test]
fn mountinfo_names_the_closest_mount() {
    let info =
        "22 1 8:1 / / rw - ext4 /dev/sda1 rw\n40 22 0:40 / /home/me/wt rw - btrfs /dev/sdb rw\n";
    assert_eq!(
        filesystem_of(info, Path::new("/home/me/wt/proj")).as_deref(),
        Some("btrfs")
    );
    assert_eq!(
        filesystem_of(info, Path::new("/srv/x")).as_deref(),
        Some("ext4")
    );
}

/// Where files cannot share blocks, allocated sizes are exact, and a hard
/// link reaching outside the folder counts as shared.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn allocated_counts_each_inode_once() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (folder, outside) = (dir.path().join("wt"), dir.path().join("outside"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a"), vec![1u8; 1 << 20]).unwrap();
    std::fs::hard_link(folder.join("a"), folder.join("a-again")).unwrap();
    std::fs::write(folder.join("b"), vec![2u8; 1 << 20]).unwrap();
    std::fs::hard_link(folder.join("b"), &outside).unwrap();
    match measure(&MeterConfig::Allocated {}, &folder).await {
        Ok(Some(frees)) => {
            assert!(frees.bytes >= 1 << 20 && frees.bytes < 2 << 20, "{frees:?}");
            assert!(frees.shared >= 1 << 20, "{frees:?}");
        }
        Err(refused) => assert!(refused.contains("share blocks"), "{refused}"),
        Ok(None) => panic!("the allocated meter returned nothing"),
    }
}

/// A meter that hangs and started a child of its own is stopped whole.
#[cfg(unix)]
#[tokio::test]
async fn a_timed_out_meter_takes_its_children_with_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let pid_file = dir.path().join("child.pid");
    let script = dir.path().join("meter");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nsleep 300 &\necho $! > {}\nwait\n",
            pid_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = tokio::process::Command::new(&script);
    child.process_group(0).stdout(std::process::Stdio::piped());
    let mut child = child.spawn().unwrap();
    let group = child.id();
    // Up to 10s: under a loaded test run the script can take longer than
    // a moment to start and write the file.
    for _ in 0..500 {
        if pid_file.exists()
            && !std::fs::read_to_string(&pid_file)
                .unwrap()
                .trim()
                .is_empty()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let grandchild: libc::pid_t = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    kill_group(group);
    child.wait().await.unwrap();
    let mut gone = false;
    for _ in 0..100 {
        // SAFETY: signal 0 only checks whether the process exists.
        if unsafe { libc::kill(grandchild, 0) } != 0 {
            gone = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(gone, "the meter's child survived");
}
