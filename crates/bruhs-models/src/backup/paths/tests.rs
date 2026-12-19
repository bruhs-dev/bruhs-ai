use super::*;
use serde_json::json;

#[test]
fn entry_paths_never_leave_the_tree() {
    assert_eq!(
        safe_entry_path("core/server/reactive.sqlite3"),
        Ok(EntryPath::Core("server/reactive.sqlite3".into()))
    );
    assert_eq!(safe_entry_path("manifest.json"), Ok(EntryPath::Manifest));
    assert_eq!(safe_entry_path("keychain.json"), Ok(EntryPath::Keychain));
    assert_eq!(safe_entry_path("web/part.bin"), Ok(EntryPath::WebPart));
    assert_eq!(
        safe_entry_path("desktop/knowledge-attachments/k.pdf"),
        Ok(EntryPath::Desktop("knowledge-attachments/k.pdf".into()))
    );
    let long = format!("core/{}", "a".repeat(256));
    let too_long = format!("core/{}", ["a"; 2050].join("/"));
    for bad in [
        "../x",
        "/etc/passwd",
        "core/../../x",
        "core/./a",
        "core//a",
        "core",
        "core/",
        "core/a/",
        "other/a",
        "core/a\\..\\b",
        "core/a\0b",
        "core/a\nb",
        "web/other.bin",
        "C:/x",
        "",
        long.as_str(),
        too_long.as_str(),
    ] {
        assert_eq!(safe_entry_path(bad), Err(UNSAFE_ENTRY), "{bad:?}");
    }
    assert!(safe_entry_path(&format!("core/{}", "a".repeat(255))).is_ok());
}

/// B Task 7 N2: `meta` is the staging's own, at the top of either root.
#[test]
fn the_staging_meta_name_is_reserved_at_the_top() {
    for bad in ["core/meta", "core/meta/x", "desktop/Meta/x", "core/META"] {
        assert_eq!(safe_entry_path(bad), Err(UNSAFE_ENTRY), "{bad}");
    }
    for good in ["core/server/meta/x", "core/metadata", "desktop/meta.json"] {
        assert!(safe_entry_path(good).is_ok(), "{good}");
    }
}

#[test]
fn folded_keys_match_names_one_volume_would_merge() {
    let key = folded_entry_key;
    assert_eq!(key("core/Notes.txt"), key("core/notes.txt"));
    assert_eq!(key("core/caf\u{e9}"), key("core/cafe\u{301}"));
    assert_eq!(key("core/CAF\u{c9}"), key("core/cafe\u{301}"));
    assert_ne!(key("core/notes.txt"), key("core/notes.md"));
    assert_ne!(key("core/a"), key("desktop/a"));
}

/// B Task 5 N1 ruling: at most 64 levels below the root's name.
#[test]
fn entry_paths_are_at_most_64_levels_deep() {
    let at = |levels: usize| vec!["a"; levels].join("/");
    for root in ["core", "desktop"] {
        assert!(safe_entry_path(&format!("{root}/{}", at(MAX_ENTRY_DEPTH))).is_ok());
        assert_eq!(
            safe_entry_path(&format!("{root}/{}", at(MAX_ENTRY_DEPTH + 1))),
            Err(UNSAFE_ENTRY)
        );
    }
}

