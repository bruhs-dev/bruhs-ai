//! How a diff review sorts and remembers files.
//!
//! The kinds come from path conventions only,
//! so a local working tree and a turn diff can share one filter. Marks are
//! the panel's own record. A later edit of the loaded hunk text is
//! [`ViewedState::Changed`] and is no longer counted as viewed.

mod path;

pub use path::classify_path;
use std::collections::BTreeMap;

/// One scope's viewed files: path to the fingerprint of the hunk text that
/// was marked. The outer key is [`review_scope_key`].
pub type ViewedBook = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffFileKind {
    Code,
    Tests,
    Mocks,
    Generated,
    Docs,
}

impl DiffFileKind {
    pub fn kind_name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Tests => "tests",
            Self::Mocks => "mocks",
            Self::Generated => "generated",
            Self::Docs => "docs",
        }
    }
}

/// The review filter. Mocks and generated files stay under [`Self::All`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DiffReviewFilter {
    #[default]
    All,
    Code,
    Tests,
    Docs,
}

impl DiffReviewFilter {
    pub const CHOICES: [Self; 4] = [Self::All, Self::Code, Self::Tests, Self::Docs];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Code => "Code",
            Self::Tests => "Tests",
            Self::Docs => "Docs",
        }
    }

    pub fn includes(self, kind: DiffFileKind) -> bool {
        match self {
            Self::All => true,
            Self::Code => kind == DiffFileKind::Code,
            Self::Tests => kind == DiffFileKind::Tests,
            Self::Docs => kind == DiffFileKind::Docs,
        }
    }

    /// Shown when this filter hides every file and the scope itself is not empty.
    pub fn empty_label(self) -> &'static str {
        match self {
            Self::All => "No changes.",
            Self::Code => "No code changes.",
            Self::Tests => "No test changes.",
            Self::Docs => "No doc changes.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewedState {
    Unseen,
    Viewed,
    /// A mark exists, and the loaded hunk text is no longer the marked text.
    Changed,
}

/// `project` and `scope` together name one review. A turn scope is the
/// user message id on the web and the prompting text on the desktop.
pub fn review_scope_key(project: &str, scope: &str) -> String {
    format!("{project}\u{1f}{scope}")
}

/// Stable fingerprint of the loaded hunk text. Stored as hex so a JSON
/// number never rounds it.
pub fn content_fingerprint(parts: impl IntoIterator<Item = impl AsRef<[u8]>>) -> String {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;
    for part in parts {
        for byte in part.as_ref() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

pub fn viewed_state(
    book: &ViewedBook,
    scope_key: &str,
    path: &str,
    fingerprint: &str,
) -> ViewedState {
    match book
        .get(scope_key)
        .and_then(|marks| marks.get(path))
        .map(String::as_str)
    {
        Some(saved) if saved == fingerprint => ViewedState::Viewed,
        Some(_) => ViewedState::Changed,
        None => ViewedState::Unseen,
    }
}

pub fn set_viewed(
    book: &mut ViewedBook,
    scope_key: &str,
    path: &str,
    fingerprint: &str,
    viewed: bool,
) {
    let marks = book.entry(scope_key.to_string()).or_default();
    if viewed {
        marks.insert(path.to_string(), fingerprint.to_string());
    } else {
        marks.remove(path);
    }
}

pub fn viewed_count(book: &ViewedBook, scope_key: &str, files: &[(&str, &str)]) -> usize {
    files
        .iter()
        .filter(|(path, fingerprint)| {
            viewed_state(book, scope_key, path, fingerprint) == ViewedState::Viewed
        })
        .count()
}

#[cfg(test)]
mod tests;
