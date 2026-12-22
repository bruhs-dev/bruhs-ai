use super::private_work;

#[test]
fn crew_private_work_requires_an_owned_real_folder_for_the_selected_bruh() {
    let root = bruhs_os::temp::tempdir().expect("isolated root");
    let home = root.path().canonicalize().expect("resolved home");
    let db = home.join("synthetic.db");
    std::fs::write(&db, []).expect("database marker");
    let tree = home.join("bruhs/ada");
    let folder = tree.join("work");
    std::fs::create_dir_all(&folder).expect("synthetic work");
    assert!(!private_work(&db, "ada", &folder));
    let marker = tree.join(".bruhs-owned");
    std::fs::write(&marker, "other").expect("foreign marker");
    assert!(!private_work(&db, "ada", &folder));
    std::fs::write(&marker, "ada").expect("owned marker");
    assert!(private_work(&db, "ada", &folder));
    assert!(!private_work(&db, "sol", &folder));
    assert!(!private_work(&db, "ada", &home));
    #[cfg(unix)]
    {
        std::fs::remove_dir(&folder).expect("replace synthetic work");
        std::os::unix::fs::symlink(&home, &folder).expect("linked work");
        assert!(!private_work(&db, "ada", &folder));
    }
}
