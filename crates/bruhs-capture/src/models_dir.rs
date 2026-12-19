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

    #[expect(
        clippy::disallowed_methods,
        reason = "bruhs-capture does not depend on bruhs-core"
    )]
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
mod tests;
