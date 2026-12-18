use super::*;

#[test]
fn default_dir_is_absolute_and_scoped_to_the_app() {
    let dir = default_google_calendar_dir().expect("ProjectDirs should resolve in test env");
    assert!(dir.is_absolute(), "{dir:?} should be absolute");
    assert!(dir.ends_with(std::path::PathBuf::from("calendar/google")));
}
