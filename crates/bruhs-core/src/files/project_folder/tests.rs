use super::*;

#[test]
fn project_folder_creation_is_confined_to_home_and_can_be_retried() {
    let fixture = bruhs_os::temp::tempdir().unwrap();
    let home = fixture.path().join("home");
    fs::create_dir(&home).unwrap();
    let project = home.join("work/new-project");
    let created = create_project_folder(&project, &home).unwrap();
    assert_eq!(created, fs::canonicalize(&project).unwrap());
    assert_eq!(create_project_folder(&project, &home).unwrap(), created);
    let outside = fixture.path().join("outside/project");
    assert_eq!(
        create_project_folder(&outside, &home).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(!outside.exists());
}
