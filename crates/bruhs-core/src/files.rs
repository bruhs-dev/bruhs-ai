//! `@`-mention file search in a project: fuzzy matching over the files git
//! tracks, ranked by recent change frequency, or a directory listing when
//! the query names a directory (`src/`, `src/ma`).
//!
//! Runs in-process in the desktop composer. The git file list and the change ranking are cached
//! per repository for a few seconds, so a search per keystroke does not
//! start two `git` processes per keystroke.

use bruhs_models::num::ToFloatLossy;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::git::{self, GitError};

mod children_order;
mod project_folder;
mod project_icon;
pub use project_folder::create_project_folder;
pub use project_icon::project_icon_png;

/// Most entries one search returns.
pub const MAX_RESULTS: usize = 30;
/// How long a repository's file list and ranking are reused.
pub const INDEX_TTL: Duration = Duration::from_secs(5);
/// Commits whose changed files feed the ranking.
const HOTSPOT_COMMITS: u32 = 200;

/// One search result. `path` is relative to the searched root; directories
/// end in `/` (both `path` and `name`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    #[serde(rename = "isDirectory")]
    pub is_directory: bool,
}

/// Why a search has no answer (as opposed to an answer with no matches).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FileSearchError {
    /// The root does not exist or cannot be resolved.
    #[error("project directory cannot be read: {0}")]
    Root(#[source] std::io::Error),
    /// Reading a directory failed part-way.
    #[error("directory cannot be read: {0}")]
    ReadDir(#[source] std::io::Error),
    /// Fuzzy search needs the root to be inside a git work tree.
    #[error("project is not a git repository")]
    NotARepository(#[source] GitError),
    #[error("listing project files failed: {0}")]
    Git(#[source] GitError),
}

/// What fuzzy search ranks: the tracked files and how often each changed
/// recently.
struct RepoIndex {
    files: Vec<String>,
    /// Directories implied by `files` (no trailing `/`).
    dirs: Vec<String>,
    hotspots: HashMap<String, i64>,
}

struct CachedIndex {
    at: Instant,
    index: Arc<RepoIndex>,
}

/// A file searcher with its own cache. Most callers use [`search`], which
/// shares one per process.
pub struct FileSearch {
    ttl: Duration,
    cache: Mutex<HashMap<PathBuf, CachedIndex>>,
}

impl Default for FileSearch {
    fn default() -> Self {
        Self::with_ttl(INDEX_TTL)
    }
}

impl FileSearch {
    /// A searcher that reuses a repository's index for `ttl`.
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            ttl,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Up to [`MAX_RESULTS`] entries under `root` matching `query`.
    ///
    /// A query containing `/` lists the directory before its last `/`
    /// (directories first, then by name), filtered by the text after it; a
    /// directory that does not exist (still being typed) or lies outside
    /// `root` has no matches. Any other query matches, case-insensitively,
    /// the paths git tracks: up to a third of the slots go to directories,
    /// the rest to files ranked by name match, recent changes and length.
    ///
    /// # Errors
    ///
    /// [`FileSearchError`] when `root` or a listed directory cannot be read,
    /// or (fuzzy search) `root` is not in a git repository or git fails.
    pub async fn search(
        &self,
        root: &Path,
        query: &str,
    ) -> Result<Vec<FileEntry>, FileSearchError> {
        let root = tokio::fs::canonicalize(root)
            .await
            .map_err(FileSearchError::Root)?;
        if query.contains('/') {
            return list_directory(&root, query).await;
        }
        let index = self.index(&root).await?;
        Ok(rank(&index, &query.to_lowercase()))
    }

    async fn index(&self, root: &Path) -> Result<Arc<RepoIndex>, FileSearchError> {
        if let Some(cached) = self.lock().get(root) {
            if cached.at.elapsed() < self.ttl {
                return Ok(Arc::clone(&cached.index));
            }
        }
        let index = Arc::new(load_index(root).await?);
        let mut cache = self.lock();
        // Forget expired repositories so the cache cannot grow without bound.
        cache.retain(|_, cached| cached.at.elapsed() < self.ttl);
        cache.insert(
            root.to_path_buf(),
            CachedIndex {
                at: Instant::now(),
                index: Arc::clone(&index),
            },
        );
        drop(cache);
        Ok(index)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, CachedIndex>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// [`FileSearch::search`] with a process-wide cache.
pub async fn search(root: &Path, query: &str) -> Result<Vec<FileEntry>, FileSearchError> {
    static SHARED: OnceLock<FileSearch> = OnceLock::new();
    SHARED
        .get_or_init(FileSearch::default)
        .search(root, query)
        .await
}

async fn load_index(root: &Path) -> Result<RepoIndex, FileSearchError> {
    let (files, changes) = tokio::join!(
        git::tracked_files(root),
        git::recently_changed_files(root, HOTSPOT_COMMITS)
    );
    let files = files.map_err(|error| match &error {
        GitError::Failed(stderr) if stderr.contains("not a git repository") => {
            FileSearchError::NotARepository(error)
        }
        _ => FileSearchError::Git(error),
    })?;
    // The ranking only orders results; without it every file still matches.
    let changes = changes.unwrap_or_else(|error| {
        tracing::debug!("no change ranking for {}: {error}", root.display());
        Vec::new()
    });
    let mut dirs = HashSet::new();
    for file in &files {
        let mut end = 0;
        while let Some(slash) = file[end..].find('/') {
            end += slash;
            dirs.insert(file[..end].to_string());
            end += 1;
        }
    }
    // Earlier (= more recent) lines score higher: `len`, `len - 1`, …, 1.
    let total = i64::try_from(changes.len()).unwrap_or(i64::MAX);
    let mut hotspots: HashMap<String, i64> = HashMap::new();
    for (file, score) in changes.into_iter().zip((1..=total).rev()) {
        *hotspots.entry(file).or_default() += score;
    }
    Ok(RepoIndex {
        files,
        dirs: dirs.into_iter().collect(),
        hotspots,
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

// Partition first so that a broad query sorts only the visible page.
// Both callers break ties by name or path, independent of input order.
fn keep_best<T>(items: &mut Vec<T>, count: usize, compare: impl Fn(&T, &T) -> std::cmp::Ordering) {
    if items.len() > count {
        items.select_nth_unstable_by(count, &compare);
        items.truncate(count);
    }
    items.sort_unstable_by(compare);
}

fn rank(index: &RepoIndex, query: &str) -> Vec<FileEntry> {
    struct Match<'a> {
        path: &'a str,
        score: f64,
    }
    let matches = |path: &str| query.is_empty() || path.to_lowercase().contains(query);
    let name_bonus = |path: &str| {
        if !query.is_empty() && file_name(path).to_lowercase().contains(query) {
            1000.0
        } else {
            0.0
        }
    };
    let by_score =
        |a: &Match<'_>, b: &Match<'_>| b.score.total_cmp(&a.score).then_with(|| a.path.cmp(b.path));

    let mut dirs: Vec<Match<'_>> = index
        .dirs
        .iter()
        .filter(|dir| matches(dir))
        .map(|dir| Match {
            path: dir,
            score: name_bonus(dir) + (10.0 - dir.split('/').count().to_f64_lossy()) * 50.0,
        })
        .collect();
    let mut files: Vec<Match<'_>> = index
        .files
        .iter()
        .filter(|file| matches(file))
        .map(|file| Match {
            path: file,
            score: index
                .hotspots
                .get(file.as_str())
                .copied()
                .unwrap_or(0)
                .to_f64_lossy()
                + name_bonus(file)
                - file.len().to_f64_lossy() * 0.1,
        })
        .collect();
    keep_best(&mut dirs, MAX_RESULTS / 3, by_score);
    keep_best(&mut files, MAX_RESULTS - dirs.len(), by_score);
    dirs.into_iter()
        .map(|m| FileEntry {
            path: format!("{}/", m.path),
            name: format!("{}/", file_name(m.path)),
            is_directory: true,
        })
        .chain(files.into_iter().map(|m| FileEntry {
            path: m.path.to_string(),
            name: file_name(m.path).to_string(),
            is_directory: false,
        }))
        .collect()
}

async fn list_directory(root: &Path, query: &str) -> Result<Vec<FileEntry>, FileSearchError> {
    let (dir_part, name_part) = match query.rsplit_once('/') {
        Some((dir, name)) => (dir, name),
        None => ("", query),
    };
    let target = match tokio::fs::canonicalize(root.join(dir_part)).await {
        Ok(target) => target,
        // Still being typed.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(FileSearchError::ReadDir(error)),
    };
    if !target.starts_with(root) {
        return Ok(Vec::new());
    }
    let mut entries = match tokio::fs::read_dir(&target).await {
        Ok(entries) => entries,
        // A file, not a directory: nothing below it.
        Err(error) if error.kind() == std::io::ErrorKind::NotADirectory => return Ok(Vec::new()),
        Err(error) => return Err(FileSearchError::ReadDir(error)),
    };
    let name_lower = name_part.to_lowercase();
    let mut results = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(FileSearchError::ReadDir)?
    {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if !name_lower.is_empty() && !file_name.to_lowercase().contains(&name_lower) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(root).map(Path::to_path_buf) else {
            continue;
        };
        let relative = relative
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let is_directory = entry
            .file_type()
            .await
            .map_err(FileSearchError::ReadDir)?
            .is_dir();
        results.push(if is_directory {
            FileEntry {
                path: format!("{relative}/"),
                name: format!("{file_name}/"),
                is_directory,
            }
        } else {
            FileEntry {
                path: relative,
                name: file_name,
                is_directory,
            }
        });
    }
    keep_best(&mut results, MAX_RESULTS, |a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(results)
}

/// How many names one Files-panel directory shows.
const CHILDREN_LIMIT: usize = 500;

const SKIP_CHILD_DIRS: &[&str] = &["node_modules", "target", "dist"];

/// Immediate children of `relative` under `root` for the Files surface.
///
/// `relative` is empty at the project root. Names starting with `.` are
/// skipped, as are `node_modules`, `target`, and `dist`. A path that leaves
/// `root` is an empty list. This does not use the git index, so a project
/// that is not a repository still lists.
///
/// # Errors
///
/// [`FileSearchError`] when `root` or the directory cannot be read.
pub async fn list_children(root: &Path, relative: &str) -> Result<Vec<FileEntry>, FileSearchError> {
    let root = tokio::fs::canonicalize(root)
        .await
        .map_err(FileSearchError::Root)?;
    let relative = relative.trim().trim_matches('/');
    if relative.split('/').any(|part| part == "..") {
        return Ok(Vec::new());
    }
    let target = if relative.is_empty() {
        root.clone()
    } else {
        match tokio::fs::canonicalize(root.join(relative)).await {
            Ok(target) => target,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(FileSearchError::ReadDir(error)),
        }
    };
    if !target.starts_with(&root) {
        return Ok(Vec::new());
    }
    let mut entries = tokio::fs::read_dir(&target)
        .await
        .map_err(FileSearchError::ReadDir)?;
    let mut results = children_order::Selection::new(CHILDREN_LIMIT);
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(FileSearchError::ReadDir)?
    {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with('.') || SKIP_CHILD_DIRS.contains(&file_name.as_str()) {
            continue;
        }
        let path = entry.path();
        let Ok(child) = path.strip_prefix(&root) else {
            continue;
        };
        let child = child.to_string_lossy().into_owned();
        let is_directory = entry
            .file_type()
            .await
            .map_err(FileSearchError::ReadDir)?
            .is_dir();
        results
            .push(if is_directory {
                FileEntry {
                    path: format!("{child}/"),
                    name: format!("{file_name}/"),
                    is_directory,
                }
            } else {
                FileEntry {
                    path: child,
                    name: file_name,
                    is_directory,
                }
            })
            .map_err(FileSearchError::ReadDir)?;
    }
    Ok(results.finish())
}

#[cfg(test)]
mod tests;
