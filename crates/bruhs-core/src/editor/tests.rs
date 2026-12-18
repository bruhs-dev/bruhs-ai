use super::*;

#[cfg(unix)]
#[test]
fn discovery_and_launch_skip_non_executable_files() {
    let editor = EditorDefinition {
        commands: &["/etc/passwd", "/bin/sh"],
        ..*editor_by_id("zed").unwrap()
    };
    let launcher = editor_cli(&editor).unwrap();
    assert_eq!(launcher, Path::new("/bin/sh"));
    assert_eq!(
        launch_command(&editor, "/project", None),
        Some(("/bin/sh".to_owned(), vec!["/project".to_owned()]))
    );
}

/// Editor CLIs (`code`, `zed`, `open`) exit quickly after handing off;
/// without a wait they stayed behind as zombies.
#[test]
fn launched_processes_are_reaped() {
    let mut command = std::process::Command::new("/bin/sh");
    command.args(["-c", "exit 7"]);
    let waiter = spawn_reaped(command).unwrap().unwrap();
    let status = waiter.join().unwrap().unwrap();
    assert_eq!(status.code(), Some(7));
}

#[test]
fn the_system_terminal_opens_at_the_folder() {
    let (program, args) = system_terminal_command("/tmp/proj");
    if cfg!(target_os = "macos") {
        assert_eq!(program, "open");
        assert_eq!(args, vec!["-a", "Terminal", "/tmp/proj"]);
    } else {
        assert_eq!(program, "x-terminal-emulator");
        assert_eq!(args.last().map(String::as_str), Some("/tmp/proj"));
    }
}

#[test]
fn unknown_editor_is_rejected() {
    assert!(matches!(
        open_in_editor("emacs-of-doom", Path::new("/tmp"), None),
        Err(EditorError::UnknownEditor)
    ));
}
