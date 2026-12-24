//! Record patches for `desktop-state.json`, the one workspace store the GPUI
//! desktop and Peel share. Pure functions from document text to document
//! text; the file I/O (owner lease, compare-and-save, backup, retry) is
//! `bruhs_os::state_file`.
//!
//! # The shared-store contract
//!
//! GPUI saves by encoding its whole workspace, so it keeps only the keys it
//! models plus the opaque `peel` blobs described below. Peel never re-encodes
//! the whole file: it patches the records it changed with [`Patch`],
//! [`upsert_threads`], [`remove_thread`], [`archive_thread`],
//! [`restore_thread`] and [`edit_peel`]. Every byte outside the edited values
//! is kept as it was, so keys either client does not know survive.
//!
//! Patching works on byte offsets: an [`Object`] or array is parsed from a
//! `&str` that is a slice of the document a [`Patch`] was made for, and each
//! `RawValue` it holds points into that same text. Never hand a [`Patch`]
//! values parsed from a copy; it refuses them as [`StoreError::Foreign`].
//!
//! ## Peel blobs
//!
//! Peel-only state lives under a `peel` key at four levels. GPUI carries each
//! blob from load to save without reading it. Absent keys mean defaults.
//!
//! - Top level, `peel` ([`keys::root`]): `store_version` (`u32`,
//!   [`STORE_VERSION`]; absent until Peel first writes this file as its live
//!   store), `migrated` (the Peel checkpoints folded in, a list of
//!   [`MigratedCheckpoint`]), legacy `shortcuts` and Peel window preferences
//!   such as `voice`, `access`, `code`, `diff_viewed`,
//!   `diff_collapsed`, `task_linked`, `calendar_sources`. Their values keep
//!   the shapes of the checkpoint fields they replace (`peel_shortcuts`,
//!   `peel_voice`, `peel_access`, `peel_code` and the unprefixed rest).
//! - Each thread, `threads[].peel` and `archived_threads[].thread.peel`
//!   ([`keys::thread`]): `draft`, `chips`, `files`, `edit`, `model`,
//!   `thread_access`, `desktop_history`, and `derived_from` (the id of the
//!   GPUI thread a migrated Peel chat was imported from). They replace the
//!   checkpoint's `peel_draft`, `peel_chips`, `peel_files`, `peel_edit`,
//!   `peel_model`, `thread_access` and `desktop_history`.
//! - Each message, `messages[].peel` ([`keys::message`]): `local_only`.
//! - Each archived record, `archived_threads[].peel`: reserved; Peel writes
//!   nothing there yet.
//!
//! ## GPUI keys Peel may write
//!
//! Peel writes these GPUI keys in GPUI's own names and shapes, and no others:
//!
//! - Top level: [`keys::PEEL_ROOT_WRITES`].
//! - Thread records: [`keys::PEEL_THREAD_WRITES`]. A new thread also needs
//!   [`keys::THREAD_REQUIRED`]. `fork` is GPUI's fork context,
//!   `{parent, title, history: [PortableMessage]}`, or null once cleared.
//! - Messages: [`keys::PEEL_MESSAGE_WRITES`]. A new message also needs
//!   [`keys::MESSAGE_REQUIRED`]. `usage` has the shape of
//!   [`crate::api::UsageInfo`].
//! - Archived records (`archived_threads[]`): `thread`, `archived_at`,
//!   `draft`, written by [`archive_thread`].
//! - Font and maintenance edits merge individual choices, including wrapping,
//!   typefaces, automatic pulls, sleep prevention and log retention.
//! - Labs merges `guest_links` and `simlock_hosts` in `labs_flags` and
//!   `prompt_suggestions` in `task_models`, preserving unrecognized fields.
//! - The environment icon merges `environment_icon` in `access_preferences`,
//!   preserving the approval and relay choices beside it.
//! - Sharing merges `share_favorite_models` in `environment_sharing`. Linking or
//!   disconnecting a computer edits its record in `project_links.hosts`, and the
//!   runs waiting on it in `pending_runs`. Linking shortcuts edits `hosts` and
//!   `selected` in `shortcut_links`. Tokens stay in the OS credential store.
//! - A project edit merges its `placement` into `project_defaults` and preserves other
//!   keys. A shortcut edit writes `keybindings` and `keybinding_schema`
//!   together and retires the legacy `peel.shortcuts` override. Other saves
//!   leave these fields alone. `project_start_folder` mirrors changes to
//!   `peel.code`. `roles` is GPUI's role
//!   book; Peel writes every field of a role, null when unset, and an empty
//!   list for a project whose overrides it removed, so a merge never keeps a
//!   value Peel cleared.
//!
//! Peel never writes `retired_question_files`, a message's `checkpoint`, or
//! any other key, and never drops a message's `files`: GPUI deletes question
//! uploads that no saved message references.
//!
//! ## Thread ids
//!
//! GPUI's ids are kept as they are; ids are unique, non-empty strings, not
//! necessarily UUIDs. New threads get UUIDs. [`remove_thread`] also prunes the
//! maps keyed by thread id ([`keys::THREAD_KEYED`]) so no reference outlives
//! its thread.

