use super::*;

#[cfg(unix)]
#[tokio::test]
async fn oversized_frame_fails_before_a_silent_writer_reaches_eof() {
    let mut command = Command::new("sh");
    command.args(["-c", "printf 123456789; sleep 30"]);
    let mut process = CliProcess::spawn("fixture", &mut command).unwrap();
    let (tx, _rx) = mpsc::channel::<()>(1);
    let result = tokio::time::timeout(EXIT_GRACE, process.next_line_with_limit(&tx, Some(8))).await;
    assert!(matches!(result, Ok(Err(Ending::Failed(message))) if message.contains("frame budget")));
    assert!(process.finish(Ending::ConsumerGone).await.is_none());
}

#[test]
fn stderr_tail_keeps_only_the_most_recent_bytes() {
    let tail = Mutex::new(VecDeque::new());
    push_tail(&tail, &vec![b'a'; STDERR_TAIL_BYTES]);
    push_tail(&tail, b"newest");
    let kept: Vec<u8> = tail.lock().unwrap().iter().copied().collect();
    assert_eq!(kept.len(), STDERR_TAIL_BYTES);
    assert!(kept.ends_with(b"newest"));
    assert!(kept.starts_with(b"aaa"));

    push_tail(&tail, &vec![b'z'; STDERR_TAIL_BYTES * 2]);
    assert!(tail.lock().unwrap().iter().all(|&b| b == b'z'));
}

#[test]
fn failure_display_includes_the_stderr_tail() {
    let failure = ProcessFailure {
        message: "cli exited unsuccessfully (exit status: 3)".into(),
        exit_code: Some(3),
        stderr_tail: "auth expired".into(),
    };
    assert_eq!(
        failure.to_string(),
        "cli exited unsuccessfully (exit status: 3): auth expired"
    );
    let quiet = ProcessFailure {
        stderr_tail: String::new(),
        ..failure
    };
    assert_eq!(
        quiet.to_string(),
        "cli exited unsuccessfully (exit status: 3)"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_a_turn_terminates_its_shell_descendants() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30 & echo $!; wait"]);
    let mut process = CliProcess::spawn("fixture", &mut command).unwrap();
    let (tx, rx) = mpsc::channel::<()>(1);
    let pid = process
        .next_line(&tx)
        .await
        .unwrap_or_else(|_| panic!("missing child pid"));
    let pid: u32 = pid.trim().parse().unwrap();
    drop(rx);
    assert!(process.finish(Ending::ConsumerGone).await.is_none());
    let status = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .await
        .unwrap();
    let state = String::from_utf8_lossy(&status.stdout);
    let stopped = state.trim().is_empty() || state.trim_start().starts_with('Z');
    if !stopped {
        // Clean up the fixture even when the cancellation assertion fails.
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status()
            .await;
    }
    assert!(stopped, "cancelled CLI left child {pid} running: {state}");
}
