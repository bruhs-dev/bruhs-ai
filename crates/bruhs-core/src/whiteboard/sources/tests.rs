use super::*;
#[test]
fn fingerprints_are_confined_and_change_with_source() {
    let root = bruhs_os::temp::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/a.rs"), "one").unwrap();
    let one = source_fingerprint(root.path(), "src/a.rs").unwrap();
    fs::write(root.path().join("src/a.rs"), "two").unwrap();
    assert_ne!(one, source_fingerprint(root.path(), "src/a.rs").unwrap());
    assert!(source_fingerprint(root.path(), "../outside").is_err());
    #[cfg(unix)]
    {
        let outside = bruhs_os::temp::tempdir().unwrap();
        fs::write(outside.path().join("secret"), "secret").unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).unwrap();
        assert!(source_fingerprint(root.path(), "escape/secret").is_err());
    }
}
