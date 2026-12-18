use super::*;
use std::time::{Duration, Instant};

fn wait_for(mut check: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn drain_events(rx: &mut broadcast::Receiver<TerminalEvent>) -> Vec<TerminalEvent> {
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        out.push(ev);
    }
    out
}

fn sh_spec(dir: &Path) -> TerminalSpec {
    TerminalSpec {
        cwd: Some(dir.to_path_buf()),
        cols: Some(80),
        rows: Some(24),
        ..TerminalSpec::default()
    }
}

/// Spawn `argv` (instead of the user's login shell) in a temp dir.
fn spawn(manager: &TerminalManager, argv: &[&str]) -> TerminalInfo {
    let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
    manager
        .create_with_program(sh_spec(&std::env::temp_dir()), Some(&argv))
        .expect("spawn")
}

#[test]
fn scrollback_keeps_the_tail() {
    let mut sb = Scrollback::new(8);
    sb.push(b"abcdef");
    sb.push(b"ghij");
    assert_eq!(sb.snapshot(), b"cdefghij");
    sb.push(b"0123456789abcdefXYZ");
    assert_eq!(sb.snapshot(), b"bcdefXYZ");
    assert_eq!(sb.len(), 8);
    assert!(!sb.is_empty());
}

#[test]
fn pick_shell_falls_back_to_an_existing_binary() {
    let picked = pick_shell(Some("/definitely/not/a/shell"));
    assert!(picked.is_file(), "{picked:?} should exist");
    assert_eq!(pick_shell(picked.to_str()), picked);
}

#[test]
fn missing_cwd_is_an_error() {
    let manager = TerminalManager::new();
    let err = manager
        .create(TerminalSpec {
            cwd: Some(PathBuf::from("/definitely/not/here")),
            ..TerminalSpec::default()
        })
        .unwrap_err();
    assert!(matches!(err, TerminalError::MissingCwd(_)), "{err}");
    assert!(manager.list().is_empty());
}

#[cfg(unix)]
#[test]
fn prefilled_shell_waits_for_enter() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let manager = TerminalManager::new();
    let spec = sh_spec(dir.path());
    assert!(manager
        .create_prefilled(spec.clone(), "echo execute\r")
        .is_err());
    assert!(manager.list().is_empty());

    let command = "printf 'bruhs-setup-%s\\n' 42";
    let info = manager.create_prefilled(spec, command).unwrap();
    let replay = || String::from_utf8_lossy(&manager.attach(&info.id).unwrap().replay).into_owned();
    wait_for(|| replay().contains(command), "prefilled input");
    assert!(!replay().contains("bruhs-setup-42"));
    manager.write(&info.id, b"\r").unwrap();
    wait_for(
        || replay().contains("bruhs-setup-42"),
        "output after pressing Enter",
    );
    assert!(manager.close(&info.id));
}

#[test]
fn output_survives_detach_and_replays_on_attach() {
    let dir = std::env::temp_dir();
    let manager = TerminalManager::new();
    let mut events = manager.subscribe();
    let info = manager
        .create_with_program(sh_spec(&dir), Some(&["/bin/sh".to_string()]))
        .expect("spawn sh");
    assert_eq!(info.cols, 80);
    assert_eq!(manager.list().len(), 1);
    assert!(matches!(
        drain_events(&mut events).as_slice(),
        [TerminalEvent::Created(_)]
    ));

    // A first client attaches, writes a command, and walks away.
    let first = manager.attach(&info.id).expect("attach");
    drop(first);
    manager
        .write(&info.id, b"echo bruhs-$((40+2))\n")
        .expect("write");

    // Later, a fresh client gets the earlier output back as replay.
    let mut seen = String::new();
    wait_for(
        || {
            let att = manager.attach(&info.id).expect("attach again");
            seen = String::from_utf8_lossy(&att.replay).into_owned();
            seen.contains("bruhs-42")
        },
        "echo output in the replay",
    );

    // Streaming continues after the replay.
    let mut live = manager.attach(&info.id).expect("attach live");
    manager.write(&info.id, b"echo more-$((1+1))\n").unwrap();
    let mut streamed = Vec::new();
    wait_for(
        || {
            while let Ok(chunk) = live.output.try_recv() {
                streamed.extend_from_slice(&chunk);
            }
            String::from_utf8_lossy(&streamed).contains("more-2")
        },
        "live output",
    );

    // Resize is accepted; the shell exiting removes the session.
    manager.resize(&info.id, 100, 30).expect("resize");
    manager.write(&info.id, b"exit\n").unwrap();
    wait_for(|| manager.list().is_empty(), "session to go away");
    wait_for(
        || {
            drain_events(&mut events)
                .iter()
                .any(|e| matches!(e, TerminalEvent::Exited { id } if *id == info.id))
        },
        "Exited event",
    );
    assert!(matches!(
        manager.attach(&info.id),
        Err(TerminalError::NotFound(_))
    ));
}

