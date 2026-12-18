use super::{fast_forward_clean_default, fetch_project_remote};
use std::{fs, path::Path, process::Command};
fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(cwd)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.test",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[tokio::test]
async fn auto_pull_advances_only_the_clean_default_checkout() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let origin = dir.path().join("origin");
    fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "-b", "main"]);
    fs::write(origin.join("file"), "first").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-m", "initial"]);
    git(dir.path(), &["clone", "origin", "copy"]);
    let copy = dir.path().join("copy");
    fs::write(origin.join("file"), "second").unwrap();
    git(&origin, &["commit", "-am", "next"]);
    fetch_project_remote(&copy).await.unwrap();
    git(&copy, &["switch", "-c", "work", "--track", "origin/main"]);
    assert!(!fast_forward_clean_default(&copy).await.unwrap());
    git(&copy, &["switch", "main"]);
    fs::write(copy.join("local"), "in progress").unwrap();
    assert!(!fast_forward_clean_default(&copy).await.unwrap());
    fs::remove_file(copy.join("local")).unwrap();
    assert!(fast_forward_clean_default(&copy).await.unwrap());
    assert_eq!(fs::read_to_string(copy.join("file")).unwrap(), "second");
    fs::write(copy.join("local"), "local commit").unwrap();
    git(&copy, &["add", "."]);
    git(&copy, &["commit", "-m", "local"]);
    fs::write(origin.join("file"), "third").unwrap();
    git(&origin, &["commit", "-am", "divergence"]);
    fetch_project_remote(&copy).await.unwrap();
    assert!(!fast_forward_clean_default(&copy).await.unwrap());
    assert_eq!(fs::read_to_string(copy.join("file")).unwrap(), "second");
}
