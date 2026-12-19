use super::*;

#[test]
fn dispatch_waits_for_source_readiness_without_a_periodic_timer() {
    let (mut write, read) = UnixStream::pair().unwrap();
    let waiter = EventWaiter::new().unwrap();
    let ready = waiter
        .wait(PollSpec {
            descriptors: vec![libc::pollfd {
                fd: read.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            }],
            timeout_ms: -1,
        })
        .unwrap();
    assert!(matches!(
        ready.try_recv(),
        Err(async_channel::TryRecvError::Empty)
    ));
    write.write_all(&[1]).unwrap();
    ready.recv_blocking().unwrap().unwrap();
}

#[test]
fn dropping_the_last_host_cancels_an_indefinite_source_wait() {
    let waiter = EventWaiter::new().unwrap();
    let ready = waiter
        .wait(PollSpec {
            descriptors: Vec::new(),
            timeout_ms: -1,
        })
        .unwrap();
    drop(waiter);
    assert!(ready.recv_blocking().is_err());
}

#[test]
fn source_deadlines_wake_without_input() {
    let waiter = EventWaiter::new().unwrap();
    let ready = waiter
        .wait(PollSpec {
            descriptors: Vec::new(),
            timeout_ms: 0,
        })
        .unwrap();
    ready.recv_blocking().unwrap().unwrap();
}
