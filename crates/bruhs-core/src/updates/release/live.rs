use super::*;

#[tokio::test]
#[ignore = "needs a signed dist/Bruhs.app and a local server; see the doc comment"]
async fn stage_a_real_signed_update() {
    let app = PathBuf::from(std::env::var("BRUHS_TEST_APP").unwrap());
    let url = std::env::var("BRUHS_TEST_ZIP_URL").unwrap();
    let version = std::env::var("BRUHS_TEST_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let sha = std::env::var("BRUHS_TEST_ZIP_SHA").unwrap();
    // Stage beside a copy, so the build in dist/ stays as it is.
    let dir = bruhs_os::temp::tempdir().unwrap();
    let current = dir.path().join("Bruhs.app");
    assert!(std::process::Command::new("ditto")
        .arg(&app)
        .arg(&current)
        .status()
        .unwrap()
        .success());
    let release = |sha: &str| ReleaseUpdate {
        current_version: "0.0.9".into(),
        latest_version: Some(version.clone()),
        release_url: None,
        download_url: Some(url.clone()),
        sha256: Some(sha.into()),
    };
    let bad = stage_update(&release(&"0".repeat(64)), &current)
        .await
        .unwrap_err();
    assert!(bad.contains("checksum"), "{bad}");
    let mut progress = Vec::new();
    let staged = stage_update_with_progress(&release(&sha), &current, |step| progress.push(step))
        .await
        .unwrap();
    assert_eq!(progress.last(), Some(&StageProgress::Verifying));
    assert!(
        progress.contains(&StageProgress::Downloading(Some(100)))
            || progress.contains(&StageProgress::Downloading(None))
    );
    assert!(progress.windows(2).all(|pair| pair[0] != pair[1]));
    assert!(staged.ends_with("Bruhs.app"), "{}", staged.display());
    assert_eq!(signing_team(&staged).await, signing_team(&app).await);
    // The swap moves it into place.
    let stage = staging_dir(&current).unwrap();
    let team = signing_team(&app).await.unwrap();
    let script = swap_script(
        u32::MAX,
        &current,
        &staged,
        &stage,
        &verify_command(&staged, &team),
    )
    .replace("/usr/bin/open ", "true ");
    let receipt_dir = bruhs_os::temp::tempdir().unwrap();
    let receipt = receipt_dir.path().join("update.install");
    let run = || {
        let output = restart_record(&receipt, "0.0.9", &version).unwrap();
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .stdout(output)
            .status()
            .unwrap()
    };
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let permissions = std::fs::metadata(dir.path()).unwrap().permissions();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root can rename entries even in this folder.
        if std::fs::File::create(dir.path().join("write-probe")).is_err() {
            let result = run();
            std::fs::set_permissions(dir.path(), permissions).unwrap();
            assert!(!result.success());
            assert!(FailedRestart::read(&receipt, "0.0.9")
                .unwrap()
                .message
                .contains("Finder"));
            assert!(current.is_dir() && staged.is_dir());
        } else {
            std::fs::set_permissions(dir.path(), permissions).unwrap();
        }
    }
    assert!(run().success());
    assert!(FailedRestart::read(&receipt, &version).is_none());
    assert!(current.join("Contents/MacOS/bruhs-desktop").is_file());
    assert_eq!(
        bundle_version(&current).await.as_deref(),
        Some(version.as_str())
    );
    assert!(!stage.exists());
}
