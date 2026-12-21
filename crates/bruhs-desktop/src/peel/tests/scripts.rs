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

#[test]
fn thread_details_scripts_cancelling_a_queued_start_never_creates_a_pty() {
    isolated_window(
        "tests::scripts::thread_details_scripts_cancelling_a_queued_start_never_creates_a_pty",
        |home, _, app| {
            let runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .max_blocking_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let (send, recv) = std::sync::mpsc::sync_channel(0);
            let (ready, wait) = std::sync::mpsc::sync_channel(0);
            let blocked = runtime.spawn_blocking(move || {
                ready.send(()).unwrap();
                recv.recv_timeout(Duration::from_secs(15)).unwrap();
            });
            wait.recv_timeout(Duration::from_secs(15)).unwrap();
            let mut events = app.terminals().subscribe();
            let launch = terminal::launcher(runtime.handle().clone(), app.terminals().clone());
            let shell = launch(bruhs_peel::terminal::Location {
                cwd: Some(home.join("project").to_str().unwrap().into()),
                cols: 80,
                rows: 24,
                script: Some("pwd".into()),
                ..Default::default()
            });
            drop(shell);
            let drained = runtime.spawn_blocking(|| {});
            send.send(()).unwrap();
            runtime.block_on(blocked).unwrap();
            runtime.block_on(drained).unwrap();
            assert!(
                matches!(
                    events.try_recv(),
                    Err(tokio::sync::broadcast::error::TryRecvError::Empty)
                ),
                "cancelled script still started a PTY"
            );
            assert!(app.terminals().list().is_empty());
        },
    );
}