mod json;
mod records;

pub use json::{raw, FieldEdit, ListEdit, Object, ObjectEdit, Patch};
pub use records::{
    archive_thread, edit_peel, edit_root, mark_migrated, migrated, remove_thread, restore_thread,
    store_version, threads, upsert_threads, Insert, MigratedCheckpoint, Shelf, ThreadRecord,
    ThreadUpsert,
};

/// The `peel.store_version` Peel writes when it adopts the file as its live
/// store. Bump it only with a migration that older Peel builds can detect.
pub const STORE_VERSION: u32 = 1;

/// What a missing `desktop-state.json` is patched as: GPUI requires
/// `threads`.
pub const EMPTY_STORE: &[u8] = br#"{"threads":[]}"#;

/// Why a store patch was refused. A refused patch changes nothing: each
/// function returns whole new text or an error.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The text is not the JSON the store expects, or repeats a key.
    #[error("The saved workspace is not valid: {0}")]
    Invalid(String),
    /// A value of the expected key has the wrong shape.
    #[error("The saved workspace has an unexpected `{0}`.")]
    Shape(String),
    /// No thread has this id.
    #[error("No saved thread has the id `{0}`.")]
    MissingThread(String),
    /// More than one thread has this id, or an edit names it twice.
    #[error("More than one saved thread has the id `{0}`.")]
    DuplicateThread(String),
    /// A new record lacks a key GPUI requires.
    #[error("A new {0} needs `{1}`.")]
    MissingField(&'static str, &'static str),
    /// Two edits of one [`Patch`] touch the same bytes.
    #[error("Two edits of the saved workspace overlap.")]
    Overlap,
    /// A value given to a [`Patch`] is not part of its document.
    #[error("An edit refers to text outside the saved workspace.")]
    Foreign,
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Invalid(error.to_string())
    }
}

/// Key names of the shared store.
pub mod keys {
    /// The Peel blob's key at every level.
    pub const PEEL: &str = "peel";
    /// Active thread records.
    pub const THREADS: &str = "threads";
    /// Archived records, newest first: `{ thread, archived_at?, draft? }`.
    pub const ARCHIVED_THREADS: &str = "archived_threads";
    /// The thread record inside an archived record.
    pub const ARCHIVED_THREAD: &str = "thread";
    /// When an archived record was archived (`EpochMs`).
    pub const ARCHIVED_AT: &str = "archived_at";
    /// An archived thread's composer text.
    pub const ARCHIVED_DRAFT: &str = "draft";
    /// A thread's id.
    pub const ID: &str = "id";
    /// A thread's transcript.
    pub const MESSAGES: &str = "messages";
    /// The selected thread.
    pub const ACTIVE_THREAD_ID: &str = "active_thread_id";

    /// Keys of the top-level `peel` blob.
    pub mod root {
        /// `u32`: [`super::super::STORE_VERSION`] once Peel owns its records here.
        pub const STORE_VERSION: &str = "store_version";
        /// Checkpoints already folded in.
        pub const MIGRATED: &str = "migrated";
        /// Peel's keymap.
        pub const SHORTCUTS: &str = "shortcuts";
        /// Dictation settings.
        pub const VOICE: &str = "voice";
        /// The window's access mode.
        pub const ACCESS: &str = "access";
        /// Code preferences (start folder, auto pull).
        pub const CODE: &str = "code";
        /// Diff files marked viewed.
        pub const DIFF_VIEWED: &str = "diff_viewed";
        /// Whether the diff panel is collapsed.
        pub const DIFF_COLLAPSED: &str = "diff_collapsed";
        /// Ids of threads linked to tasks.
        pub const TASK_LINKED: &str = "task_linked";
        /// Calendar sources shown in the dock.
        pub const CALENDAR_SOURCES: &str = "calendar_sources";
    }

