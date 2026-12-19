use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[tokio::test]
#[ignore = "network: downloads the 30 MB speaker model; cargo test -p bruhs-capture fresh_install_downloads_the_pinned_speaker_model -- --ignored"]
async fn fresh_install_downloads_the_pinned_speaker_model() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = ModelStore::new(root.path().to_path_buf());
    let path = store.ensure_sherpa_speaker(|_, _| {}).await.unwrap();
    assert_eq!(
        std::fs::metadata(path).unwrap().len(),
        SHERPA_SPEAKER_MODEL_BYTES
    );
}

#[tokio::test]
#[ignore = "manual optimized cached-model verification timing; cargo test -p bruhs-capture --release --locked model_checksum_action_cost -- --ignored --nocapture"]
async fn model_checksum_action_cost() {
    use std::io::{Seek, SeekFrom, Write};
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("synthetic-model.bin");
    let bytes = vec![b'A'; 64 * 1024 * 1024];
    let len = u64::try_from(bytes.len()).unwrap();
    // Independently verified with Python hashlib, not computed by this backend.
    let expected = "dbfaca2662cb70b69dfefd5ac95d1f54a73663092d46cefdc9609dc695a12c98";
    std::fs::write(&path, bytes).unwrap();
    let mut samples = Vec::new();
    for iteration in 0..9 {
        let started = std::time::Instant::now();
        let cached = file_matches(&path, expected, len, None).await.unwrap();
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        assert!(matches!(cached, Cached::Valid(_)));
        if iteration >= 2 {
            samples.push(elapsed);
        }
    }
    let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.seek(SeekFrom::End(-1)).unwrap();
    file.write_all(b"B").unwrap();
    drop(file);
    assert!(matches!(
        file_matches(&path, expected, len, None).await.unwrap(),
        Cached::Corrupt
    ));
    println!(
        "MODEL_CHECKSUM_COST {}",
        serde_json::json!({
            "bytes": len, "samples_ms": samples, "tail_corruption_rejected": true,
        })
    );
}

