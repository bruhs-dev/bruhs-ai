use super::*;
use serde_json::json;

#[test]
fn passwords_follow_the_rule() {
    assert_eq!(validate_password("short"), Err(PASSWORD_SHORT));
    assert_eq!(validate_password("éééééééééééé"), Ok(())); // 12 chars, 24 bytes
    assert_eq!(validate_password("ééééééééééé"), Err(PASSWORD_SHORT)); // 11 chars, 22 bytes
    assert_eq!(validate_password(&"a".repeat(1024)), Ok(()));
    assert_eq!(validate_password(&"a".repeat(1025)), Err(PASSWORD_LONG));
    assert_eq!(
        validate_password("twelve chars\u{7}"),
        Err(PASSWORD_CONTROL)
    );
    assert_eq!(validate_password("twelve chars\0"), Err(PASSWORD_CONTROL));
    assert_eq!(
        password_pair_error("correct horse 1", "correct horse 2"),
        Some(PASSWORDS_DIFFER)
    );
    assert_eq!(
        password_pair_error("correct horse 1", "correct horse 1"),
        None
    );
    assert_eq!(password_pair_error("short", "short"), Some(PASSWORD_SHORT));
}

#[test]
fn passwords_refuse_blanks_and_compare_in_nfc() {
    assert_eq!(validate_password(&" ".repeat(12)), Err(PASSWORD_BLANK));
    assert_eq!(validate_password(&"\u{a0}".repeat(12)), Err(PASSWORD_BLANK));
    assert_eq!(validate_password(&" ".repeat(3)), Err(PASSWORD_SHORT));
    assert_eq!(validate_password(&format!("{}a", " ".repeat(11))), Ok(()));

    let composed = "\u{e9}".repeat(12);
    let decomposed = "e\u{301}".repeat(12);
    assert_ne!(composed, decomposed);
    assert_eq!(normalize_password(&decomposed), composed);
    assert_eq!(normalize_password(&composed), composed);
    assert_eq!(validate_password(&decomposed), Ok(()));
    // 12 code points typed, but 6 characters once composed.
    assert_eq!(
        validate_password(&"e\u{301}".repeat(6)),
        Err(PASSWORD_SHORT)
    );
    assert_eq!(password_pair_error(&composed, &decomposed), None);
}

fn preview_with(counts: u64, skipped_links: u32) -> RestorePreview {
    let small = u32::try_from(counts).unwrap();
    RestorePreview {
        counts: BackupCounts {
            bruhs: small,
            vault_entries: small,
            keychain_items: small,
            files: counts,
        },
        bytes: 0,
        skipped_links,
        ..RestorePreview::default()
    }
}

#[test]
fn manifest_text_is_bounded() {
    let sound = BackupManifest {
        format: MANIFEST_FORMAT,
        app_version: "0.2.0-beta.1".into(),
        made_at_ms: EpochMs::default(),
        made_on: BackupApp::Desktop,
        reactive_protocol: CREW_PROTOCOL,
        web_db_version: None,
        os: "macos".into(),
        home: "/Users/ada lovelace".into(),
        core_root: "/Users/ada lovelace/Library/Application Support/dev.bruhs.bruhs-ai".into(),
        desktop_root: "/Users/ada lovelace/Library/Application Support/bruhs-ai".into(),
        same_root: false,
        options: BackupOptions::default(),
        files: Vec::new(),
        keychain_items: 0,
        skipped_links: 0,
        skipped_names: 0,
        changed_files: 0,
        counts: BackupCounts::default(),
    };
    assert!(sound.text_fits());
    let at_cap = BackupManifest {
        app_version: "1".repeat(MANIFEST_VERSION_MAX_BYTES),
        home: format!("/{}", "h".repeat(MANIFEST_PATH_MAX_BYTES - 1)),
        ..sound.clone()
    };
    assert!(at_cap.text_fits());
    for broken in [
        BackupManifest {
            app_version: "1".repeat(MANIFEST_VERSION_MAX_BYTES + 1),
            ..sound.clone()
        },
        BackupManifest {
            app_version: "0.1\n1".into(),
            ..sound.clone()
        },
        BackupManifest {
            app_version: "0.1 1".into(),
            ..sound.clone()
        },
        BackupManifest {
            os: "m".repeat(65),
            ..sound.clone()
        },
        BackupManifest {
            home: format!("/{}", "h".repeat(MANIFEST_PATH_MAX_BYTES)),
            ..sound.clone()
        },
        BackupManifest {
            home: "/Users/a\u{202E}b".into(),
            ..sound.clone()
        },
        BackupManifest {
            desktop_root: "/Users/a\u{7}".into(),
            ..sound
        },
    ] {
        assert!(!broken.text_fits(), "{broken:?}");
    }
}

