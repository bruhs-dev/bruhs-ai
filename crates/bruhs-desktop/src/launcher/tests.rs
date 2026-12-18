use super::*;
#[test]
fn installation_is_idempotent_and_preserves_an_existing_command() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let exe = tmp.path().join("app");
    std::fs::write(&exe, b"fixture").unwrap();
    let exe = exe.canonicalize().unwrap();
    let bin = tmp.path().join("bin");
    let dirs = vec![bin.clone()];
    assert!(matches!(
        configure_at(&exe, &bin, &dirs, false).unwrap(),
        Status::Available(_)
    ));
    assert!(matches!(
        configure_at(&exe, &bin, &dirs, true).unwrap(),
        Status::Installed(_, true)
    ));
    let Status::Installed(command, true) = configure_at(&exe, &bin, &dirs, true).unwrap() else {
        panic!("Missing launcher")
    };
    std::fs::remove_file(&command).unwrap();
    std::fs::write(&command, b"another program").unwrap();
    assert!(matches!(
        configure_at(&exe, &bin, &dirs, true).unwrap(),
        Status::Occupied(_)
    ));
    assert_eq!(std::fs::read(command).unwrap(), b"another program");
}
