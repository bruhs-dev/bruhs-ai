//! Locate, download and verify the models the daemon runs. Each
//! `WhisperModel` variant maps to its own file, URL and published SHA-256 via
//! `WhisperModel::descriptor()`; the sherpa speaker-embedding model is pinned
//! below. Models are cached under the data root so switching variants does
//! not re-download.
//!
//! A model is only ever installed by an atomic rename after its length and
//! SHA-256 match, so a native parser never loads a truncated or tampered file.
//! Concurrent requests for the same file download it once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bruhs_models::WhisperModel;
use futures_util::StreamExt as _;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

pub const SHERPA_SPEAKER_MODEL_FILENAME: &str = "3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx";
/// Pinned to a Hugging Face commit, not a moving release asset: on 2026-11-19
/// upstream replaced the GitHub `speaker-recongition-models` asset with a
/// re-exported file (`98daf9bc…`, one byte longer) whose embeddings differ by up
/// to 0.147, which would stop new recordings matching voices already enrolled.
pub const SHERPA_SPEAKER_MODEL_URL: &str =
    "https://huggingface.co/csukuangfj/speaker-embedding-models/resolve/0743f301363dec56491a490f6d6cbc9d67f9a3bf/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx";
/// SHA-256 and length of [`SHERPA_SPEAKER_MODEL_URL`], checked by downloading
/// that revision on 2026-12-04 (the same bytes GitHub served until 2026-11-19).
const SHERPA_SPEAKER_MODEL_SHA256: &str =
    "357a834f702b80161e5b981182c038e18553c1f2ca752ed6cec2052365d4129b";
const SHERPA_SPEAKER_MODEL_BYTES: u64 = 29_596_978;

/// A model is a large download over a possibly slow link: no overall
/// deadline, but a stalled connection fails instead of hanging forever.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const HASH_BUFFER_BYTES: usize = 1 << 20;

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("http client unavailable: {0}")]
    Client(#[source] Arc<reqwest::Error>),
    #[error("network: {0}")]
    Network(#[from] reqwest::Error),
    #[error("http {0}")]
    Status(u16),
    #[error("download size mismatch: expected {expected} bytes, got {actual}")]
    Length { expected: u64, actual: u64 },
    #[error("download checksum mismatch: expected sha256 {expected}, got {actual}")]
    Checksum { expected: String, actual: String },
    #[error("model worker stopped: {0}")]
    Worker(#[from] tokio::task::JoinError),
}

/// One downloadable file and the bytes it must contain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelArtifact {
    /// Path under the models directory.
    pub file: PathBuf,
    pub url: String,
    /// Lowercase hex SHA-256.
    pub sha256: String,
    pub len: u64,
}

impl ModelArtifact {
    pub fn whisper(model: WhisperModel) -> Self {
        let descriptor = model.descriptor();
        Self {
            file: PathBuf::from(descriptor.filename),
            url: descriptor.url.into(),
            sha256: descriptor.sha256.into(),
            len: descriptor.size_bytes,
        }
    }

    pub fn sherpa_speaker() -> Self {
        Self {
            file: Path::new("sherpa").join(SHERPA_SPEAKER_MODEL_FILENAME),
            url: SHERPA_SPEAKER_MODEL_URL.into(),
            sha256: SHERPA_SPEAKER_MODEL_SHA256.into(),
            len: SHERPA_SPEAKER_MODEL_BYTES,
        }
    }
}

type SharedClient = OnceLock<Result<reqwest::Client, Arc<reqwest::Error>>>;
type ModelSlot = Arc<tokio::sync::Mutex<Option<VerifiedFile>>>;
type ModelGuard = tokio::sync::OwnedMutexGuard<Option<VerifiedFile>>;

/// Once scheduled, a blocking filesystem mutation can outlive a cancelled
/// request. Transfer the destination lock to the worker until it is done.
async fn update_model(
    mut guard: ModelGuard,
    update: impl FnOnce() -> std::io::Result<()> + Send + 'static,
) -> Result<ModelGuard, ModelError> {
    tokio::task::spawn_blocking(move || {
        *guard = None;
        update()?;
        Ok(guard)
    })
    .await?
}

// Keep the pin and the file version together under the per-destination lock.
// A path alone can outlive both an artifact revision and its installed bytes.
struct VerifiedFile {
    sha256: String,
    stamp: FileStamp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    created: u64,
}

impl FileStamp {
    fn read(meta: &std::fs::Metadata) -> std::io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt as _;

        if !meta.is_file() {
            return Err(std::io::Error::other(
                "Expected a regular cached model file",
            ));
        }
        Ok(Self {
            len: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            created: meta.creation_time(),
        })
    }

    fn check_unchanged(self, file: &std::fs::File, path: &Path) -> std::io::Result<()> {
        // Catch both writes to the open file and replacement of its directory entry.
        if self != Self::read(&file.metadata()?)?
            || self != Self::read(&std::fs::symlink_metadata(path)?)?
        {
            return Err(std::io::Error::other(
                "Model changed during verification. Retry the operation.",
            ));
        }
        Ok(())
    }
}

