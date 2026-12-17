use super::*;
use bruhs_models::coordination::worktree::FolderReview;
use std::{fs, io};

const MARKER: &str = ".bruhs-project";

pub(super) fn folder_id(path: &Path) -> Option<String> {
    file_id(path, true)
}

pub(super) fn file_id(path: &Path, directory: bool) -> Option<String> {
    let meta = path.symlink_metadata().ok()?;
    if (directory && !meta.is_dir()) || (!directory && (!meta.is_file() || meta.len() > 8192)) {
        return None;
    }
    let created = meta
        .created()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!("{}:{}:{created}", meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    Some(created.to_string())
}

pub(crate) fn create_project_dir(path: &Path) -> io::Result<()> {
    use io::Write as _;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::create_dir(path) {
        Ok(()) => {
            if let Some(id) = folder_id(path) {
                fs::File::create_new(path.join(MARKER))?.write_all(id.as_bytes())?;
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata()?.is_dir() => {
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub(super) fn prune_empty(path: &Path) {
    let marker = path.join(MARKER);
    let Some(id) = folder_id(path) else { return };
    if marker
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 128)
        && fs::read_to_string(&marker).is_ok_and(|saved| saved == id)
        && fs::read_dir(path)
            .is_ok_and(|mut entries| entries.all(|e| e.is_ok_and(|e| e.file_name() == MARKER)))
        && fs::remove_file(marker).is_ok()
    {
        let _ = fs::remove_dir(path);
    }
}

pub(super) fn delete_registered(staging: PathBuf, id: String) {
    tokio::task::spawn_blocking(move || {
        if folder_id(&staging).as_ref() != Some(&id) {
            return;
        }
        if let Err(error) = crate::git::remove_tree(&staging) {
            tracing::warn!("could not finish deleting {}: {error}", staging.display());
        } else if let Some(parent) = staging.parent() {
            prune_empty(parent);
        }
    });
}

pub(super) fn folders(root: &Path) -> Vec<(PathBuf, Option<&'static str>)> {
    let mut rows = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return rows;
    };
    for project in entries.flatten() {
        if !project.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = project.path();
        let Ok(children) = fs::read_dir(&path) else {
            rows.push((path, Some("Unreadable project folder")));
            continue;
        };
        let before = rows.len();
        let mut files = false;
        for child in children.flatten() {
            if !child.file_type().is_ok_and(|t| t.is_dir()) {
                files |= child.file_name() != MARKER;
                continue;
            }
            let folder = child.path();
            let kind = if child.file_name().to_string_lossy().starts_with(".bruhs-") {
                Some("Interrupted cleanup")
            } else if folder
                .join(".git")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            {
                None
            } else {
                Some("Unlinked folder")
            };
            rows.push((folder, kind));
        }
        if rows.len() == before {
            rows.push((
                path,
                Some(if files {
                    "Unlinked folder"
                } else {
                    "Empty project folder"
                }),
            ));
        }
    }
    rows
}

pub(super) async fn review(row: &mut ManagedWorktree, kind: &str) {
    let path = PathBuf::from(&row.path);
    let (logical_bytes, incomplete) = tokio::task::spawn_blocking(move || size(path))
        .await
        .unwrap_or((0, true));
    row.review = Some(FolderReview {
        kind: kind.into(),
        logical_bytes,
        incomplete,
    });
}

fn size(path: PathBuf) -> (u64, bool) {
    let mut stack = vec![path];
    let mut bytes = 0_u64;
    let mut incomplete = false;
    let mut remaining = NESTED_ENTRIES;
    while let Some(path) = stack.pop() {
        let Ok(entries) = fs::read_dir(path) else {
            incomplete = true;
            continue;
        };
        for entry in entries {
            if remaining == 0 {
                return (bytes, true);
            }
            remaining -= 1;
            let Ok(entry) = entry else {
                incomplete = true;
                continue;
            };
            match entry.metadata() {
                Ok(m) if m.is_dir() => stack.push(entry.path()),
                Ok(m) if m.is_file() => bytes = bytes.saturating_add(m.len()),
                Err(_) => incomplete = true,
                _ => {}
            }
        }
    }
    (bytes, incomplete)
}
