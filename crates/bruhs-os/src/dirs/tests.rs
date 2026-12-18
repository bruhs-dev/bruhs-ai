use super::*;

#[test]
fn resolves_on_a_desktop_host() {
    let base = BaseDirs::new().expect("home directory");
    assert!(base.home_dir().is_absolute());
    let project = ProjectDirs::from("dev", "bruhs", "bruhs-ai").expect("project dirs");
    assert!(project.data_local_dir().starts_with(base.data_local_dir()));
    assert_eq!(home_dir().as_deref(), Some(base.home_dir()));
    assert_eq!(
        UserDirs::new().expect("user dirs").home_dir(),
        base.home_dir()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_project_is_bundle_style() {
    let project = ProjectDirs::from("dev", "bruhs", "bruhs-ai").expect("project dirs");
    assert!(project
        .data_local_dir()
        .ends_with("Library/Application Support/dev.bruhs.bruhs-ai"));
}