/// The model cache. One per daemon (it lives in `CaptureState`).
pub struct ModelStore {
    dir: PathBuf,
    pub meeting_inference: tokio::sync::RwLock<()>,
    client: SharedClient,
    /// One async lock per destination: concurrent `ensure` calls for the same
    /// file wait for a single download instead of racing.
    locks: Mutex<HashMap<PathBuf, ModelSlot>>,
}

impl ModelStore {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            meeting_inference: Default::default(),
            client: OnceLock::new(),
            locks: Mutex::new(HashMap::new()),
        }
    }

    #[cfg(test)]
    fn with_client(dir: PathBuf, client: reqwest::Client) -> Self {
        let store = Self::new(dir);
        // A fresh OnceLock is empty, so this cannot fail.
        let _ = store.client.set(Ok(client));
        store
    }

    pub fn path(&self, artifact: &ModelArtifact) -> PathBuf {
        self.dir.join(&artifact.file)
    }

    fn client(&self) -> Result<&reqwest::Client, ModelError> {
        self.client
            .get_or_init(|| {
                reqwest::Client::builder()
                    .connect_timeout(CONNECT_TIMEOUT)
                    .read_timeout(READ_TIMEOUT)
                    .build()
                    .map_err(Arc::new)
            })
            .as_ref()
            .map_err(|error| ModelError::Client(Arc::clone(error)))
    }

    fn lock_for(&self, path: &Path) -> ModelSlot {
        let mut locks = self
            .locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(locks.entry(path.to_path_buf()).or_default())
    }

    /// The Whisper model, downloading and verifying it first if needed.
    /// `progress` receives `(bytes_downloaded, total)`.
    pub async fn ensure_whisper(
        &self,
        model: WhisperModel,
        progress: impl Fn(u64, Option<u64>) + Send,
    ) -> Result<PathBuf, ModelError> {
        self.ensure(&ModelArtifact::whisper(model), progress).await
    }

    /// Stage a private snapshot so later changes to an external model cannot change
    /// what the native decoder loads. The source stays owned by the caller.
    pub async fn import_whisper(
        &self,
        model: WhisperModel,
        source: PathBuf,
    ) -> Result<(), ModelError> {
        let artifact = ModelArtifact::whisper(model);
        let dest = self.path(&artifact);
        let mut verified = self.lock_for(&dest).lock_owned().await;
        tokio::task::spawn_blocking(move || -> Result<(), ModelError> {
            use std::io::{self, Read};
            // A blocking import can outlive its caller. Keep the lock through persist.
            *verified = None;
            if !source.is_absolute() {
                return Err(io::Error::other("Enter an absolute path on the capture host.").into());
            }
            let source = if source.is_dir() {
                source.join(&artifact.file)
            } else {
                source
            };
            let metadata = std::fs::metadata(&source)?;
            if !metadata.is_file() {
                return Err(io::Error::other("Choose a regular model file.").into());
            }
            if metadata.len() != artifact.len {
                return Err(ModelError::Length {
                    expected: artifact.len,
                    actual: metadata.len(),
                });
            }
            let dir = dest.parent().expect("model cache directory");
            std::fs::create_dir_all(dir)?;
            let mut staged = bruhs_os::temp::NamedTempFile::new_in(dir)?;
            let mut input = std::fs::File::open(source)?.take(artifact.len + 1);
            let mut hasher = Sha256::new();
            let mut buffer = vec![0; HASH_BUFFER_BYTES];
            let mut length = 0;
            loop {
                let n = input.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(staged.as_file_mut(), &buffer[..n])?;
                hasher.update(&buffer[..n]);
                length += n as u64;
            }
            if length != artifact.len {
                return Err(ModelError::Length {
                    expected: artifact.len,
                    actual: length,
                });
            }
            let actual = hex(&hasher.finalize());
            if actual != artifact.sha256 {
                return Err(ModelError::Checksum {
                    expected: artifact.sha256,
                    actual,
                });
            }
            staged.as_file().sync_all()?;
            staged.persist(&dest).map_err(|e| e.error)?;
            drop(verified);
            Ok(())
        })
        .await??;
        Ok(())
    }

    /// Remove only a catalog file, serialized with all downloads and verification.
    pub async fn remove_whisper(&self, model: WhisperModel) -> Result<(), ModelError> {
        let path = self.path(&ModelArtifact::whisper(model));
        let slot = self.lock_for(&path);
        drop(
            update_model(
                slot.lock_owned().await,
                move || match std::fs::remove_file(path) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    other => other,
                },
            )
            .await?,
        );
        Ok(())
    }

    /// The sherpa speaker-embedding model (see [`Self::ensure_whisper`]).
    pub async fn ensure_sherpa_speaker(
        &self,
        progress: impl Fn(u64, Option<u64>) + Send,
    ) -> Result<PathBuf, ModelError> {
        self.ensure(&ModelArtifact::sherpa_speaker(), progress)
            .await
    }

    /// Return the cached, verified file for `artifact`, replacing a missing or
    /// corrupt one with a verified download.
    pub async fn ensure(
        &self,
        artifact: &ModelArtifact,
        progress: impl Fn(u64, Option<u64>) + Send,
    ) -> Result<PathBuf, ModelError> {
        let path = self.path(artifact);
        let mut verified = self.lock_for(&path).lock_owned().await;
        match file_matches(&path, &artifact.sha256, artifact.len, verified.take()).await? {
            Cached::Valid(version) => {
                *verified = Some(version);
                return Ok(path);
            }
            Cached::Corrupt => {
                tracing::warn!(
                    "cached model {} failed verification; downloading it again",
                    path.display()
                );
                let invalid = path.clone();
                verified = update_model(verified, move || std::fs::remove_file(invalid)).await?;
            }
            Cached::Missing => {}
        }
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let staged = download_verified(
            self.client()?,
            &artifact.url,
            &path,
            &artifact.sha256,
            artifact.len,
            progress,
        )
        .await?;
        let dest = path.clone();
        verified =
            update_model(verified, move || staged.persist(dest).map_err(|e| e.error)).await?;
        // Verify the installed file before caching its version. Stamping whatever
        // happens to be at the path after a rename could bless unrelated bytes.
        let Cached::Valid(version) =
            file_matches(&path, &artifact.sha256, artifact.len, None).await?
        else {
            return Err(std::io::Error::other("Installed model failed verification").into());
        };
        *verified = Some(version);
        drop(verified);
        Ok(path)
    }
}