#[test]
fn clean_absolute_paths_only() {
    assert!(clean_absolute("/Users/a"));
    assert!(clean_absolute("/"));
    for path in [
        "",
        "Users/a",
        "/Users/../a",
        "/Users/./a",
        "./a",
        "//a",
        "/a/",
    ] {
        assert!(!clean_absolute(path), "{path}");
    }
}

#[test]
fn counts_and_links_agree_with_their_number() {
    let holds = |n: u32| {
        preview_facts(&preview_with(u64::from(n), n), "999.0.0")[1]
            .1
            .clone()
    };
    assert_eq!(
        holds(0),
        "0 bruhs, 0 vault entries, 0 keychain items, 0 files, 0 B"
    );
    assert_eq!(
        holds(1),
        "1 bruh, 1 vault entry, 1 keychain item, 1 file, 0 B"
    );
    assert_eq!(
        holds(2),
        "2 bruhs, 2 vault entries, 2 keychain items, 2 files, 0 B"
    );
    let missing = |links| {
        preview_facts(&preview_with(0, links), "999.0.0")
            .into_iter()
            .find(|(label, _)| *label == PREVIEW_MISSING_LABEL)
            .map(|(_, value)| value)
    };
    assert!(missing(0).is_none_or(|value| !value.contains("link")));
    assert!(missing(1).is_some_and(|value| value.ends_with("1 link")));
    assert!(missing(2).is_some_and(|value| value.ends_with("2 links")));
}

