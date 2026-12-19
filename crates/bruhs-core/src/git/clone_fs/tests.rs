use super::*;

#[test]
fn clones_a_tree_with_symlinks_and_refuses_an_existing_destination() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    if !clones_supported(dir.path()) {
        eprintln!("skipped: this filesystem cannot clone");
        return;
    }
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("pkg/bin")).unwrap();
    std::fs::write(src.join("pkg/index.js"), b"module.exports = 1;\n").unwrap();
    std::fs::write(src.join("empty"), b"").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../index.js", src.join("pkg/bin/run")).unwrap();

    let dst = dir.path().join("dst");
    clone_path(&src, &dst).unwrap();
    assert_eq!(
        std::fs::read(dst.join("pkg/index.js")).unwrap(),
        b"module.exports = 1;\n"
    );
    assert_eq!(std::fs::read(dst.join("empty")).unwrap(), b"");
    #[cfg(unix)]
    assert_eq!(
        std::fs::read_link(dst.join("pkg/bin/run")).unwrap(),
        Path::new("../index.js")
    );

    // Writes stay private to each side.
    std::fs::write(dst.join("pkg/index.js"), b"changed\n").unwrap();
    assert_eq!(
        std::fs::read(src.join("pkg/index.js")).unwrap(),
        b"module.exports = 1;\n"
    );

    assert!(clone_path(&src, &dst).is_err());
    assert_eq!(
        std::fs::read(dst.join("pkg/index.js")).unwrap(),
        b"changed\n"
    );
}

/// A failure part-way through a tree with read-only folders still
/// leaves nothing behind.
#[cfg(unix)]
#[test]
fn partial_read_only_trees_are_removed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let partial = dir.path().join("partial");
    std::fs::create_dir_all(partial.join("locked/inner")).unwrap();
    std::fs::write(partial.join("locked/inner/file"), b"x").unwrap();
    for folder in ["locked/inner", "locked"] {
        std::fs::set_permissions(partial.join(folder), std::fs::Permissions::from_mode(0o555))
            .unwrap();
    }
    remove_partial(&partial).unwrap();
    assert!(partial.symlink_metadata().is_err());
}

#[test]
fn a_missing_source_leaves_nothing_behind() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let dst = dir.path().join("dst");
    assert!(clone_path(&dir.path().join("missing"), &dst).is_err());
    assert!(dst.symlink_metadata().is_err());
}