/// I1 ruling and the invisible-character minor.
#[test]
fn entry_paths_refuse_excluded_tops_case_variants_and_invisible_names() {
    for bad in [
        "core/backups/staging/x",
        "core/capture/daemon-token",
        "core/Capture/x",
        "core/service/releases/x",
        "core/SERVICE",
        "core/Credentials/vault.json",
        "core/Backups",
        "core/codex-lean-sessions.lock",
        "core/scratch/c1/notes.md",
        "core/Scratch",
        "desktop/logs/x.log",
        "core/Server/reactive.sqlite3",
        "desktop/Delivery/journal.json",
        "desktop/Desktop-State.json",
        "core/Secret-Sources.json",
        "core/Calendar/google/x",
        "desktop/Keybindings.json",
        "core/Voice-Dictionaries.sqlite3",
        "core/AUDIO/m1.wav",
        "core/a\u{202E}gpj.exe",
        "core/a\u{200B}",
        "core/a\u{2028}b",
        "core/a\u{2029}b",
        "core/\u{FEFF}server/x",
        "core/a\u{2066}b",
        "core/a\u{E0041}",
        "core/a\u{00AD}b",
    ] {
        assert_eq!(safe_entry_path(bad), Err(UNSAFE_ENTRY), "{bad:?}");
    }
    for good in [
        "core/server/reactive.sqlite3",
        "core/credentials/vault.json",
        "desktop/delivery/journal.json",
        "core/secret-sources.json",
        "core/calendar/google/x",
        "desktop/keybindings.json",
        "core/servers/x",
        "core/server/bruhs/a1/work/Service/x",
        "core/C:/x",
        "core/a\u{FF0F}b",
        "core/\u{2025}",
        "core/caf\u{E9}",
    ] {
        assert!(safe_entry_path(good).is_ok(), "{good:?}");
    }
}

#[test]
fn exclusions_follow_the_options() {
    let off = BackupOptions {
        keychain: true,
        audio: false,
        browser_profiles: false,
    };
    for rel in [
        "logs",
        "models/ggml.bin",
        "service/releases/x",
        "capture/daemon-token",
        "server/reactive.sqlite3.lock",
        "server/mail.sqlite3-wal",
        "server/bruhs/a1/browser-cache/x",
        "backups/staging/x",
    ] {
        assert!(!included(rel, false, &BackupOptions::default()), "{rel}");
    }
    assert!(
        !included("audio/m1/a.wav", false, &off)
            && included("audio/m1/a.wav", false, &BackupOptions::default())
    );
    let on = BackupOptions {
        browser_profiles: true,
        ..off
    };
    assert!(!included(
        "server/bruhs/a1/browser/Default/Cookies",
        false,
        &off
    ));
    assert!(included(
        "server/bruhs/a1/browser/Default/Cookies",
        false,
        &on
    ));
    assert!(!included(
        "server/bruhs/a1/browser/Default/Code Cache/js/x",
        false,
        &on
    ));
    assert!(
        included("server/bruhs/a1/work/notes.md", false, &off)
            && included("credentials/vault.json", false, &off)
    );
    assert!(
        !rewritable("credentials/catalog.json")
            && !rewritable("server/bruhs/a1/work/x.json")
            && rewritable("server/task-workspaces.json")
    );
}

/// D4 ruling: lock and journal files are left out of Bruhs' own
/// folders only; owner content keeps them.
#[test]
fn owner_content_keeps_its_lock_and_journal_files() {
    let options = BackupOptions {
        audio: true,
        browser_profiles: true,
        ..BackupOptions::default()
    };
    for kept in [
        "server/bruhs/a1/work/Cargo.lock",
        "server/bruhs/a1/work/app/yarn.lock",
        "server/bruhs/a1/work/notes.db-journal",
        "server/bruhs/a1/work/notes.db-wal",
        "attachments/t1/flake.lock",
        "knowledge-attachments/k.sqlite-journal",
    ] {
        assert_eq!(excluded(kept, false), Excluded::No, "{kept}");
        assert!(included(kept, false, &options), "{kept}");
    }
    for dropped in [
        "server/reactive.sqlite3.lock",
        "server/meetings.sqlite3-journal",
        "server/mail.sqlite3-shm",
        "calendar/google/state.lock",
        "server/bruhs/a1/profile.json.lock",
    ] {
        assert_eq!(excluded(dropped, false), Excluded::Always, "{dropped}");
        assert!(!included(dropped, false, &options), "{dropped}");
    }
}