#[test]
fn older_apps_read_newer_answers_but_requests_stay_strict() {
    assert_eq!(
        serde_json::from_str::<JobStep>(r#""compressing""#).unwrap(),
        JobStep::Other
    );
    assert_eq!(
        serde_json::from_str::<BackupApp>(r#""mobile""#).unwrap(),
        BackupApp::Other
    );
    let overview: BackupOverview = serde_json::from_value(json!({
        "job": {"id": "a", "state": {"state": "paused", "at": 1}},
        "last": {"made_at_ms": 0, "app": "mobile", "bytes": 1},
        "pending": {"source": {"type": "cloud", "url": "x"}, "created_at_ms": 0},
    }))
    .unwrap();
    let job = overview.job.unwrap();
    assert_eq!(job.state, JobState::Other);
    assert_eq!(job_line(&job.state), None);
    assert_eq!(overview.last.unwrap().app, BackupApp::Other);
    assert_eq!(overview.pending.unwrap().source, RestoreSource::Other);
    assert_eq!(
        job_line(&JobState::Running {
            done_bytes: 1_000,
            total_bytes: 2_000,
            step: JobStep::Other
        })
        .as_deref(),
        Some("Working: 1 KB of 2 KB")
    );

    assert!(
        serde_json::from_str::<ApplyRestore>(r#"{"source":{"type":"cloud"},"replace":true}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<CreateBackup>(
        r#"{"password":"p","app":"mobile","destination":"/b"}"#
    )
    .is_err());
    assert!(serde_json::from_str::<CreateBackup>(
        r#"{"password":"p","app":"desktop","destination":"/b"}"#
    )
    .is_ok());
}

#[test]
fn wire_shapes_are_stable_and_bodies_are_strict() {
    assert_eq!(
        BackupOptions::default(),
        BackupOptions {
            keychain: true,
            audio: true,
            browser_profiles: false
        }
    );
    let apply: ApplyRestore =
        serde_json::from_str(r#"{"source":{"type":"staged","id":"ab"},"replace":true}"#).unwrap();
    assert!(!apply.from_desktop);
    assert!(serde_json::from_str::<ApplyRestore>(
        r#"{"source":{"type":"staged","id":"ab"},"replace":true,"x":1}"#
    )
    .is_err());
    assert!(serde_json::from_str::<CreateBackup>(
        r#"{"password":"p","app":"desktop","destination":"/b","extra":1}"#
    )
    .is_err());
    let create: CreateBackup = serde_json::from_str(
        r#"{"password":"p","app":"desktop","destination":"/b","options":{"audio":false}}"#,
    )
    .unwrap();
    assert_eq!(
        create.options,
        BackupOptions {
            audio: false,
            ..BackupOptions::default()
        }
    );
    assert!(serde_json::from_str::<OpenBackup>(
        r#"{"source":{"type":"path","path":"/b"},"password":"p","extra":1}"#
    )
    .is_err());
    assert_eq!(
        serde_json::to_value(RestoreSource::PreRestore { stamp: "s".into() }).unwrap(),
        json!({"type": "pre_restore", "stamp": "s"})
    );
    assert_eq!(
        serde_json::to_value(JobState::Running {
            done_bytes: 1,
            total_bytes: 2,
            step: JobStep::Collecting
        })
        .unwrap(),
        json!({"state": "running", "done_bytes": 1, "total_bytes": 2, "step": "collecting"})
    );
    let overview: BackupOverview = serde_json::from_str("{}").unwrap();
    assert_eq!(overview, BackupOverview::default());

    let manifest: BackupManifest = serde_json::from_value(json!({"format":1,"app_version":"0.1.1","made_at_ms":0,"made_on":"web",
            "reactive_protocol":CREW_PROTOCOL,"os":"macos","home":"/Users/a","core_root":"/c","desktop_root":"/d","files":[],"future":1}))
        .unwrap();
    assert!(manifest.readable().is_ok());
    assert_eq!(manifest.options, BackupOptions::default());
    assert_eq!(manifest.skipped_names, 0);
    let newer = BackupManifest {
        reactive_protocol: CREW_PROTOCOL + 1,
        ..manifest.clone()
    };
    assert_eq!(newer.readable(), Err(NEWER_BACKUP));
    let newer_format = BackupManifest {
        format: MANIFEST_FORMAT + 1,
        ..manifest
    };
    assert_eq!(newer_format.readable(), Err(NEWER_BACKUP));
}

#[test]
fn the_final_name_has_the_extension_once() {
    for (name, final_name) in [
        ("notes", "notes.bruhsbak"),
        ("notes.bruhsbak", "notes.bruhsbak"),
        ("x.zip", "x.zip.bruhsbak"),
        (".bruhsbak", ".bruhsbak.bruhsbak"),
        ("notes.BRUHSBAK", "notes.BRUHSBAK.bruhsbak"),
        ("notes.", "notes..bruhsbak"),
    ] {
        assert_eq!(with_backup_extension(name), final_name, "{name}");
        // The same rule `Path::extension` reads.
        let has = std::path::Path::new(name)
            .extension()
            .is_some_and(|extension| extension == BACKUP_EXTENSION);
        assert_eq!(has, with_backup_extension(name) == name, "{name}");
    }
    assert_eq!(server_answered(502), "The server answered HTTP 502.");
}

#[test]
fn names_ids_and_sizes_read_plainly() {
    assert_eq!(
        backup_file_name(EpochMs::try_from(1_795_185_000_000_i64).unwrap()),
        "bruhs-backup-2026-11-20-1430.bruhsbak"
    );
    assert_eq!(format_utc(EpochMs::UNIX_EPOCH), "1970-01-01 00:00 UTC");
    assert_eq!(
        format_utc(EpochMs::try_from(951_782_400_000_i64).unwrap()),
        "2000-02-29 00:00 UTC"
    );
    assert_eq!(
        format_utc(EpochMs::try_from(-60_000_i64).unwrap()),
        "1969-12-31 23:59 UTC"
    );
    assert!(valid_id(&"a1".repeat(16)) && !valid_id("../x") && !valid_id(&"A1".repeat(16)));
    assert!(!valid_id(&"a1".repeat(15)) && !valid_id(&"g1".repeat(16)));
    assert!(valid_stamp("2026-11-20-1430-ab12") && !valid_stamp("2026-11-20-1430-ab12/.."));
    assert!(!valid_stamp("2026-11-20-1430-AB12") && !valid_stamp("2026/11/20-1430-ab12"));
    assert_eq!(
        (
            format_bytes(0),
            format_bytes(512_000),
            format_bytes(1_234_567),
            format_bytes(3_400_000_000)
        ),
        (
            "0 B".into(),
            "512 KB".into(),
            "1.2 MB".into(),
            "3.4 GB".into()
        )
    );
    assert_eq!(format_bytes(999), "999 B");
    assert_eq!(format_bytes(999_999), "1.0 MB");
    assert_eq!(format_bytes(999_960_000), "1.0 GB");
    assert_eq!(format_bytes(u64::MAX), "18446744.1 TB");
}

#[test]
fn previews_and_jobs_read_as_lines() {
    let preview = RestorePreview {
        id: "a".repeat(32),
        made_at_ms: EpochMs::try_from(1_795_185_000_000_i64).unwrap(),
        made_on: BackupApp::Desktop,
        app_version: "0.1.1".into(),
        source_home: "/home/ada".into(),
        rewrites: vec![PathRewrite {
            from: "/home/ada".into(),
            to: "/Users/ada".into(),
        }],
        outside_home: vec!["/Volumes/Work".into()],
        counts: BackupCounts {
            bruhs: 2,
            vault_entries: 3,
            keychain_items: 4,
            files: 120,
        },
        bytes: 1_234_567,
        has_web_part: false,
        has_keychain: true,
        has_audio: true,
        has_browser_profiles: false,
        skipped_links: 0,
        skipped_names: 0,
        changed_files: 0,
    };
    let fact = |label: &'static str, value: &str| (label, value.to_owned());
    assert_eq!(
        preview_facts(&preview, "0.1.1"),
        [
            fact(
                PREVIEW_MADE_LABEL,
                "2026-11-20 14:30 UTC, desktop app, Bruhs 0.1.1"
            ),
            fact(
                PREVIEW_HOLDS_LABEL,
                "2 bruhs, 3 vault entries, 4 keychain items, 120 files, 1.2 MB"
            ),
            fact(PREVIEW_PATHS_LABEL, "/home/ada becomes /Users/ada"),
            fact(PREVIEW_OUTSIDE_LABEL, "/Volumes/Work"),
            fact(PREVIEW_MISSING_LABEL, PREVIEW_NO_BROWSERS),
        ]
    );

    // A newer Bruhs made it: the warning follows Made. The same, a newer
    // or an unreadable running version doesn't warn.
    assert_eq!(
        preview_facts(&preview, "0.1.0")[..2],
        [
            fact(
                PREVIEW_MADE_LABEL,
                "2026-11-20 14:30 UTC, desktop app, Bruhs 0.1.1"
            ),
            fact(
                PREVIEW_NEWER_LABEL,
                "This is Bruhs 0.1.0. Settings only the newer one has can be lost. \
                     Update Bruhs first to keep them."
            ),
        ]
    );
    for running in ["0.1.1", "0.2.0", "dev", ""] {
        assert!(
            preview_facts(&preview, running)
                .iter()
                .all(|(label, _)| *label != PREVIEW_NEWER_LABEL),
            "{running}"
        );
    }

    let bare = RestorePreview {
        rewrites: vec![PathRewrite {
            from: "/home/{to}".into(),
            to: "/Users/x".into(),
        }],
        outside_home: Vec::new(),
        has_web_part: true,
        has_keychain: false,
        has_audio: false,
        has_browser_profiles: true,
        skipped_links: 3,
        skipped_names: 2,
        changed_files: 1,
        ..preview
    };
    let facts = preview_facts(&bare, "0.1.1");
    assert_eq!(
        facts[2..],
        [
            fact(PREVIEW_PATHS_LABEL, "/home/{to} becomes /Users/x"),
            fact(
                PREVIEW_MISSING_LABEL,
                "web app browser data, keychain items (vault entries need their values again), \
                     meeting audio, 3 links, 2 files with names a backup can't hold"
            ),
            fact(PREVIEW_CHANGED_LABEL, "1 file changed while it was read"),
        ]
    );

    assert_eq!(
        job_line(&JobState::Running {
            done_bytes: 1_000_000,
            total_bytes: 2_000_000,
            step: JobStep::Writing
        })
        .as_deref(),
        Some("Writing the backup: 1.0 MB of 2.0 MB")
    );
    assert_eq!(
        job_line(&JobState::Running {
            done_bytes: 0,
            total_bytes: 0,
            step: JobStep::Keychain
        })
        .as_deref(),
        Some(JOB_KEYCHAIN)
    );
    assert_eq!(
        job_line(&JobState::Failed {
            message: DAMAGED.into()
        }),
        None
    );
    assert_eq!(option_label(OptionKind::Audio), "Meeting audio");
    assert_eq!(
        option_amount_line(OptionKind::Audio, 1_200_000_000),
        "1.2 GB"
    );
    assert_eq!(option_amount_line(OptionKind::Audio, 0), "None yet");
    assert_eq!(option_amount_line(OptionKind::Keychain, 1), "1 item");
    assert_eq!(option_amount_line(OptionKind::Keychain, 7), "7 items");
    assert_eq!(option_amount_line(OptionKind::Browsers, 512_000), "512 KB");

    let kept = PreRestoreInfo {
        stamp: "2026-11-20-1430-ab12".into(),
        made_at_ms: EpochMs::try_from(1_795_185_000_000_i64).unwrap(),
        bytes: 3_400_000_000,
    };
    assert_eq!(
        pre_restore_line(&kept),
        "From before the restore on 2026-11-20 14:30 UTC: 3.4 GB."
    );
    assert_eq!(
        pre_restore_title(&kept),
        "Before the restore on 2026-11-20 14:30 UTC"
    );
    assert_eq!(
        last_backup_line(&LastBackup {
            made_at_ms: kept.made_at_ms,
            app: BackupApp::Web,
            bytes: 512_000
        }),
        "Last backup: 2026-11-20 14:30 UTC from the web app, 512 KB."
    );
}

#[test]
fn backup_warnings_fill_their_values() {
    assert_eq!(skipped_names_line(0), None);
    assert_eq!(
        skipped_names_line(1).as_deref(),
        Some("1 file or folder with a name a backup can't hold was left out.")
    );
    assert_eq!(
        skipped_names_line(3).as_deref(),
        Some("3 files or folders with names a backup can't hold were left out.")
    );
    assert_eq!(changed_files_line(0), None);
    assert_eq!(
        changed_files_line(1).as_deref(),
        Some("1 file changed while Bruhs read it, so its copy may be incomplete.")
    );
    assert_eq!(
        changed_files_line(2).as_deref(),
        Some("2 files changed while Bruhs read them, so their copies may be incomplete.")
    );
    assert_eq!(missing_items_line(0), None);
    assert_eq!(
        missing_items_line(1).as_deref(),
        Some("1 keychain item wasn't in your keychain, so it isn't in this backup.")
    );
    assert_eq!(
        missing_items_line(4).as_deref(),
        Some("4 keychain items weren't in your keychain, so they aren't in this backup.")
    );
    assert_eq!(
        browser_busy_line("Scout {n}"),
        "Scout {n}'s browser was busy, so its sign-ins aren't in this backup."
    );
    assert_eq!(
        no_space(1_500_000_000),
        "There isn't enough free disk space. Free 1.5 GB and try again."
    );
}

#[test]
fn made_and_outside_lines_fill_their_values() {
    let file = BackupFile {
        name: "bruhs-backup-2026-11-20-0930.bruhsbak".into(),
        bytes: 1_500_000_000,
        path: None,
        warnings: Vec::new(),
    };
    assert_eq!(
        created_line(&file),
        "Saved bruhs-backup-2026-11-20-0930.bruhsbak, 1.5 GB."
    );
    assert_eq!(outside_roots_line(&[]), None);
    assert_eq!(
        outside_roots_line(&["/data/{x}".into(), "/srv/meetings.db".into()]).as_deref(),
        Some("Not backed up, outside Bruhs' folders: /data/{x}, /srv/meetings.db.")
    );
}
