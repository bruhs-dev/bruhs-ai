use super::*;

#[test]
fn same_network_origin_is_a_local_https_origin() {
    let origin = same_network_origin(CONNECT_PORT).unwrap();
    assert_eq!(origin.scheme(), "https");
    assert_eq!(origin.port(), Some(CONNECT_PORT));
    assert_eq!(origin.path(), "/");
    assert!(origin.host_str().unwrap().ends_with(".local"));
}

#[test]
fn identity_is_created_private_and_reloads_the_same_key() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("mobile/identity.json");
    let first = MobileIdentity::load_or_create(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let again = MobileIdentity::load_or_create(&path).unwrap();
    assert_eq!(first.pin(), again.pin());
    assert_eq!(first.owner(), again.owner());
    assert!(first.0.pin.matches(first.public_key()));
    MobileIdentity::reset(&path).unwrap();
    let fresh = MobileIdentity::load_or_create(&path).unwrap();
    assert_ne!(first.pin(), fresh.pin());
    assert_ne!(first.owner(), fresh.owner());
}

#[test]
fn damaged_or_shared_identity_is_refused_not_replaced() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("mobile/identity.json");
    MobileIdentity::load_or_create(&path).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    file.write_all(b"{\"version\":1}").unwrap();
    drop(file);
    assert!(MobileIdentity::load_or_create(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"{\"version\":1}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        MobileIdentity::reset(&path).unwrap();
        MobileIdentity::load_or_create(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(MobileIdentity::load_or_create(&path).is_err());
    }
}
