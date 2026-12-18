use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};

#[tokio::test(start_paused = true)]
async fn permission_is_probed_at_most_once_per_ttl() {
    let probes = Arc::new(AtomicUsize::new(0));
    let seen = probes.clone();
    let cache = PermissionCache::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        PermissionStatus::Granted
    });
    for _ in 0..3 {
        assert_eq!(cache.status().await, PermissionStatus::Granted);
    }
    assert_eq!(probes.load(Ordering::SeqCst), 1);
    tokio::time::advance(PermissionCache::TTL).await;
    assert_eq!(cache.status().await, PermissionStatus::Granted);
    assert_eq!(probes.load(Ordering::SeqCst), 2);
}

/// H10: `/status` used to build a runtime on a new thread and `join()` it
/// inside the async handler, parking a tokio worker for up to 3 s on every
/// poll. The probe now runs on a blocking thread and is abandoned at the
/// timeout while the async task stays free.
#[tokio::test(start_paused = true)]
async fn hung_probe_reads_as_not_determined_after_the_timeout() {
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (started_tx, release_rx) = (Mutex::new(started_tx), Mutex::new(release_rx));
    let cache = Arc::new(PermissionCache::new(move || {
        started_tx.lock().unwrap().send(()).unwrap();
        // Released only at the end of the test.
        release_rx.lock().unwrap().recv().unwrap();
        PermissionStatus::Granted
    }));
    let waiting = tokio::spawn({
        let cache = cache.clone();
        async move { cache.status().await }
    });
    tokio::task::spawn_blocking(move || started_rx.recv().unwrap())
        .await
        .unwrap();
    assert!(!waiting.is_finished());
    tokio::time::advance(PermissionCache::TIMEOUT).await;
    assert_eq!(waiting.await.unwrap(), PermissionStatus::NotDetermined);
    // The timeout result is cached, so a hung probe is not re-spawned on
    // every poll.
    assert_eq!(cache.status().await, PermissionStatus::NotDetermined);
    release_tx.send(()).unwrap();
}
