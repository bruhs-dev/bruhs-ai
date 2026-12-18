use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub(crate) const MAX_ATTACHMENT_BYTES: u64 = 10 * 1024 * 1024;
const MAX_EXTENSION_CHARS: usize = 16;

#[derive(Debug, thiserror::Error)]
pub(crate) enum AttachmentError {
    #[error("Could not read that attachment.")]
    Read(#[source] io::Error),
    #[error("Attachments must be 10 MB or smaller.")]
    TooLarge,
    #[error("Could not locate local app storage.")]
    NoStorage,
    #[error("Could not save the attachment: {0}")]
    Write(#[source] io::Error),
}

pub(crate) fn new_attachment_id(source: &Path) -> String {
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .filter(|value| valid_extension(value))
        .map(|value| format!(".{value}"))
        .unwrap_or_default();
    format!("{}{extension}", bruhs_models::Uuid::new_v4())
}

fn valid_extension(extension: &str) -> bool {
    !extension.is_empty()
        && extension.chars().count() <= MAX_EXTENSION_CHARS
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(crate) fn is_valid_attachment_id(id: &str) -> bool {
    let (uuid, extension) = match id.split_once('.') {
        Some((uuid, extension)) => (uuid, Some(extension)),
        None => (id, None),
    };
    uuid.len() == 36
        && bruhs_models::Uuid::try_parse(uuid).is_ok()
        && extension.is_none_or(stored_extension_is_safe)
}

fn stored_extension_is_safe(extension: &str) -> bool {
    !extension.is_empty()
        && !extension.starts_with('.')
        && !extension.contains("..")
        && !extension.contains(['/', '\\', ':'])
        && !extension.ends_with(['.', ' '])
        && !extension.chars().any(char::is_control)
}

pub(crate) fn attachment_path_in(dir: &Path, id: &str) -> Option<PathBuf> {
    is_valid_attachment_id(id).then(|| dir.join(id))
}

fn invalid_path() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Invalid attachment path")
}

fn local_path(path: &Path) -> io::Result<PathBuf> {
    use std::path::Component;
    if path.file_name().is_none() || path.components().any(|c| c == Component::ParentDir) {
        return Err(invalid_path());
    }
    let path = std::path::absolute(path)?;
    #[cfg(windows)]
    {
        use std::path::Prefix;
        for part in path.components() {
            match part {
                Component::Prefix(prefix)
                    if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) =>
                {
                    return Err(invalid_path())
                }
                Component::Normal(name) if name.to_string_lossy().contains(':') => {
                    return Err(invalid_path())
                }
                _ => {}
            }
        }
    }
    #[cfg(target_os = "macos")]
    for (alias, real) in [
        ("/tmp", "/private/tmp"),
        ("/var", "/private/var"),
        ("/etc", "/private/etc"),
    ] {
        if let Ok(tail) = path.strip_prefix(alias) {
            if tail.as_os_str().is_empty() {
                return Err(invalid_path());
            }
            return Ok(Path::new(real).join(tail));
        }
    }
    Ok(path)
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

fn check_directories(dir: &Path) -> io::Result<()> {
    let mut path = PathBuf::new();
    for part in dir.components() {
        path.push(part);
        if !matches!(part, std::path::Component::Normal(_)) {
            continue;
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() && !linked(&meta) => {}
            Ok(_) => return Err(invalid_path()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn regular(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || linked(&metadata) {
        return Err(invalid_path());
    }
    Ok(metadata)
}

pub(crate) fn checked_attachment_path(dir: &Path, id: &str) -> Option<PathBuf> {
    let dir = local_path(dir).ok()?;
    let path = attachment_path_in(&dir, id)?;
    check_directories(&dir).ok()?;
    let meta = regular(&path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return None;
        }
    }
    (meta.len() <= MAX_ATTACHMENT_BYTES).then_some(path)
}

fn open_source(path: &Path) -> io::Result<fs::File> {
    let path = local_path(path)?;
    check_directories(path.parent().ok_or_else(invalid_path)?)?;
    regular(&path)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || linked(&metadata) {
        return Err(invalid_path());
    }
    Ok(file)
}

pub(crate) fn store_attachment(
    source: &Path,
    dir: &Path,
    id: &str,
) -> Result<u64, AttachmentError> {
    let dir = local_path(dir).map_err(AttachmentError::Write)?;
    let target = attachment_path_in(&dir, id).ok_or(AttachmentError::NoStorage)?;
    let file = open_source(source).map_err(AttachmentError::Read)?;
    if file.metadata().map_err(AttachmentError::Read)?.len() > MAX_ATTACHMENT_BYTES {
        return Err(AttachmentError::TooLarge);
    }
    check_directories(&dir).map_err(AttachmentError::Write)?;
    create_private_dir(&dir).map_err(AttachmentError::Write)?;
    check_directories(&dir).map_err(AttachmentError::Write)?;
    copy_payload(file, &target)
}

fn copy_payload(mut input: impl Read, target: &Path) -> Result<u64, AttachmentError> {
    let mut out = private_file_options()
        .open(target)
        .map_err(AttachmentError::Write)?;
    let result = io::copy(&mut input.by_ref().take(MAX_ATTACHMENT_BYTES), &mut out)
        .map_err(AttachmentError::Write)
        .and_then(|size| {
            if size == MAX_ATTACHMENT_BYTES
                && input.read(&mut [0]).map_err(AttachmentError::Read)? != 0
            {
                return Err(AttachmentError::TooLarge);
            }
            out.sync_all().map_err(AttachmentError::Write)?;
            Ok(size)
        });
    if result.is_err() {
        drop(out);
        if let Err(error) = fs::remove_file(target) {
            tracing::warn!("Could not remove a partial attachment: {error}");
        }
    }
    result
}

pub(crate) fn remove_attachments(dir: &Path, ids: &[String]) {
    let Ok(dir) = local_path(dir) else { return };
    if check_directories(&dir).is_err() {
        return;
    }
    for id in ids {
        let Some(path) = attachment_path_in(&dir, id) else {
            tracing::warn!("not deleting attachment with unexpected id {id:?}");
            continue;
        };
        match regular(&path).and_then(|_| fs::remove_file(&path)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!("could not delete {}: {error}", path.display()),
        }
    }
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir)?
        .set_permissions(fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

fn private_file_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

pub(crate) fn mime_guess_from_name(file_name: &str) -> &'static str {
    match std::path::Path::new(file_name)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        "md" => "text/markdown",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests;
