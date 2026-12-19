use super::{backup_path, guarded_write, reject_non_file, DiskVersion, SaveError};
use crate::temp::{Builder, NamedTempFile};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

/// Durably replace `path` with `bytes` without keeping a backup.
///
/// The bytes go to a private temporary file beside `path` (created new, mode
/// 0600 on Unix), which is synced and renamed over `path`; on Unix the
/// directory is synced too. With `fresh` the rename refuses to replace an
/// existing file (`AlreadyExists`). A symlink or directory at `path` is
/// refused. Call it inside [`guarded_write`]'s writer: it takes no lock and
/// checks no version.
pub fn install(path: &Path, bytes: &[u8], fresh: bool) -> io::Result<()> {
    reject_non_file(path)?;
    let parent = parent_of(path);
    fs::create_dir_all(parent)?;
    let mut temp = temp_beside(path, parent)?;
    temp.as_file_mut().write_all(bytes)?;
    persist(temp, path, parent, fresh)
}

/// [`install`], keeping the current primary as [`backup_path`] first.
///
/// When `path` exists its bytes are copied to `<file>.bak` through the same
/// private temporary file and rename before the new bytes replace it, so a
/// crash at any point leaves a whole primary or a whole backup. With `fresh`
/// nothing is backed up and an existing primary is refused. A symlink or
/// directory at the primary or the backup is refused.
pub fn install_with_backup(path: &Path, bytes: &[u8], fresh: bool) -> io::Result<()> {
    install_backed(path, bytes, fresh, None)
}

fn install_backed(
    path: &Path,
    bytes: &[u8],
    fresh: bool,
    previous: Option<&[u8]>,
) -> io::Result<()> {
    reject_non_file(path)?;
    let backup = backup_path(path);
    reject_non_file(&backup)?;
    if !fresh {
        let parent = parent_of(path);
        fs::create_dir_all(parent)?;
        let mut temp = temp_beside(&backup, parent)?;
        let copied = match previous {
            Some(old) => temp.as_file_mut().write_all(old).map(|()| true),
            None => match fs::File::open(path) {
                Ok(mut old) => io::copy(&mut old, temp.as_file_mut()).map(|_| true),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error),
            },
        }?;
        if copied {
            persist(temp, &backup, parent, false)?;
        }
    }
    install(path, bytes, fresh)
}

fn parent_of(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn temp_beside(path: &Path, parent: &Path) -> io::Result<NamedTempFile> {
    let mut prefix = std::ffi::OsString::from(".");
    prefix.push(path.file_name().unwrap_or_default());
    prefix.push(".");
    Builder::new()
        .prefix(&prefix)
        .suffix(".tmp")
        .tempfile_in(parent)
}

fn persist(temp: NamedTempFile, path: &Path, parent: &Path, fresh: bool) -> io::Result<()> {
    temp.as_file().sync_all()?;
    if fresh {
        temp.persist_noclobber(path)
    } else {
        temp.persist(path)
    }
    .map_err(|error| error.error)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = parent;
    Ok(())
}

/// How [`commit_patch`] reads, retries and installs.
#[derive(Clone, Copy, Debug)]
pub struct CommitOptions<'a> {
    /// Read-patch-write rounds before giving up with [`SaveError::Conflict`].
    /// Zero counts as one.
    pub attempts: usize,
    /// What the patch receives when the file does not exist yet.
    pub missing: &'a [u8],
    /// Keep the replaced primary as `<file>.bak` ([`install_with_backup`]).
    pub backup: bool,
}

impl Default for CommitOptions<'_> {
    fn default() -> Self {
        Self {
            attempts: 3,
            missing: b"{}",
            backup: true,
        }
    }
}

/// Where [`commit_patch_observed`] is, inside the state lock.
#[derive(Debug)]
pub enum CommitStage<'a> {
    /// The version matched and the install is about to start. From here on
    /// the primary may hold the new bytes even if an error follows.
    Publishing,
    /// The new bytes are the primary. The state lock is still held.
    Installed(&'a [u8]),
}

/// What [`commit_patch`] left on disk.
#[derive(Debug)]
pub struct Committed {
    /// The file's bytes after the commit: the patched bytes, or the current
    /// bytes when the patch changed nothing.
    pub bytes: Vec<u8>,
    /// The version of [`Committed::bytes`], for a later [`guarded_write`].
    pub version: DiskVersion,
    /// The read-patch-write round that succeeded, from 1.
    pub attempts: usize,
    /// Whether the file was written. A patch that returns the bytes it was
    /// given writes nothing.
    pub changed: bool,
}

/// Read `path`, patch its bytes and write the result if no other writer
/// changed the file meanwhile, retrying the whole round on a conflict.
///
/// Each round reads the current bytes ([`CommitOptions::missing`] when the
/// file does not exist), calls `patch` on them, and installs the result under
/// [`guarded_write`] against the version it read. Another writer saving
/// between the read and the lock makes the round a conflict; the patch then
/// runs again on the newer bytes, so it must only touch what its caller owns.
/// After [`CommitOptions::attempts`] conflicts the error is
/// [`SaveError::Conflict`]. A patch error or an I/O error ends at once. A held
/// state lock is [`SaveError::Busy`]. A symlink or directory at `path` is
/// refused. The patch should fail rather than guess on bytes it cannot parse.
pub fn commit_patch(
    path: &Path,
    options: &CommitOptions<'_>,
    patch: impl FnMut(&[u8]) -> Result<Vec<u8>, SaveError>,
) -> Result<Committed, SaveError> {
    commit_patch_observed(path, options, patch, |_| {})
}

/// [`commit_patch`], calling `observe` at each [`CommitStage`] of a write.
///
/// `observe` runs inside the state lock: [`CommitStage::Publishing`] once the
/// version matched, [`CommitStage::Installed`] once the primary holds the new
/// bytes. Use it to tell an uncertain failure from a clean one, or to remove
/// files the new bytes no longer reference.
pub fn commit_patch_observed(
    path: &Path,
    options: &CommitOptions<'_>,
    mut patch: impl FnMut(&[u8]) -> Result<Vec<u8>, SaveError>,
    mut observe: impl FnMut(CommitStage<'_>),
) -> Result<Committed, SaveError> {
    let path: PathBuf = std::path::absolute(path)?;
    let attempts = options.attempts.max(1);
    for attempt in 1..=attempts {
        reject_non_file(&path)?;
        let previous = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let mut expected = previous
            .as_deref()
            .map_or(DiskVersion::Missing, DiskVersion::of_bytes);
        let next = patch(previous.as_deref().unwrap_or(options.missing))?;
        if previous.as_deref() == Some(next.as_slice()) {
            return Ok(Committed {
                bytes: next,
                version: expected,
                attempts: attempt,
                changed: false,
            });
        }
        let fresh = previous.is_none();
        let mut raced = false;
        let result = guarded_write(&path, &mut expected, &next, |bytes| {
            observe(CommitStage::Publishing);
            let installed = if options.backup {
                install_backed(&path, bytes, fresh, previous.as_deref())
            } else {
                install(&path, bytes, fresh)
            };
            if let Err(error) = installed {
                raced = fresh && error.kind() == io::ErrorKind::AlreadyExists;
                return Err(error);
            }
            observe(CommitStage::Installed(bytes));
            Ok(())
        });
        match result {
            Ok(()) => {
                return Ok(Committed {
                    bytes: next,
                    version: expected,
                    attempts: attempt,
                    changed: true,
                })
            }
            Err(SaveError::Conflict) => {}
            Err(_) if raced => {}
            Err(error) => return Err(error),
        }
    }
    Err(SaveError::Conflict)
}