struct Host {
    url: String,
    hits: Arc<AtomicUsize>,
    release: Arc<tokio::sync::Semaphore>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A local model host serving `body`. Each request waits for a permit on
/// `release`, so a test can hold a download open.
async fn host(body: Vec<u8>, permits: usize) -> Host {
    let hits = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(tokio::sync::Semaphore::new(permits));
    let (seen, gate) = (hits.clone(), release.clone());
    let app = axum::Router::new().route(
        "/model.bin",
        axum::routing::get(move || {
            let (seen, gate, body) = (seen.clone(), gate.clone(), body.clone());
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
                gate.acquire().await.unwrap().forget();
                body
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/model.bin", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Host {
        url,
        hits,
        release,
        task,
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "bruhs-capture does not depend on bruhs-core"
)]
fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn artifact(url: &str, body: &[u8]) -> ModelArtifact {
    ModelArtifact {
        file: Path::new("nested").join("model.bin"),
        url: url.into(),
        sha256: sha256_hex(body),
        len: body.len() as u64,
    }
}

fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn published_digests_are_pinned_for_every_model() {
    for model in WhisperModel::all() {
        let artifact = ModelArtifact::whisper(*model);
        assert_eq!(artifact.sha256.len(), 64, "{model:?}");
        assert!(artifact.len > 0);
        assert!(artifact.url.ends_with(artifact.file.to_str().unwrap()));
    }
    let sherpa = ModelArtifact::sherpa_speaker();
    assert_eq!(sherpa.sha256.len(), 64);
    assert_eq!(
        sherpa.file,
        Path::new("sherpa").join(SHERPA_SPEAKER_MODEL_FILENAME)
    );
}

#[test]
fn model_paths_live_under_the_store_directory() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = ModelStore::new(root.path().join("models"));
    let base = store.path(&ModelArtifact::whisper(WhisperModel::BaseEn));
    assert_eq!(base, root.path().join("models/ggml-base.en.bin"));
    let small = store.path(&ModelArtifact::whisper(WhisperModel::SmallEn));
    assert_ne!(base, small);
    assert_eq!(
        store.path(&ModelArtifact::sherpa_speaker()),
        root.path()
            .join("models/sherpa")
            .join(SHERPA_SPEAKER_MODEL_FILENAME)
    );
    assert!(!root.path().join("models").exists(), "paths are pure");
}

#[tokio::test]
async fn verified_download_is_installed_atomically() {
    let body = b"synthetic model weights".to_vec();
    let host = host(body.clone(), usize::MAX >> 4).await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = ModelStore::with_client(root.path().to_path_buf(), client());
    let progress = Arc::new(AtomicUsize::new(0));
    let seen = progress.clone();
    let path = store
        .ensure(&artifact(&host.url, &body), move |done, total| {
            assert_eq!(total, Some(23));
            seen.store(usize::try_from(done).unwrap(), Ordering::SeqCst);
        })
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), body);
    assert_eq!(progress.load(Ordering::SeqCst), body.len());
    assert_eq!(leftovers(path.parent().unwrap()), ["model.bin"]);
    // Cached and verified: no second request.
    store
        .ensure(&artifact(&host.url, &body), |_, _| {})
        .await
        .unwrap();
    assert_eq!(host.hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn checksum_or_length_mismatch_never_installs_the_file() {
    let body = b"tampered model weights".to_vec();
    let host = host(body.clone(), usize::MAX >> 4).await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = ModelStore::with_client(root.path().to_path_buf(), client());

    let mut wrong_hash = artifact(&host.url, &body);
    wrong_hash.sha256 = sha256_hex(b"the published weights");
    let error = store.ensure(&wrong_hash, |_, _| {}).await.unwrap_err();
    assert!(matches!(error, ModelError::Checksum { .. }), "{error}");

    let mut wrong_length = artifact(&host.url, &body);
    wrong_length.len += 1;
    let error = store.ensure(&wrong_length, |_, _| {}).await.unwrap_err();
    assert!(matches!(error, ModelError::Length { .. }), "{error}");

    let dir = root.path().join("nested");
    assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
}

#[tokio::test]
async fn corrupt_cached_model_is_replaced() {
    let body = b"good weights".to_vec();
    let host = host(body.clone(), usize::MAX >> 4).await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = ModelStore::with_client(root.path().to_path_buf(), client());
    let artifact = artifact(&host.url, &body);
    let path = store.path(&artifact);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Same length, different bytes: a partial overwrite or bit rot.
    std::fs::write(&path, b"evil weights").unwrap();
    store.ensure(&artifact, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), body);
    assert_eq!(host.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_replacement_during_verification_cannot_inherit_the_digest() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("model.bin");
    std::fs::write(&path, b"original").unwrap();
    let file = std::fs::File::open(&path).unwrap();
    let stamp = FileStamp::read(&file.metadata().unwrap()).unwrap();
    stamp.check_unchanged(&file, &path).unwrap();
    let replacement = root.path().join("replacement");
    std::fs::write(&replacement, b"changed").unwrap();
    std::fs::rename(replacement, &path).unwrap();
    assert!(stamp.check_unchanged(&file, &path).is_err());
}

#[tokio::test]
async fn warm_cache_rechecks_replacements_truncation_and_the_expected_digest() {
    let bytes = b"good weights";
    let server = host(bytes.to_vec(), usize::MAX >> 4).await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = ModelStore::with_client(root.path().to_owned(), client());
    let mut model = artifact(&server.url, bytes);
    let path = store.path(&model);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    store.ensure(&model, |_, _| {}).await.unwrap();
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);

    let replacement = path.with_extension("new");
    std::fs::write(&replacement, b"bad! weights").unwrap();
    std::fs::rename(replacement, &path).unwrap();
    store.ensure(&model, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);

    std::fs::write(&path, b"short").unwrap();
    store.ensure(&model, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(server.hits.load(Ordering::SeqCst), 2);

    model.sha256 = sha256_hex(b"next weights");
    assert!(matches!(
        store.ensure(&model, |_, _| {}).await,
        Err(ModelError::Checksum { .. })
    ));
    assert_eq!(server.hits.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn cancelled_install_keeps_destination_locked_until_worker_exits() {
    let slot: ModelSlot = Arc::default();
    let (started, running) = tokio::sync::oneshot::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    let install = update_model(slot.clone().lock_owned().await, move || {
        started.send(()).unwrap();
        paused.recv_timeout(Duration::from_secs(10)).unwrap();
        Ok(())
    });
    // Drop the request future as soon as its blocking worker starts.
    tokio::select! {
        result = running => result.unwrap(),
        _ = install => panic!("install finished before the worker was released"),
    }
    assert!(slot.try_lock().is_err());
    resume.send(()).unwrap();
    drop(
        tokio::time::timeout(Duration::from_secs(5), slot.lock())
            .await
            .unwrap(),
    );
}

#[tokio::test]
async fn concurrent_ensures_download_once() {
    let body = b"shared weights".to_vec();
    let host = host(body.clone(), 0).await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = Arc::new(ModelStore::with_client(root.path().to_path_buf(), client()));
    let artifact = artifact(&host.url, &body);
    let first = tokio::spawn({
        let (store, artifact) = (store.clone(), artifact.clone());
        async move { store.ensure(&artifact, |_, _| {}).await }
    });
    // Wait until the first download is in flight, then start the second.
    while host.hits.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    let second = tokio::spawn({
        let (store, artifact) = (store.clone(), artifact.clone());
        async move { store.ensure(&artifact, |_, _| {}).await }
    });
    host.release.add_permits(2);
    let (first, second) = (
        first.await.unwrap().unwrap(),
        second.await.unwrap().unwrap(),
    );
    assert_eq!(first, second);
    assert_eq!(std::fs::read(&first).unwrap(), body);
    assert_eq!(host.hits.load(Ordering::SeqCst), 1);
}
