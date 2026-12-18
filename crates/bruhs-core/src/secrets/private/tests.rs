use super::*;

#[test]
fn the_private_folders_are_the_vault_and_the_login_stores() {
    let folders = private_folders(Path::new("/Users/a"), Path::new("/data/credentials"), &[]);
    let expected = [
        "/data/credentials",
        "/Users/a/Library/Keychains",
        "/Users/a/Library/Group Containers/2BUA8C4S2C.com.1password",
        "/Users/a/.config/op",
        "/Users/a/.op",
        "/Users/a/.local/share/keyrings",
    ]
    .map(PathBuf::from);
    assert_eq!(folders, expected);
    let named: Vec<_> = folders
        .iter()
        .filter(|folder| deny_rule_may_name(folder))
        .collect();
    assert_eq!(named.len(), 5);
    assert!(!named.contains(&&PathBuf::from("/Users/a/Library/Keychains")));
    assert!(!deny_rule_may_name(Path::new(
        "/private/x/library/KEYCHAINS"
    )));
    assert!(deny_rule_may_name(Path::new("/x/Keychains")));
}

/// Both data roots' `backups` folders join the private folders, and a
/// bruh run's deny rules name each of them (Backup D21). The resolved
/// path check is `reactive::approval`'s test of the same name.
#[test]
fn bruh_runs_are_kept_out_of_backups() {
    let backups = ["/data/core/backups", "/data/desktop/backups"].map(PathBuf::from);
    let folders = private_folders(
        Path::new("/Users/a"),
        Path::new("/data/core/credentials"),
        &backups,
    );
    for folder in &backups {
        assert!(folders.contains(folder), "{folder:?}");
        assert!(deny_rule_may_name(folder), "{folder:?}");
    }
    let named: Vec<_> = folders
        .iter()
        .filter(|folder| deny_rule_may_name(folder))
        .cloned()
        .collect();
    let rules: Vec<String> = crate::agent::hidden_folder_rules(&named).collect();
    for rule in [
        "Read(//data/core/backups/**)",
        "Edit(//data/core/backups/**)",
        "Read(//data/desktop/backups/**)",
        "Edit(//data/desktop/backups/**)",
    ] {
        assert!(rules.iter().any(|have| have == rule), "{rule}");
    }
    // One root (Linux) names its folder once.
    let one = private_folders(
        Path::new("/Users/a"),
        Path::new("/data/credentials"),
        &[
            PathBuf::from("/data/backups"),
            PathBuf::from("/data/backups"),
        ],
    );
    let once = one
        .iter()
        .filter(|folder| **folder == Path::new("/data/backups"))
        .count();
    assert_eq!(once, 1);
    // This account's list names this account's roots.
    if let Some(roots) = crate::backup::Roots::from_env() {
        assert!(vault_private_folders().contains(&roots.core.join("imports")));
        let live = vault_private_folders();
        for root in [
            crate::backup::RootKey::Core,
            crate::backup::RootKey::Desktop,
        ] {
            assert!(live.contains(&roots.backups(root)), "{root:?}");
        }
    }
}

/// `<core>/imports` joins both `backups` folders among the folders a
/// bruh run never reaches (Imports D16), and its deny rules name it.
#[test]
fn the_imports_folder_is_private() {
    let roots = crate::backup::Roots::new(
        PathBuf::from("/Users/a"),
        PathBuf::from("/data/core"),
        PathBuf::from("/data/desktop"),
        PathBuf::from("/config"),
    );
    let data = private_data_folders(&roots);
    assert_eq!(
        data,
        [
            "/data/core/backups",
            "/data/desktop/backups",
            "/data/core/imports",
            // BNLE-91: the server's per-launch owner token.
            "/data/core/owner",
        ]
        .map(PathBuf::from)
    );
    let folders = private_folders(
        Path::new("/Users/a"),
        Path::new("/data/core/credentials"),
        &data,
    );
    assert!(folders.contains(&PathBuf::from("/data/core/imports")));
    assert!(deny_rule_may_name(Path::new("/data/core/imports")));
    assert!(folders.contains(&PathBuf::from("/data/core/owner")));
    assert!(deny_rule_may_name(Path::new("/data/core/owner")));
}