/// I2 ruling: broker tokens and a browser's pid file never go in.
#[test]
fn brokers_and_browser_pid_files_are_always_out() {
    let all = BackupOptions {
        keychain: true,
        audio: true,
        browser_profiles: true,
    };
    for rel in [
        "credentials/brokers",
        "credentials/brokers/broker-1-x.json",
        "server/bruhs/a1/browser.pid",
    ] {
        assert_eq!(
            excluded(rel, rel.ends_with("brokers")),
            Excluded::Always,
            "{rel}"
        );
        assert!(!included(rel, false, &all), "{rel}");
    }
    assert!(included("credentials/vault.json", false, &all));
    assert!(included("credentials/catalog.json", false, &all));
}

/// Minor 4: a bruh's browser databases are copied raw, so their SQLite
/// side files stay with them; lock files still don't.
#[test]
fn browser_profiles_keep_sqlite_side_files() {
    for rel in [
        "server/bruhs/a1/browser/Default/Cookies-journal",
        "server/bruhs/a1/browser/Default/History-wal",
        "server/bruhs/a1/browser/Default/History-shm",
    ] {
        assert_eq!(excluded(rel, false), Excluded::Browser, "{rel}");
    }
    assert_eq!(
        excluded("server/bruhs/a1/browser/Default/x.lock", false),
        Excluded::Always
    );
    assert_eq!(
        excluded("server/bruhs/a1/profile.sqlite3-wal", false),
        Excluded::Always
    );
}

/// Ruling F9: audio off leaves out media files only.
#[test]
fn audio_off_keeps_transcripts_centroids_and_ocr() {
    let off = BackupOptions {
        audio: false,
        ..BackupOptions::default()
    };
    for kept in [
        "audio/m1.jsonl",
        "audio/m1/m1.centroids.json",
        "audio/m1/m1.ocr.json",
    ] {
        assert_eq!(excluded(kept, false), Excluded::No, "{kept}");
        assert!(included(kept, false, &off), "{kept}");
    }
    assert!(included("audio", true, &off) && included("audio/m1", true, &off));
    for media in [
        "audio/m1/m1.mic.wav",
        "audio/m1/m1.sys.wav",
        "audio/m1/m1.mixed.WAV",
        "audio/m1/x.m4a",
    ] {
        assert_eq!(excluded(media, false), Excluded::Audio, "{media}");
    }
    assert_eq!(excluded("attachments/a.wav", false), Excluded::No);
}

#[test]
fn exclusion_kinds_name_the_reason() {
    assert_eq!(excluded("server/bruhs/a1/browser", true), Excluded::Browser);
    assert_eq!(
        excluded("server/bruhs/a1/browser/GrShaderCache", true),
        Excluded::Always
    );
    assert_eq!(
        excluded("server/bruhs/a1/browser-cache", true),
        Excluded::Always
    );
    assert_eq!(excluded("server/reactive.sqlite3", false), Excluded::No);
    assert_eq!(
        excluded("server/meetings.sqlite3-journal", false),
        Excluded::Always
    );
    assert_eq!(excluded("server/x-shm", false), Excluded::Always);
    assert_eq!(
        excluded("codex-lean-sessions.lock", false),
        Excluded::Always
    );
    assert_eq!(excluded("a-future-folder/x", false), Excluded::No);
    assert_eq!(excluded("worktrees", true), Excluded::Always);
    // Post-merge ruling 1: main's projectless chat folders, like
    // worktrees.
    assert_eq!(excluded("scratch", true), Excluded::Always);
    assert_eq!(excluded("scratch/c1/Cargo.toml", false), Excluded::Always);
    assert_eq!(EXCLUDED_TOP.len(), 12);
    assert!(!rewritable("audio/m1.jsonl"));
    assert!(!rewritable("knowledge-attachments/k.json"));
    assert!(!rewritable("server/bruhs/a1/browser/Default/Preferences"));
    assert!(rewritable("server/bruhs/a1/profile.json"));
    assert!(rewritable("desktop-state.json"));
}

