//! Provider-neutral records and ranking for universal local search.
//!
//! The index owns normalized text so UI surfaces rebuild it only when their
//! source records change. Queries then scan borrowed normalized strings and
//! clone only the small, ranked result set returned to the renderer.

use std::sync::Arc;

use memchr::memmem::Finder;
use serde::{Deserialize, Serialize};

/// A domain represented in universal search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    Thread,
    Task,
    Project,
    Event,
    SchedulingLink,
    Meeting,
    MeetingNote,
    Person,
    Transcript,
    Document,
    Clip,
    Conversation,
    Finance,
    Health,
}

impl SearchKind {
    /// Human-readable singular label used by both UI surfaces.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Thread => "Thread",
            Self::Task => "Task",
            Self::Project => "Project",
            Self::Event => "Event",
            Self::SchedulingLink => "Scheduling link",
            Self::Meeting => "Meeting",
            Self::MeetingNote => "Meeting note",
            Self::Person => "Person",
            Self::Transcript => "Transcript",
            Self::Document => "Document",
            Self::Clip => "Clip",
            Self::Conversation => "Conversation",
            Self::Finance => "Finance",
            Self::Health => "Health",
        }
    }
}

/// One searchable projection of a domain record.
///
/// `id` remains the domain record id. `subtitle` carries concise navigation
/// context (for example a project or meeting name), while `body` contains text
/// that should be discoverable without dominating title matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchDocument {
    pub id: String,
    pub kind: SearchKind,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub updated_at_ms: i64,
}

impl SearchDocument {
    /// Creates a search projection without imposing a provider-specific type.
    pub fn new(
        id: impl Into<String>,
        kind: SearchKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        body: impl Into<String>,
        updated_at_ms: i64,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            body: body.into(),
            updated_at_ms,
        }
    }
}

impl From<&crate::MeetingNote> for SearchDocument {
    fn from(note: &crate::MeetingNote) -> Self {
        Self::new(
            &note.id,
            SearchKind::MeetingNote,
            &note.title,
            "Local text note",
            &note.body,
            note.updated_at,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexedDocument {
    document: Arc<SearchDocument>,
    normalized_title: String,
    normalized_subtitle: String,
    normalized_body: String,
}

impl From<SearchDocument> for IndexedDocument {
    fn from(document: SearchDocument) -> Self {
        Self {
            normalized_title: normalize(&document.title),
            normalized_subtitle: normalize(&document.subtitle),
            normalized_body: normalize(&document.body),
            document: Arc::new(document),
        }
    }
}

/// The Search page's words, on both apps.
pub mod search_copy {
    pub const PLACEHOLDER: &str = "Search tasks, notes, events, people, meetings, threads…";
    pub const HINT: &str =
        "Find local records instantly. ↑↓ to choose, Enter to open, Esc to clear.";
}

/// A ranked result returned by [`SearchIndex::search`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub document: Arc<SearchDocument>,
    pub score: u64,
}

/// A reusable local index for universal search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchIndex {
    documents: Vec<IndexedDocument>,
}

impl SearchIndex {
    /// Builds normalized search state once for a collection of projections.
    pub fn new(documents: impl IntoIterator<Item = SearchDocument>) -> Self {
        Self {
            documents: documents.into_iter().map(IndexedDocument::from).collect(),
        }
    }

    /// Refresh a single known slot without changing the insertion order used
    /// to break ties. A stale position must fall back to rebuilding the index.
    #[must_use]
    pub fn replace_at(&mut self, position: usize, document: SearchDocument) -> bool {
        let Some(slot) = self.documents.get_mut(position) else {
            return false;
        };
        if slot.document.kind != document.kind || slot.document.id != document.id {
            return false;
        }
        if *slot.document != document {
            *slot = IndexedDocument::from(document);
        }
        true
    }

    /// Returns the number of indexed domain records.
    pub fn len(&self) -> usize {
        self.documents.len()
    }

    /// Returns whether the index contains no records.
    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
    }

    /// Ranks records containing every query token and returns at most `limit`.
    ///
    /// Exact and prefix title matches win, followed by title, subtitle, and
    /// body phrase matches. Individual token placement refines the ordering;
    /// recency breaks equal scores. An empty query or zero limit returns no
    /// results.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let normalized_query = normalize(query.trim());
        if normalized_query.is_empty() || limit == 0 {
            return Vec::new();
        }

        let phrase = Finder::new(&normalized_query);
        // A single term is also the phrase; it only needs one match per record.
        let tokens = if normalized_query.contains(char::is_whitespace) {
            normalized_query
                .split_whitespace()
                .map(Finder::new)
                .collect()
        } else {
            Vec::new()
        };
        let mut ranked = self
            .documents
            .iter()
            .enumerate()
            .filter_map(|(index, document)| {
                score_document(document, &phrase, &tokens)
                    .map(|score| (index, score, document.document.updated_at_ms))
            })
            .collect::<Vec<_>>();

        let by_rank = |left: &(usize, u64, i64), right: &(usize, u64, i64)| {
            right
                .1
                .cmp(&left.1)
                .then_with(|| right.2.cmp(&left.2))
                .then_with(|| left.0.cmp(&right.0))
        };
        if ranked.len() > limit {
            ranked.select_nth_unstable_by(limit, by_rank);
            ranked.truncate(limit);
        }
        ranked.sort_unstable_by(by_rank);
        ranked
            .into_iter()
            .map(|(index, score, _)| SearchHit {
                document: self.documents[index].document.clone(),
                score,
            })
            .collect()
    }
}

fn normalize(value: &str) -> String {
    value.to_lowercase()
}

#[derive(Clone, Copy)]
enum MatchLocation {
    TitleStart,
    Title,
    Subtitle,
    Body,
}

impl IndexedDocument {
    fn locate(&self, term: &Finder<'_>) -> Option<MatchLocation> {
        if let Some(offset) = term.find(self.normalized_title.as_bytes()) {
            Some(if offset == 0 {
                MatchLocation::TitleStart
            } else {
                MatchLocation::Title
            })
        } else if term.find(self.normalized_subtitle.as_bytes()).is_some() {
            Some(MatchLocation::Subtitle)
        } else if term.find(self.normalized_body.as_bytes()).is_some() {
            Some(MatchLocation::Body)
        } else {
            None
        }
    }
}

impl MatchLocation {
    fn token_score(self) -> u64 {
        match self {
            Self::TitleStart => 80,
            Self::Title => 60,
            Self::Subtitle => 30,
            Self::Body => 10,
        }
    }

    fn phrase_score(self, title_len: usize, phrase_len: usize) -> u64 {
        match self {
            Self::TitleStart if title_len == phrase_len => 1_200,
            Self::TitleStart => 900,
            Self::Title => 700,
            Self::Subtitle => 500,
            Self::Body => 300,
        }
    }
}

fn score_document(
    document: &IndexedDocument,
    phrase: &Finder<'_>,
    tokens: &[Finder<'_>],
) -> Option<u64> {
    let phrase_score = |location: MatchLocation| {
        location.phrase_score(document.normalized_title.len(), phrase.needle().len())
    };
    if tokens.is_empty() {
        let location = document.locate(phrase)?;
        return Some(phrase_score(location) + location.token_score());
    }

    let mut score = 0_u64;
    for token in tokens {
        score = score.saturating_add(document.locate(token)?.token_score());
    }
    Some(score.saturating_add(document.locate(phrase).map_or(100, phrase_score)))
}

#[cfg(test)]
mod tests;
