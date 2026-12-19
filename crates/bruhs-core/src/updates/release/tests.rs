use super::*;

#[test]
fn a_translated_install_requests_the_native_update_zip() {
    let release = serde_json::json!({
        "tag_name": "v0.2.0",
        "assets": [
            {"name": "Bruhs-macOS-arm64.zip", "browser_download_url": "native"},
            {"name": "Bruhs-macOS-x86_64.zip", "browser_download_url": "intel"}
        ]
    });
    for (binary, translated, expected) in [
        ("x86_64", true, "native"),
        ("x86_64", false, "intel"),
        ("aarch64", false, "native"),
    ] {
        let target = target_arch(binary, translated);
        assert_eq!(
            parse_latest(&release, Some(&release_asset_names(target).1))
                .unwrap()
                .asset_url
                .as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn latest_release_json_is_read_for_this_arch() {
    let json = serde_json::json!({
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/bruhs-dev/bruhs-ai/releases/tag/v0.2.0",
        "assets": [
            {"name": "Bruhs-macOS-arm64.dmg", "browser_download_url": "https://x/dmg"},
            {"name": "Bruhs-macOS-arm64.zip", "browser_download_url": "https://x/zip"},
            {"name": "SHA256SUMS", "browser_download_url": "https://x/sums"}
        ]
    });
    let latest = parse_latest(&json, Some("Bruhs-macOS-arm64.zip")).unwrap();
    assert_eq!(latest.version, "0.2.0");
    assert_eq!(latest.asset_url.as_deref(), Some("https://x/zip"));
    assert_eq!(latest.checksums_url.as_deref(), Some("https://x/sums"));
    assert_eq!(
        parse_latest(&json, Some("Bruhs-macOS-x86_64.zip"))
            .unwrap()
            .asset_url,
        None
    );
    assert!(parse_latest(&serde_json::json!({"tag_name": "nightly"}), None).is_err());
}

#[test]
fn release_assets_are_matched_by_platform() {
    let json = serde_json::json!({
        "tag_name": "v0.4.0",
        "assets": [
            {"name": "Bruhs-Windows-x64-Setup.exe", "browser_download_url": "https://x/setup"},
            {"name": "Bruhs-Linux-x64.deb", "browser_download_url": "https://x/deb"}
        ]
    });
    for (package, url) in [
        (UpdatePackage::WindowsInstaller, "https://x/setup"),
        (UpdatePackage::DebianPackage, "https://x/deb"),
    ] {
        let release = parse_latest(&json, Some(package.asset_name())).unwrap();
        assert_eq!(release.asset_url.as_deref(), Some(url));
    }
    assert!(parse_latest(&json, None).unwrap().asset_url.is_none());
}

async fn package_fixture_url(bytes: &'static [u8]) -> String {
    use tokio::io::AsyncReadExt as _;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 1024];
        assert!(stream.read(&mut request).await.unwrap() > 0);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(header.as_bytes()).await.unwrap();
        stream.write_all(bytes).await.unwrap();
    });
    format!("http://{address}/update")
}

#[tokio::test]
async fn a_package_is_published_only_after_checksum_verification() {
    let directory = bruhs_os::temp::tempdir().unwrap();
    let package = UpdatePackage::WindowsInstaller;
    let bytes = b"release artifact";
    let mut release = ReleaseUpdate {
        current_version: "0.3.0".into(),
        latest_version: Some("0.4.0".into()),
        release_url: None,
        download_url: Some(package_fixture_url(bytes).await),
        sha256: Some("0".repeat(64)),
    };
    let error = download_package(&release, package, directory.path(), |_| {})
        .await
        .unwrap_err();
    assert!(error.contains("checksum"), "{error}");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);

    release.download_url = Some(package_fixture_url(bytes).await);
    release.sha256 = Some(format!("{:x}", Sha256::digest(bytes)));
    let mut stages = Vec::new();
    let path = download_package(&release, package, directory.path(), |step| {
        stages.push(step)
    })
    .await
    .unwrap();
    assert_eq!(stages.last(), Some(&StageProgress::Verifying));
    assert_eq!(
        path.file_name().unwrap(),
        "Bruhs-v0.4.0-Windows-x64-Setup.exe"
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    release.download_url = Some(package_fixture_url(bytes).await);
    let duplicate_path = download_package(&release, package, directory.path(), |_| {})
        .await
        .unwrap();
    assert_eq!(
        duplicate_path.file_name().unwrap(),
        "Bruhs-v0.4.0-2-Windows-x64-Setup.exe"
    );
    assert_eq!(std::fs::read(&duplicate_path).unwrap(), bytes);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 2);
    #[cfg(windows)]
    {
        let mut zone = path.into_os_string();
        zone.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(PathBuf::from(zone))
            .unwrap()
            .contains("ZoneId=3"));
    }
}

#[test]
fn nightly_feed_compares_prerelease_versions_and_skips_other_tracks_and_drafts() {
    assert_eq!(
        UpdateTrack::for_installed("1.3.0-nightly.2"),
        UpdateTrack::Nightly
    );
    assert_eq!(UpdateTrack::for_installed("1.3.0"), UpdateTrack::Stable);
    assert_eq!(UpdateTrack::for_installed(""), UpdateTrack::Stable);
    let mut releases = serde_json::json!([
        {"tag_name":"v1.3.0-nightly.11","draft":false,"prerelease":true},
        {"tag_name":"v1.3.0-nightly.2","draft":false,"prerelease":true},
        {"tag_name":"v1.3.0-beta.7","draft":false,"prerelease":true},
        {"tag_name":"v2.0.0-nightly.1","draft":true,"prerelease":true},
        {"tag_name":"nightly","draft":false,"prerelease":true},
        {"tag_name":"v1.2.0","draft":false,"prerelease":false}
    ]);
    let selected = nightly_candidate(&releases).unwrap();
    assert_eq!(
        parse_latest(selected, None).unwrap().version,
        "1.3.0-nightly.11"
    );
    releases.as_array_mut().unwrap().push(serde_json::json!({
        "tag_name":"v1.3.0", "draft":false, "prerelease":false
    }));
    assert_eq!(nightly_candidate(&releases).unwrap()["tag_name"], "v1.3.0");
    assert!(nightly_candidate(&serde_json::json!([])).is_err());
}