#[test]
fn desktop_entries_include_diff_viewed() {
    for name in [
        "desktop-state.json",
        "desktop-state.json.bak",
        "knowledge-attachments",
        "delivery",
        "diff-viewed.json",
        "keybindings.json",
        "text-generators.sqlite3",
        "mail-device",
    ] {
        assert!(desktop_entry(name), "{name}");
    }
    assert!(!desktop_entry("server") && !desktop_entry("attachments"));
}

/// INBOX-20: a restore on another home moves paths in settings, never
/// in the Inbox's messages, drafts or attachments, even text that
/// happens to name a path in the old home.
#[test]
fn inbox_content_is_never_rewritten() {
    assert!(!rewritable("server/mail.sqlite3"));
    assert!(!rewritable("mail-device/drafts.sqlite3"));
    assert!(rewritable("server/mail.sqlite3.json"));
    assert!(rewritable("mail-devices/x.json"));
    let rules = rewrite_rules(&linux(), &mac());
    let mut doc = json!({
        "threads": [{
            "project_path": "/home/ada/src/app",
            "messages": [{
                "role": "user",
                "content": "/home/ada/notes.txt",
                "thinking": "/home/ada/thought.txt",
                "files": [{"path": "/home/ada/upload.png"}],
            }],
        }],
        "inbox_conversations": [{
            "id": "c1",
            "subject": "/home/ada",
            "messages": [{"id": "m1", "body": "/home/ada/notes.txt"}],
        }],
        "notes": {"inbox_conversations": ["/home/ada/a"]},
    });
    let inbox = doc["inbox_conversations"].clone();
    assert_eq!(rewrite_json(&mut doc, &rules), 2);
    assert_eq!(doc["threads"][0]["project_path"], "/Users/ada/src/app");
    assert_eq!(
        doc["threads"][0]["messages"][0]["content"],
        "/home/ada/notes.txt"
    );
    assert_eq!(
        doc["threads"][0]["messages"][0]["thinking"],
        "/home/ada/thought.txt"
    );
    assert_eq!(
        doc["threads"][0]["messages"][0]["files"][0]["path"],
        "/Users/ada/upload.png"
    );
    assert_eq!(doc["inbox_conversations"], inbox);
    assert_eq!(doc["notes"]["inbox_conversations"][0], "/home/ada/a");
    assert!(desktop_entry("whiteboards"));
}

fn linux() -> RootsInfo {
    RootsInfo {
        home: "/home/ada".into(),
        core: "/home/ada/.local/share/bruhs-ai".into(),
        desktop: "/home/ada/.local/share/bruhs-ai".into(),
    }
}

fn mac() -> RootsInfo {
    RootsInfo {
        home: "/Users/ada".into(),
        core: "/Users/ada/Library/Application Support/dev.bruhs.bruhs-ai".into(),
        desktop: "/Users/ada/Library/Application Support/bruhs-ai".into(),
    }
}

fn assert_unique_from(rules: &[PathRewrite]) {
    let froms: BTreeSet<&str> = rules.iter().map(|rule| rule.from.as_str()).collect();
    assert_eq!(froms.len(), rules.len(), "{rules:?}");
    assert!(rules.windows(2).all(|w| w[0].from.len() >= w[1].from.len()));
}

