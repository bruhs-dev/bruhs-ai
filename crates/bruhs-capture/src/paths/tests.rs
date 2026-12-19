use super::*;

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn meeting_identity_rejects_paths_and_accepts_existing_opaque_ids() {
    for invalid in [
        "",
        ".",
        "..",
        "../outside",
        "/absolute",
        "a/b",
        "a\\b",
        "a\0b",
        "a b",
        "a.jsonl",
        "%2f",
        "é",
        "🔒",
    ] {
        assert_eq!(
            validate_meeting_id(invalid).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput,
            "{invalid:?}"
        );
    }
    assert!(validate_meeting_id(&"a".repeat(129)).is_err());
    for valid in [
        "existing-meeting_01",
        "ABC123",
        "00000000-0000-0000-0000-000000000000",
    ] {
        validate_meeting_id(valid).unwrap();
    }
    validate_meeting_id(&"a".repeat(128)).unwrap();
}

#[test]
fn every_public_capture_path_rejects_traversal_before_filesystem_access() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let data = DataRoot::at(root.path().join("data"));
    let outside = root.path().join("must-not-be-created");
    let absolute = outside.to_str().unwrap();
    let constructors: &[fn(&DataRoot, &str) -> std::io::Result<PathBuf>] = &[
        DataRoot::mic_wav_path,
        DataRoot::sys_wav_path,
        DataRoot::mixed_wav_path,
        DataRoot::segments_jsonl_path,
        DataRoot::centroids_path,
        DataRoot::ocr_path,
        DataRoot::ensure_meeting_dir,
    ];
    for constructor in constructors {
        let error = constructor(&data, absolute).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(
            !outside.exists(),
            "path constructor created an absolute caller path"
        );
    }
    assert!(!root.path().join("data").exists());
}

/// Path builders used to `create_dir_all` as a side effect, which is how
/// tests (and `GET /ocr`, `GET /centroids`) littered the real audio dir.
#[test]
fn path_builders_are_pure() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let data = DataRoot::at(root.path().join("data"));
    let id = "synthetic-meeting";
    let paths = [
        data.mic_wav_path(id).unwrap(),
        data.sys_wav_path(id).unwrap(),
        data.mixed_wav_path(id).unwrap(),
        data.segments_jsonl_path(id).unwrap(),
        data.centroids_path(id).unwrap(),
        data.ocr_path(id).unwrap(),
    ];
    for path in &paths {
        assert!(path.starts_with(root.path().join("data").join("audio")));
        assert!(path.to_string_lossy().contains(id));
    }
    assert!(!root.path().join("data").exists(), "no directory created");
}

#[test]
fn meeting_files_keep_their_existing_names() {
    let data = DataRoot::at("/synthetic-root");
    let audio = Path::new("/synthetic-root/audio");
    assert_eq!(
        data.mic_wav_path("m-1").unwrap(),
        audio.join("m-1/m-1.mic.wav")
    );
    assert_eq!(
        data.sys_wav_path("m-1").unwrap(),
        audio.join("m-1/m-1.sys.wav")
    );
    assert_eq!(
        data.mixed_wav_path("m-1").unwrap(),
        audio.join("m-1/m-1.mixed.wav")
    );
    assert_eq!(
        data.segments_jsonl_path("m-1").unwrap(),
        audio.join("m-1.jsonl")
    );
    assert_eq!(
        data.centroids_path("m-1").unwrap(),
        audio.join("m-1/m-1.centroids.json")
    );
    assert_eq!(
        data.ocr_path("m-1").unwrap(),
        audio.join("m-1/m-1.ocr.json")
    );
    assert_eq!(
        data.recovery_db_path(),
        Path::new("/synthetic-root/capture/recovery.sqlite3")
    );
    assert_eq!(data.models_dir(), Path::new("/synthetic-root/models"));
    assert_eq!(
        data.token_path(),
        Path::new("/synthetic-root/capture/daemon-token")
    );
}

#[test]
fn default_root_is_the_app_support_directory() {
    let root = DataRoot::from_project_dirs().expect("ProjectDirs should resolve");
    assert!(root.audio_dir().is_absolute());
    assert!(root.audio_dir().ends_with("audio"));
}

#[cfg(unix)]
#[test]
fn writers_create_private_directories_and_files() {
    use std::os::unix::fs::PermissionsExt;
    let root = bruhs_os::temp::tempdir().unwrap();
    let data = DataRoot::at(root.path());
    // An audio directory left world-readable by an earlier build is tightened.
    std::fs::create_dir(data.audio_dir()).unwrap();
    std::fs::set_permissions(data.audio_dir(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let dir = data.ensure_meeting_dir("m-1").unwrap();
    assert_eq!(mode(&data.audio_dir()), 0o700);
    assert_eq!(mode(&dir), 0o700);

    let wav = data.mic_wav_path("m-1").unwrap();
    drop(create_private_file(&wav).unwrap());
    assert_eq!(mode(&wav), 0o600);
    // A reused file is tightened too.
    std::fs::set_permissions(&wav, std::fs::Permissions::from_mode(0o644)).unwrap();
    drop(create_private_file(&wav).unwrap());
    assert_eq!(mode(&wav), 0o600);

    let jsonl = data.segments_jsonl_path("m-1").unwrap();
    drop(append_private_file(&jsonl).unwrap());
    assert_eq!(mode(&jsonl), 0o600);

    let ocr = data.ocr_path("m-1").unwrap();
    write_private_atomic(&ocr, b"[]").unwrap();
    assert_eq!(mode(&ocr), 0o600);
    assert_eq!(std::fs::read(&ocr).unwrap(), b"[]");
}
