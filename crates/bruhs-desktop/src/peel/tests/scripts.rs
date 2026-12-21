use super::*;

#[test]
fn thread_details_scripts_execute_in_the_requested_directory_with_a_real_pty() {
    isolated_window(
        "tests::scripts::thread_details_scripts_execute_in_the_requested_directory_with_a_real_pty",
        |home, runtime, app| {
            let project = home.join("project");
            let launch = terminal::launcher(runtime.handle().clone(), app.terminals().clone());
            let shell = launch(bruhs_peel::terminal::Location {
                cwd: Some(project.to_str().unwrap().into()),
                cols: 80,
                rows: 24,
                script: Some("pwd >> script-result".into()),
                ..Default::default()
            });
            let result = project.join("script-result");
            let until = Instant::now() + Duration::from_secs(10);
            while fs::read_to_string(&result).unwrap_or_default().is_empty() {
                assert!(
                    Instant::now() < until,
                    "script did not run in the selected checkout"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(
                fs::read_to_string(result).unwrap(),
                format!("{}\n", project.display())
            );
            drop(shell);
        },
    );
}