#[test]
fn the_swap_script_waits_restores_and_quotes() {
    let staged = Path::new("/Applications/.bruhs-update/unpacked/Bruhs.app");
    let script = swap_script(
        42,
        Path::new("/Applications/Bruhs.app"),
        staged,
        Path::new("/Applications/.bruhs-update"),
        &verify_command(staged, "KW4434WNW9"),
    );
    assert!(script.starts_with("while kill -0 42 "));
    assert!(
        script.contains("if ! /usr/bin/codesign --verify --deep --strict '-R=anchor apple generic")
    );
    assert!(script.contains(
        r#"leaf[subject.OU] = "KW4434WNW9"' '/Applications/.bruhs-update/unpacked/Bruhs.app'"#
    ));
    assert!(script
        .contains("/bin/mv '/Applications/Bruhs.app' '/Applications/.bruhs-update/previous.app'"));
    assert!(script.contains(
        "elif /bin/mv '/Applications/.bruhs-update/previous.app' '/Applications/Bruhs.app'; then"
    ));
    assert!(script.ends_with("/usr/bin/open '/Applications/Bruhs.app'\n"));
    let odd = swap_script(
        1,
        Path::new("/x/it's.app"),
        Path::new("/y"),
        Path::new("/z"),
        "true",
    );
    assert!(odd.contains(r"'/x/it'\''s.app'"));
}

/// The swap really moves bundles and restores on failure.
#[test]
fn the_swap_script_moves_the_bundle() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let app = dir.path().join("Bruhs.app");
    let stage = dir.path().join(".bruhs-update");
    let staged = stage.join("unpacked/Bruhs.app");
    std::fs::create_dir_all(app.join("Contents")).unwrap();
    std::fs::write(app.join("Contents/v"), "old").unwrap();
    std::fs::create_dir_all(staged.join("Contents")).unwrap();
    std::fs::write(staged.join("Contents/v"), "new").unwrap();
    // u32::MAX is no live pid, so the wait ends at once; skip `open`.
    let record = dir.path().join("state/update.install");
    let run = |verify: &str| {
        let script =
            swap_script(u32::MAX, &app, &staged, &stage, verify).replace("/usr/bin/open ", "true ");
        let stdout = restart_record(&record, "0.5.0", "0.6.0").unwrap();
        assert!(
            FailedRestart::parse(&std::fs::read_to_string(&record).unwrap(), "0.5.0", true)
                .unwrap()
                .message
                .contains("stopped")
        );
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .stdout(stdout)
            .status()
            .unwrap()
            .success()
    };
    let failure = || FailedRestart::read(&record, "0.5.0").unwrap().message;
    assert!(!run("false"));
    let first = FailedRestart::read(&record, "0.5.0").unwrap();
    assert!(first.first_launch && first.message.contains("signature"));
    assert!(!FailedRestart::read(&record, "0.5.0").unwrap().first_launch);
    assert!(!stage.exists());
    // A failure moving the candidate into place restores the old bundle.
    std::fs::create_dir(&stage).unwrap();
    assert!(!run("true"));
    assert!(failure().contains("Finder"));
    assert_eq!(
        std::fs::read_to_string(app.join("Contents/v")).unwrap(),
        "old"
    );
    std::fs::create_dir_all(staged.join("Contents")).unwrap();
    std::fs::write(staged.join("Contents/v"), "new").unwrap();
    // A blocked first rename leaves the original bundle in place as well.
    std::fs::write(stage.join("previous.app"), b"blocked").unwrap();
    assert!(!run("true"));
    assert!(failure().contains("Finder"));
    assert_eq!(
        std::fs::read_to_string(app.join("Contents/v")).unwrap(),
        "old"
    );
    std::fs::remove_file(stage.join("previous.app")).unwrap();
    assert!(run("true"));
    assert!(FailedRestart::read(&record, "0.6.0").is_none());
    assert_eq!(
        std::fs::read_to_string(app.join("Contents/v")).unwrap(),
        "new"
    );
    assert!(!stage.exists());
}

#[test]
fn only_a_well_formed_team_id_is_read() {
    let out = "Executable=/x\nAuthority=Developer ID Application: A (KW4434WNW9)\nTeamIdentifier=KW4434WNW9\n";
    assert_eq!(parse_team(out).as_deref(), Some("KW4434WNW9"));
    assert_eq!(parse_team("TeamIdentifier=not set\n"), None);
    assert_eq!(parse_team("TeamIdentifier=AB\"; x\n"), None);
    assert_eq!(parse_team("Signature=adhoc\n"), None);
}

#[test]
fn the_requirement_pins_apple_developer_id_and_the_team() {
    let requirement = developer_id_requirement("KW4434WNW9");
    assert!(requirement.starts_with("=anchor apple generic and "));
    assert!(requirement.contains("certificate 1[field.1.2.840.113635.100.6.2.6] exists"));
    assert!(requirement.contains("certificate leaf[field.1.2.840.113635.100.6.1.13] exists"));
    assert!(requirement.ends_with(r#"certificate leaf[subject.OU] = "KW4434WNW9""#));
}