    /// Keys of a thread's `peel` blob.
    pub mod thread {
        /// Composer text.
        pub const DRAFT: &str = "draft";
        /// Composer context chips.
        pub const CHIPS: &str = "chips";
        /// Composer attachments.
        pub const FILES: &str = "files";
        /// A queued prompt being edited.
        pub const EDIT: &str = "edit";
        /// The writer CLI model the thread runs.
        pub const MODEL: &str = "model";
        /// What the thread's agent may do with other threads.
        pub const THREAD_ACCESS: &str = "thread_access";
        /// The chat was imported from GPUI history.
        pub const DESKTOP_HISTORY: &str = "desktop_history";
        /// The GPUI thread a migrated Peel chat was imported from.
        pub const DERIVED_FROM: &str = "derived_from";
    }

    /// Keys of a message's `peel` blob.
    pub mod message {
        /// The message exists only on this device and is not sent as context.
        pub const LOCAL_ONLY: &str = "local_only";
    }

    /// GPUI top-level keys Peel may write. Everything else stays byte-for-byte.
    pub const PEEL_ROOT_WRITES: &[&str] = &[
        THREADS,
        ARCHIVED_THREADS,
        ACTIVE_THREAD_ID,
        PEEL,
        "current_model",
        "favorite_models",
        "saved_prompts",
        "thread_origins",
        "hidden_inline_thread_details",
        "right_panel_width",
        "editor_id",
        "chat_width",
        "fonts",
        "browser_preferences",
        "thread_notifications",
        "task_view_mode",
        "health_interval",
        "calendar_rail_hidden",
        "scheduling_preferences",
        "day_plan_undo",
        "projects",
        "project_list",
        "work_items",
        "selected_project_id",
        "selected_work_item_id",
        "calendar_events",
        "google_events",
        "meeting_notes",
        "meeting_prefs",
        "meeting_folders",
        "knowledge_documents",
        "source_clips",
        "life_context",
        "active_project",
        "recent_projects",
        "keybindings",
        "keybinding_schema",
        "project_start_folder",
        "labs_flags",
        "task_models",
        "maintenance",
        "access_preferences",
        "environment_sharing",
        "project_links",
        "shortcut_links",
        "sidebar_project_filter",
        "sidebar_settled_open",
        "sidebar_working_open",
        "sidebar_snoozed_open",
        "desktop_task_links",
        "desktop_task_cursors",
        "title_requests",
        "known_thread_pulls",
        "interrupted_runs",
        "quota_recoveries",
        "permission_mode",
        "task_thread_view",
        "run_choice",
        "previous_worktree",
        "project_defaults",
        "roles",
        "worktree_prefs",
        "branch_naming",
        "cleanup_deleted_worktrees",
        "cleanup_keep_when",
        "worktree_retention",
        "pending_worktree_cleanups",
        "pending_scratch_cleanups",
    ];

    /// GPUI thread keys Peel may write.
    pub const PEEL_THREAD_WRITES: &[&str] = &[
        ID,
        "title",
        "project_name",
        "project_path",
        "project_settings_root",
        "project_permission_override",
        "permission_mode",
        "branch",
        "worktree_path",
        "run_locked",
        "draft_placement",
        "updated_at_ms",
        "pinned",
        "pin_rank",
        "settled",
        "settled_at_ms",
        "active_rank",
        "idle_settle_resumed_at",
        "snoozed_until_ms",
        "model_id",
        "model_options",
        "prompt_queue",
        "fresh_session",
        "session_id",
        "session_provider",
        "import_context",
        "import_key",
        "role",
        "instructions_stamp",
        "fork",
        MESSAGES,
        PEEL,
    ];

    /// Keys a new thread record must have for GPUI to load it.
    pub const THREAD_REQUIRED: &[&str] = &[ID, "title", "project_name", "model_id", MESSAGES];

    /// GPUI message keys Peel may write.
    pub const PEEL_MESSAGE_WRITES: &[&str] = &[
        "role",
        "content",
        "thinking",
        "model",
        "usage",
        "duration_ms",
        "started_at_ms",
        "completed_at_ms",
        "tool_calls",
        "files",
        "stopped",
        "interrupted_by_restart",
        "error",
        PEEL,
    ];

    /// Keys a new message must have for GPUI to load it.
    pub const MESSAGE_REQUIRED: &[&str] = &["role", "content"];

    /// Top-level maps keyed by thread id that [`super::remove_thread`] prunes,
    /// besides `active_thread_id` and `task_thread_view`. `thread_origins`
    /// also loses children of the removed thread; `desktop_task_cursors` keys
    /// end in `/<thread id>`.
    pub const THREAD_KEYED: &[&str] = &[
        "thread_origins",
        "hidden_inline_thread_details",
        "desktop_task_links",
        "desktop_task_cursors",
        "title_requests",
        "known_thread_pulls",
        "interrupted_runs",
        "quota_recoveries",
    ];
}

#[cfg(test)]
mod tests;
