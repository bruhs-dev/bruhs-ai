use super::*;

#[test]
fn tokens_are_random_hex_that_parse_back_and_never_print() {
    let first = OwnerToken::generate();
    let second = OwnerToken::generate();
    assert_ne!(first, second);
    assert_eq!(OwnerToken::parse(first.as_str()), Some(first.clone()));
    assert_eq!(
        OwnerToken::parse(&format!("{}\n", first.as_str())),
        Some(first.clone())
    );
    assert!(!format!("{first:?}").contains(first.as_str()));
    for bad in [
        String::new(),
        first.as_str()[1..].to_string(),
        format!("{}0", first.as_str()),
        first.as_str().to_uppercase(),
        format!("Bearer {}", first.as_str()),
    ] {
        assert_eq!(OwnerToken::parse(&bad), None, "{bad:?}");
    }
}

#[test]
fn comparison_requires_the_exact_token() {
    let token = OwnerToken::generate();
    assert!(token.matches(token.as_str().as_bytes()));
    let mut wrong = token.as_str().as_bytes().to_vec();
    wrong[63] ^= 1;
    assert!(!token.matches(&wrong));
    assert!(!token.matches(&wrong[..63]));
    assert!(!token.matches(b""));
}

#[cfg(unix)]
#[test]
fn the_file_is_owner_only_replaced_and_read_back() {
    use std::os::unix::fs::PermissionsExt;
    let root = bruhs_os::temp::tempdir().unwrap();
    let dir = root.path().join(DIR);
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = dir.join("server-3001");
    let first = OwnerToken::generate();
    first.write_to(&path).unwrap();
    let second = OwnerToken::generate();
    second.write_to(&path).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&path), mode(&dir)), (0o600, 0o700));
    assert_eq!(read(&path), Some(second));
    assert_eq!(read(&dir.join("missing")), None);
    std::fs::write(&path, "not a token").unwrap();
    assert_eq!(read(&path), None);
}

#[test]
fn only_a_loopback_http_base_with_a_port_gets_a_token_file() {
    for base in [
        "http://127.0.0.1:3001",
        "http://localhost:3001/",
        "http://[::1]:4001",
    ] {
        assert!(
            token_file_for_base(base).is_some() || default_dir().is_none(),
            "{base}"
        );
    }
    for base in [
        "https://127.0.0.1:3001",
        "http://example.com:3001",
        "http://127.0.0.2:3001",
        "http://bruhs.localhost:3001",
        "http://127.0.0.1",
        "not a url",
    ] {
        assert_eq!(token_file_for_base(base), None, "{base}");
    }
}
