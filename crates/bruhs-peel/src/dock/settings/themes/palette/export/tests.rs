use super::*;
use std::fs;

#[test]
fn theme_export_replaces_chosen_files_and_rejects_directories_and_aliases() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let existing = dir.path().join("file.json");
    fs::write(&existing, "old").unwrap();
    save(&existing, "new").unwrap();
    assert_eq!(fs::read_to_string(&existing).unwrap(), "new");
    assert!(save(dir.path(), "bad").is_err());
    #[cfg(unix)]
    {
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&existing, &alias).unwrap();
        assert!(save(&alias, "bad").is_err());
        assert_eq!(fs::read_to_string(&existing).unwrap(), "new");
    }
}
