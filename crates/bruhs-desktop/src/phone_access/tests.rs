use super::*;

#[test]
fn peel_phone_relay_reads_only_bounded_private_files() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("synthetic-token");
    assert!(read_token(temp.path()).is_err());
    assert!(read_token(&path).is_err());
    let valid = "A".repeat(512);
    std::fs::write(&path, format!("{valid}\r\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt};
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_token(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let redirect = temp.path().join("redirect");
        symlink(&path, &redirect).unwrap();
        assert!(read_token(&redirect).is_err());
    }
    assert_eq!(read_token(&path).unwrap(), valid);
    for invalid in [vec![b'A'; 515], vec![0xff], vec![b' '; 32], Vec::new()] {
        std::fs::write(&path, invalid).unwrap();
        assert!(read_token(&path).is_err());
    }
}