#[test]
fn rewrite_rules_map_roots_before_home() {
    let (linux, mac) = (linux(), mac());
    let rules = rewrite_rules(&linux, &mac);
    assert_unique_from(&rules);
    assert_eq!(
        rewrite_path(
            "/home/ada/.local/share/bruhs-ai/server/bruhs/a1/work",
            &rules
        )
        .as_deref(),
        Some("/Users/ada/Library/Application Support/dev.bruhs.bruhs-ai/server/bruhs/a1/work")
    );
    assert_eq!(
        rewrite_path(
            "/home/ada/.local/share/bruhs-ai/knowledge-attachments/k.pdf",
            &rules
        )
        .as_deref(),
        Some("/Users/ada/Library/Application Support/bruhs-ai/knowledge-attachments/k.pdf")
    );
    assert_eq!(
        rewrite_path("/home/ada/src/app", &rules).as_deref(),
        Some("/Users/ada/src/app")
    );
    assert_eq!(rewrite_path("/home/adam/src", &rules), None);
    assert_eq!(rewrite_path("see /home/ada/src", &rules), None);
    assert!(rewrite_rules(&mac, &mac).is_empty());
    let mut doc = json!({"project_path": "/home/ada/src/app", "/home/ada/k": 1, "n": [{"cwd": "/Volumes/Work/repo"}, {"cwd": "/tmp/x"}]});
    assert_eq!(rewrite_json(&mut doc, &rules), 2);
    assert_eq!(doc["project_path"], "/Users/ada/src/app");
    assert!(doc.get("/Users/ada/k").is_some());
    let mut outside = BTreeSet::new();
    collect_outside(&doc, &rules, &mut outside);
    assert_eq!(outside.into_iter().collect::<Vec<_>>(), ["/Volumes/Work"]);
}

/// Ruling F8: two roots onto one, and one root onto one.
#[test]
fn rewrite_rules_merge_two_roots_onto_one() {
    let (linux, mac) = (linux(), mac());
    let rules = rewrite_rules(&mac, &linux);
    assert_unique_from(&rules);
    assert_eq!(
        rewrite_path(
            "/Users/ada/Library/Application Support/bruhs-ai/delivery/journal.json",
            &rules
        )
        .as_deref(),
        Some("/home/ada/.local/share/bruhs-ai/delivery/journal.json")
    );
    assert_eq!(
        rewrite_path(
            "/Users/ada/Library/Application Support/dev.bruhs.bruhs-ai/server",
            &rules
        )
        .as_deref(),
        Some("/home/ada/.local/share/bruhs-ai/server")
    );
    let other = RootsInfo {
        home: "/home/bo".into(),
        core: "/home/bo/.local/share/bruhs-ai".into(),
        desktop: "/home/bo/.local/share/bruhs-ai".into(),
    };
    let rules = rewrite_rules(&linux, &other);
    assert_unique_from(&rules);
    assert_eq!(rules.len(), 2, "{rules:?}");
    assert_eq!(
        rewrite_path("/home/ada/.local/share/bruhs-ai/delivery", &rules).as_deref(),
        Some("/home/bo/.local/share/bruhs-ai/delivery")
    );
}

#[test]
fn outside_paths_are_capped_and_skip_system_folders() {
    let rules = rewrite_rules(&linux(), &mac());
    let mut outside = BTreeSet::new();
    collect_outside(
        &json!({"cwd": [
            "/dev/null",
            "/private/tmp/x/y",
            "/var/folders/ab/T",
            "/proc/1/fd",
            "/usr",
            "/a/b\nc"
        ]}),
        &rules,
        &mut outside,
    );
    assert!(outside.is_empty(), "{outside:?}");
    let many: Vec<String> = (0..30).map(|n| format!("/Volumes/V{n}/x")).collect();
    collect_outside(&json!({ "project_path": many }), &rules, &mut outside);
    assert_eq!(outside.len(), 20);
    let mut none = BTreeSet::new();
    collect_outside(&json!({"cwd": "/Volumes/Work/repo"}), &[], &mut none);
    assert!(none.is_empty());
}

/// Minor 3: a `.`, `..` or empty component can't hide a path behind a
/// rule's prefix or a system folder.
#[test]
fn irregular_paths_are_flagged_whole() {
    let rules = rewrite_rules(&linux(), &mac());
    let mut outside = BTreeSet::new();
    collect_outside(
        &json!({"cwd": [
            "/home/ada/../../Volumes/x",
            "/tmp/../Volumes/y",
            "//host/x",
            "/Volumes/./z",
            "/home/ada/src/",
            "/Volumes/Work/",
        ]}),
        &rules,
        &mut outside,
    );
    assert_eq!(
        outside.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "//host/x",
            "/Volumes/./z",
            "/Volumes/Work",
            "/home/ada/../../Volumes/x",
            "/tmp/../Volumes/y",
        ]
    );
}

