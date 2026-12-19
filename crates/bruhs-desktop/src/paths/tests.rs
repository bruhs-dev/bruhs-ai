use super::{app_data_dir, APP_DIR};

#[test]
fn the_data_dir_is_the_platform_one() {
    let dir = app_data_dir().expect("a home directory in tests");
    assert!(dir.ends_with(APP_DIR));
    #[cfg(target_os = "macos")]
    assert!(
        dir.ends_with("Library/Application Support/bruhs-ai"),
        "macOS keeps the path earlier versions wrote: {}",
        dir.display()
    );
}
