use super::{owner_path, reject_non_file, SaveError};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};

/// Exclusive ownership of a shared state file for as long as it lives.
///
/// It locks [`owner_path`] (`<file>.owner`, e.g. `desktop-state.json.owner`)
/// for the life of the process that holds it; dropping it, or the process
/// exiting or crashing, releases the lock. Both desktop clients take it for
/// `desktop-state.json` at start, before their first write, and a client that
/// gets [`SaveError::Busy`] must open the file read-only and say that another
/// window owns the workspace. The lease does not replace the per-write
/// `<file>.lock` that [`super::guarded_write`] takes: writers still compare
/// and save, so a writer that ignores the lease cannot be overwritten.
///
/// Two acquisitions in one process are refused like two in different
/// processes. The owner file is never deleted, so there is no window in
/// which two holders see different files.
#[derive(Debug)]
pub struct OwnerLease {
    file: File,
    path: PathBuf,
}

impl OwnerLease {
    /// Take the lease on `path`, recording `holder` (a short label such as
    /// `peel 4242`) for [`OwnerLease::holder`].
    ///
    /// Returns [`SaveError::Busy`] while another lease is held. Creates the
    /// parent directory and the owner file (mode 0600 on Unix) as needed; a
    /// symlink or directory at the owner path is refused.
    pub fn acquire(path: &Path, holder: &str) -> Result<Self, SaveError> {
        let path = std::path::absolute(path)?;
        let owner = owner_path(&path);
        if let Some(parent) = owner.parent() {
            fs::create_dir_all(parent)?;
        }
        reject_non_file(&owner)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&owner)?;
        file.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => SaveError::Busy,
            TryLockError::Error(error) => error.into(),
        })?;
        let label = (|| {
            file.set_len(0)?;
            file.rewind()?;
            file.write_all(holder.as_bytes())?;
            file.sync_all()
        })();
        if let Err(error) = label {
            tracing::warn!("could not record the state owner: {error}");
        }
        Ok(Self { file, path })
    }

    /// The state file this lease owns, made absolute.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The label the last holder of `path`'s lease recorded. It can be stale
    /// when no one holds the lease, so read it only after an acquire was
    /// refused as busy. `None` when no one has held it, the label is empty, or
    /// the platform keeps a locked file unreadable (Windows).
    pub fn holder(path: &Path) -> Option<String> {
        let mut text = String::new();
        File::open(owner_path(path))
            .and_then(|mut file| file.read_to_string(&mut text))
            .ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

impl Drop for OwnerLease {
    fn drop(&mut self) {
        if let Err(error) = self.file.unlock() {
            tracing::warn!("explicit owner unlock failed; closing handle: {error}");
        }
    }
}