enum Cached {
    Missing,
    Corrupt,
    Valid(VerifiedFile),
}

/// Compare a cached file against its expected length and SHA-256.
async fn file_matches(
    path: &Path,
    sha256: &str,
    len: u64,
    previous: Option<VerifiedFile>,
) -> Result<Cached, ModelError> {
    let path = path.to_path_buf();
    let expected = sha256.to_owned();
    Ok(
        tokio::task::spawn_blocking(move || -> std::io::Result<Cached> {
            use std::io::Read;
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Cached::Missing)
                }
                Err(error) => return Err(error),
            };
            let stamp = FileStamp::read(&metadata)?;
            if stamp.len != len {
                return Ok(Cached::Corrupt);
            }
            // Only reuse the digest where we can check a stable file identity and
            // change time. Other platforms still verify the bytes on every load.
            if let Some(version) =
                previous.filter(|v| cfg!(unix) && v.sha256 == expected && v.stamp == stamp)
            {
                return Ok(Cached::Valid(version));
            }
            let file = std::fs::File::open(&path)?;
            let mut input = (&file).take(len.saturating_add(1));
            let mut hasher = Sha256::new();
            let mut buffer = vec![0; HASH_BUFFER_BYTES];
            loop {
                let read = input.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
            }
            stamp.check_unchanged(&file, &path)?;
            Ok(if hex(&hasher.finalize()) == expected {
                Cached::Valid(VerifiedFile {
                    sha256: expected,
                    stamp,
                })
            } else {
                Cached::Corrupt
            })
        })
        .await??,
    )
}

/// Stage a verified file beside its destination. The caller owns the rename.
async fn download_verified(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    expected_len: u64,
    progress: impl Fn(u64, Option<u64>) + Send,
) -> Result<bruhs_os::temp::TempPath, ModelError> {
    let response = client.get(url).send().await?;
    if !response.status().is_success() {
        return Err(ModelError::Status(response.status().as_u16()));
    }
    if let Some(advertised) = response.content_length() {
        if advertised != expected_len {
            return Err(ModelError::Length {
                expected: expected_len,
                actual: advertised,
            });
        }
    }
    let dir = dest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let (file, temp_path) =
        tokio::task::spawn_blocking(move || bruhs_os::temp::NamedTempFile::new_in(dir))
            .await??
            .into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let written = async {
        let mut hasher = Sha256::new();
        let mut written: u64 = 0;
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            written = written.saturating_add(chunk.len() as u64);
            if written > expected_len {
                return Err(ModelError::Length {
                    expected: expected_len,
                    actual: written,
                });
            }
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            progress(written, Some(expected_len));
        }
        file.flush().await?;
        file.sync_all().await?;
        if written != expected_len {
            return Err(ModelError::Length {
                expected: expected_len,
                actual: written,
            });
        }
        let actual = hex(&hasher.finalize());
        if actual != expected_sha256 {
            return Err(ModelError::Checksum {
                expected: expected_sha256.to_owned(),
                actual,
            });
        }
        Ok(())
    }
    .await;
    drop(file);
    written?;
    Ok(temp_path)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            // Writing to a String cannot fail.
            let _ = write!(out, "{byte:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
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
}
