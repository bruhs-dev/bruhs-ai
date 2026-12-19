use super::*;

#[test]
fn tokens_are_random_hex_of_the_client_shape() {
    let first = DaemonToken::generate();
    let second = DaemonToken::generate();
    assert_ne!(first.as_str(), second.as_str());
    assert_eq!(
        bruhs_models::capture_auth::parse_token(first.as_str()),
        Some(first.as_str())
    );
    assert!(!format!("{first:?}").contains(first.as_str()));
}

#[test]
fn comparison_requires_the_exact_token() {
    let token = DaemonToken::generate();
    assert!(token.matches(token.as_str().as_bytes()));
    let mut wrong = token.as_str().as_bytes().to_vec();
    wrong[63] ^= 1;
    assert!(!token.matches(&wrong));
    assert!(!token.matches(&wrong[..63]));
    assert!(!token.matches(b""));
}

#[cfg(unix)]
#[test]
fn token_file_is_owner_only_and_replaced_on_relaunch() {
    use std::os::unix::fs::PermissionsExt;
    let root = bruhs_os::temp::tempdir().unwrap();
    let data = DataRoot::at(root.path());
    let path = data.token_path();
    let first = DaemonToken::generate();
    first.write_to(&path, &data).unwrap();
    let second = DaemonToken::generate();
    second.write_to(&path, &data).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), second.as_str());
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
}

/// `BRUHS_CAPTURE_TOKEN_FILE=~/token` must not chmod `$HOME`, and
/// `/tmp/token` must not fail on a directory the user cannot chmod: an
/// existing directory outside the daemon's own keeps its mode.
#[cfg(unix)]
#[test]
fn token_file_in_an_existing_foreign_directory_leaves_its_mode() {
    use std::os::unix::fs::PermissionsExt;
    let root = bruhs_os::temp::tempdir().unwrap();
    let data = DataRoot::at(root.path().join("app"));
    let home = root.path().join("home");
    std::fs::create_dir(&home).unwrap();
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = home.join("token");
    let token = DaemonToken::generate();
    token.write_to(&path, &data).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), token.as_str());
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(&home), 0o755, "an existing directory is left alone");

    // Missing directories on the way to the file are created owner-only.
    let nested = home.join("new").join("dir").join("token");
    token.write_to(&nested, &data).unwrap();
    assert_eq!(mode(&home.join("new")), 0o700);
    assert_eq!(mode(&home.join("new").join("dir")), 0o700);
    assert_eq!(mode(&home), 0o755);
}

/// The daemon's own capture directory, left world-readable by an earlier
/// build, is still tightened.
#[cfg(unix)]
#[test]
fn default_token_directory_is_tightened() {
    use std::os::unix::fs::PermissionsExt;
    let root = bruhs_os::temp::tempdir().unwrap();
    let data = DataRoot::at(root.path());
    let path = data.token_path();
    let dir = path.parent().unwrap();
    std::fs::create_dir(dir).unwrap();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    DaemonToken::generate().write_to(&path, &data).unwrap();
    let mode = std::fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}
