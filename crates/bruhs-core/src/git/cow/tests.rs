use super::*;

/// A configured `web/node_modules` must not follow a committed `web`
/// symlink out of the worktree.
#[cfg(unix)]
#[test]
fn symlinked_parents_are_refused() {
    let base = bruhs_os::temp::tempdir().unwrap();
    std::fs::create_dir_all(base.path().join("real/node_modules")).unwrap();
    std::os::unix::fs::symlink("/tmp", base.path().join("web")).unwrap();
    assert!(inside_without_symlinks(base.path(), "real/node_modules"));
    assert!(inside_without_symlinks(base.path(), "node_modules"));
    assert!(!inside_without_symlinks(base.path(), "web/node_modules"));
    assert!(!inside_without_symlinks(
        base.path(),
        "missing/node_modules"
    ));
}

#[test]
fn build_dirs_sit_beside_manifests_and_skip_output_folders() {
    let tracked = [
        "Cargo.toml",
        "crates/a/Cargo.toml",
        "package.json",
        "web/package.json",
        "web/node_modules/pkg/package.json",
        "target/debug/Cargo.toml",
        "README.md",
    ]
    .map(String::from);
    assert_eq!(
        detect_build_dirs(&tracked, &["vendor/bundle", "web/node_modules"]),
        [
            ("crates/a/target".to_string(), BuildDirKind::Cargo),
            ("node_modules".to_string(), BuildDirKind::Node),
            ("target".to_string(), BuildDirKind::Cargo),
            ("web/node_modules".to_string(), BuildDirKind::Node),
            ("vendor/bundle".to_string(), BuildDirKind::Configured),
        ]
    );
}

/// A worktree on another branch whose lockfile or manifest moved on gets
/// no `node_modules`, so it never runs against stale dependencies.
#[test]
fn node_modules_needs_matching_manifest_and_lockfiles() {
    let (root, dest) = (
        bruhs_os::temp::tempdir().unwrap(),
        bruhs_os::temp::tempdir().unwrap(),
    );
    let write = |base: &Path, file: &str, text: &str| {
        let path = base.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for base in [root.path(), dest.path()] {
        write(base, "pnpm-lock.yaml", "lock: 1\n");
        write(base, "web/package.json", "{}\n");
    }
    assert!(node_inputs_match(
        root.path(),
        dest.path(),
        "web/node_modules"
    ));

    write(dest.path(), "pnpm-lock.yaml", "lock: 2\n");
    assert!(!node_inputs_match(
        root.path(),
        dest.path(),
        "web/node_modules"
    ));
    write(dest.path(), "pnpm-lock.yaml", "lock: 1\n");

    write(root.path(), "web/package-lock.json", "{}\n");
    assert!(!node_inputs_match(
        root.path(),
        dest.path(),
        "web/node_modules"
    ));
}