#[test]
fn close_kills_and_forgets() {
    let manager = TerminalManager::new();
    let mut events = manager.subscribe();
    let info = spawn(&manager, &["/bin/sh"]);
    assert!(manager.get(&info.id).is_some());
    assert!(manager.close(&info.id));
    assert!(!manager.close(&info.id));
    assert!(manager.list().is_empty());
    wait_for(
        || {
            drain_events(&mut events)
                .iter()
                .any(|e| matches!(e, TerminalEvent::Closed { id } if *id == info.id))
        },
        "Closed event",
    );
    // The reader thread must not also report Exited for a closed session.
    std::thread::sleep(Duration::from_millis(200));
    assert!(!drain_events(&mut events)
        .iter()
        .any(|e| matches!(e, TerminalEvent::Exited { .. })));
    assert!(matches!(
        manager.write(&info.id, b"x"),
        Err(TerminalError::NotFound(_))
    ));
}

/// A shell that is not reading its input used to block `write` (and the
/// tokio worker or UI thread calling it) once the PTY buffer filled.
#[test]
fn write_never_blocks_when_the_program_is_not_reading() {
    let manager = TerminalManager::new();
    // In raw mode with no reader the PTY input queue fills and master
    // writes block (canonical mode may discard overflow instead).
    let info = spawn(&manager, &["/bin/sh", "-c", "stty raw -echo; sleep 60"]);
    let chunk = vec![b'x'; INPUT_CHUNK_BYTES];
    let started = Instant::now();
    let mut full = false;
    // Far more than the PTY buffer plus the whole input queue.
    for _ in 0..(INPUT_QUEUE_CHUNKS * 4) {
        match manager.write(&info.id, &chunk) {
            Ok(()) => {}
            Err(TerminalError::InputBacklogFull(id)) => {
                assert_eq!(id, info.id);
                full = true;
                break;
            }
            Err(other) => panic!("unexpected error: {other}"),
        }
    }
    assert!(full, "the input queue never reported back-pressure");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "writes blocked for {:?}",
        started.elapsed()
    );
    // All-or-nothing: an oversized write is refused whole.
    assert!(matches!(
        manager.write(
            &info.id,
            &vec![b'y'; INPUT_CHUNK_BYTES * (INPUT_QUEUE_CHUNKS + 1)]
        ),
        Err(TerminalError::InputBacklogFull(_))
    ));
    assert!(manager.close(&info.id));
}

/// `close` used to SIGHUP, sleep through portable-pty's grace period,
/// SIGKILL and `wait()` inline, on async paths and the UI thread.
#[test]
fn close_does_not_wait_for_a_stubborn_child() {
    let manager = TerminalManager::new();
    let info = spawn(
        &manager,
        &["/bin/sh", "-c", "trap '' HUP; while :; do sleep 1; done"],
    );
    // Let the trap install before closing.
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    assert!(manager.close(&info.id));
    let took = started.elapsed();
    assert!(took < Duration::from_millis(150), "close took {took:?}");
    assert!(manager.get(&info.id).is_none());
}

#[test]
fn generated_ids_are_unique() {
    // Ids are generated; two sessions never share one.
    let manager = TerminalManager::new();
    let a = spawn(&manager, &["/bin/sh"]);
    let b = spawn(&manager, &["/bin/sh"]);
    assert_ne!(a.id, b.id);
    assert_eq!(manager.list().len(), 2);
    assert!(manager.close(&a.id));
    assert!(manager.close(&b.id));
}
