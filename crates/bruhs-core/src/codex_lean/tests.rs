use super::*;

#[test]
fn a_resumed_session_keeps_the_mode_it_started_with() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("nested").join(FILE_NAME);
    assert!(turn_is_lean(Some(&file), None, true), "new: follows lean");
    assert!(!turn_is_lean(Some(&file), None, false));
    assert!(
        !turn_is_lean(Some(&file), Some("old"), true),
        "started before bruhs ran Codex lean: stays full"
    );

    record(&file, "s-1").unwrap();
    record(&file, "s-1").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "s-1\n", "once");
    assert!(turn_is_lean(Some(&file), Some("s-1"), true));
    assert!(
        turn_is_lean(Some(&file), Some("s-1"), false),
        "a lean session stays lean even when lean turns are turned off"
    );
    assert!(!turn_is_lean(None, Some("s-1"), true), "no file, no list");
    assert!(
        !turn_is_lean(None, None, true),
        "a session that cannot be remembered never starts lean"
    );
}

/// The server and the desktop record at once, with the list full: no
/// id may be lost (unlocked, 2 of 400 were).
#[test]
fn concurrent_records_keep_every_id() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join(FILE_NAME);
    let old: String = (0..MAX_IDS).map(|i| format!("old-{i}\n")).collect();
    std::fs::write(&file, old).unwrap();
    let writers: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|name| {
            let file = file.clone();
            std::thread::spawn(move || {
                for i in 0..100 {
                    record(&file, &format!("{name}-{i}")).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let text = std::fs::read_to_string(&file).unwrap();
    let ids: Vec<&str> = text.lines().collect();
    assert_eq!(ids.len(), MAX_IDS);
    for name in ["a", "b"] {
        for i in 0..100 {
            assert!(ids.contains(&format!("{name}-{i}").as_str()), "{name}-{i}");
        }
    }
}

#[test]
fn the_list_keeps_the_newest_ids() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join(FILE_NAME);
    let old: String = (0..MAX_IDS).map(|i| format!("id-{i}\n")).collect();
    std::fs::write(&file, old).unwrap();
    record(&file, "newest").unwrap();
    assert!(!contains(&file, "id-0"));
    assert!(contains(&file, "id-1") && contains(&file, "newest"));
    assert_eq!(
        std::fs::read_to_string(&file).unwrap().lines().count(),
        MAX_IDS
    );
}