/// Minor 7: a side that isn't absolute, or holds a control character,
/// makes no rule.
#[test]
fn rewrite_rules_need_absolute_sides() {
    let relative = RootsInfo {
        home: "a".into(),
        core: "a/x".into(),
        desktop: "a/x".into(),
    };
    assert!(rewrite_rules(&relative, &mac()).is_empty());
    let mut broken = linux();
    broken.home = "/home/ada\n".into();
    let rules = rewrite_rules(&broken, &mac());
    assert!(
        rules.iter().all(|rule| rule.from != "/home/ada\n"),
        "{rules:?}"
    );
    assert_eq!(rewrite_path("/home/ada/src", &rules), None);
    assert!(rewrite_path("/home/ada/.local/share/bruhs-ai/server", &rules).is_some());
}

/// D10 ruling: only the known path fields are read, so routes and other
/// strings that look like paths never reach the preview.
#[test]
fn outside_paths_come_only_from_path_fields() {
    let rules = rewrite_rules(&linux(), &mac());
    let mut outside = BTreeSet::new();
    let record = json!({
        "path": "/api/events",
        "url": "/api/events/stream",
        "/Volumes/Key/x": 1,
        "text": "/Volumes/Notes/x",
        "call": {"method": "GET", "path": "/api/events"},
        "items": ["/Volumes/Loose/x"],
        "work": {"cwd": "/Volumes/Work/repo"},
        "meeting": {"audio_path": "/Volumes/Rec/m1.wav"},
    });
    collect_outside(&record, &rules, &mut outside);
    assert_eq!(
        outside.iter().map(String::as_str).collect::<Vec<_>>(),
        ["/Volumes/Rec", "/Volumes/Work"]
    );
    assert!(!outside.contains("/api/events"));
    let mut cells = BTreeSet::new();
    collect_outside_in("project_path", &json!("/srv/repos/app"), &rules, &mut cells);
    collect_outside_in("summary", &json!("/api/events"), &rules, &mut cells);
    collect_outside_in(
        "metadata",
        &json!({"cwd": "/opt/work/x"}),
        &rules,
        &mut cells,
    );
    assert_eq!(
        cells.iter().map(String::as_str).collect::<Vec<_>>(),
        ["/opt/work", "/srv/repos"]
    );
    assert!(path_field("cwd") && !path_field("path"));
    assert!(path_field("worktreePath") && path_field("connection_path"));
}

/// Import batches are machine-local and short-lived (Imports D16): a
/// backup never takes `<core>/imports`, and a restore refuses it.
#[test]
fn backup_leaves_out_imports() {
    assert!(EXCLUDED_TOP.contains(&"imports"));
    assert_eq!(excluded("imports", true), Excluded::Always);
    assert_eq!(excluded("imports/a1/batch.json", false), Excluded::Always);
    for path in ["core/imports/x", "desktop/imports/x", "core/Imports/x"] {
        assert_eq!(safe_entry_path(path), Err(UNSAFE_ENTRY), "{path}");
    }
}

/// The server's per-launch owner token (BNLE-91) is machine-local and
/// stale once the server restarts: a backup never takes `<core>/owner`,
/// and a restore neither carries nor moves it.
#[test]
fn backup_leaves_out_the_owner_token() {
    assert!(EXCLUDED_TOP.contains(&"owner"));
    assert_eq!(excluded("owner", true), Excluded::Always);
    assert_eq!(excluded("owner/server-3001", false), Excluded::Always);
    for path in ["core/owner/server-3001", "core/Owner/x"] {
        assert_eq!(safe_entry_path(path), Err(UNSAFE_ENTRY), "{path}");
    }
}
