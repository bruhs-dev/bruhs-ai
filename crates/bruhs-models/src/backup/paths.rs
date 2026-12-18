//! Where things sit inside a backup and on disk: the archive's entry paths
//! (D9), what a backup leaves out (D4), and how a restore moves absolute
//! paths from the backup's computer to this one (D10, D11).
//!
//! Every relative path here uses `/` and is relative to its data root.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::{BackupOptions, PathRewrite, UNSAFE_ENTRY};

/// A backup holds at most this many tar entries: files and folders, plus
/// `keychain.json`, `web/part.bin` and `manifest.json`. A GNU long-name
/// header belongs to the entry after it and doesn't count (B Task 7 I1).
pub const MAX_ENTRIES: u64 = 1_000_000;
/// `manifest.json` is at most this many bytes. A restore holds it in
/// memory; a backup whose manifest would be larger isn't made (B Task 7
/// I1).
pub const MANIFEST_MAX_BYTES: u64 = 64 << 20;
/// All entry paths of one backup together are at most this many bytes:
/// files, folders and the parts beside the data, each counted once
/// without its long-name header. A restore holds every path it staged in
/// memory, so this bounds that work within the entry limit (final review
/// A-I1); a backup past it isn't made.
pub const MAX_TOTAL_PATH_BYTES: u64 = 2 * MANIFEST_MAX_BYTES;
/// `keychain.json` is at most this many bytes. A restore holds it in
/// memory; a backup whose items would be larger isn't made (B Task 7 N1).
pub const KEYCHAIN_MAX_BYTES: u64 = 4 << 20;
/// The folder a staged restore and a pre-restore set keep beside the data
/// (`meta/`). No top-level entry of either root may take its name, in any
/// case (B Task 7 N2).
pub const RESERVED_TOP: &str = "meta";
/// An entry path is at most this many bytes.
const MAX_PATH_BYTES: usize = 4096;
/// Each component of an entry path is at most this many bytes.
const MAX_COMPONENT_BYTES: usize = 255;
/// An entry path below `core/` or `desktop/` has at most this many
/// components (B Task 5 N1 ruling): the backup's walk holds one folder
/// handle a level, so a deeper tree would exhaust the server's open files.
pub const MAX_ENTRY_DEPTH: usize = 64;

/// Top-level entries of either root that never go in: machine-local state,
/// caches, agents' working folders (`worktrees`, and `scratch`, main's
/// projectless chats: post-merge ruling 1), short-lived import batches
/// (Imports D16), the server's per-launch owner token (`owner`, BNLE-91)
/// and the backups themselves.
pub const EXCLUDED_TOP: [&str; 12] = [
    "backups",
    "capture",
    "codex-lean-sessions",
    "codex-lean-sessions.lock",
    "imports",
    "logs",
    "models",
    "owner",
    "scratch",
    "service",
    "updates",
    "worktrees",
];

/// Top-level entries the desktop app owns, and the text generators' store
/// that Bruhs keeps beside them. On a one-root computer they sit in the
/// shared root; on two roots, in the desktop root (D11, ruling F8).
/// `mail-device` holds the desktop's device email drafts and their files,
/// and `whiteboards` holds the desktop's whiteboard boards.
pub const DESKTOP_ENTRIES: [&str; 9] = [
    "desktop-state.json",
    "desktop-state.json.bak",
    "knowledge-attachments",
    "delivery",
    "diff-viewed.json",
    "keybindings.json",
    "text-generators.sqlite3",
    "mail-device",
    "whiteboards",
];

/// Top-level entries of the core root that Bruhs keeps in
/// `ProjectDirs::config_dir()`. Where that is a folder of its own (Linux),
/// a backup takes them from there as the core root's, a restore puts them
/// back there, and nothing else of it goes in (ruling F10 a). On macOS it
/// is the core root.
pub const CONFIG_ENTRIES: [&str; 2] = ["calendar", "secret-sources.json"];

/// Top-level folders that hold the owner's own files, which a restore
/// copies byte for byte and never rewrites.
pub const CONTENT_FOLDERS: [&str; 4] = [
    "attachments",
    "audio",
    "rich-responses",
    "knowledge-attachments",
];

/// The Inbox's stores outside the content folders, by path from their
/// root: connected mail (threads, drafts, attachments and the send
/// journal) and the desktop's device email drafts. Like the content
/// folders, a restore copies them byte for byte and never rewrites them:
/// they hold messages and files, never a path Bruhs follows (INBOX-20).
pub const INBOX_STORES: [&str; 2] = ["server/mail.sqlite3", "mail-device"];

/// The JSON field that holds the desktop's imported conversations and their
/// drafts. A restore leaves it as it is: a message naming a path in the old
/// home is the owner's content, not a setting to move (INBOX-20).
pub const INBOX_FIELD: &str = "inbox_conversations";

/// String-valued JSON fields that hold chat transcript prose rather than a
/// filesystem path Bruhs follows. Leaving string values under these keys alone
/// prevents a cross-home restore from altering message or reasoning text that
/// happens to start with the old home path.
const TRANSCRIPT_TEXT_FIELDS: [&str; 2] = ["content", "thinking"];

/// Other top-level names Bruhs keeps in its roots. With [`EXCLUDED_TOP`],
/// [`CONTENT_FOLDERS`], [`DESKTOP_ENTRIES`] and [`CONFIG_ENTRIES`], an
/// entry whose first name matches one of these only when case is ignored
/// is refused (I1 ruling): on a case-insensitive volume it would land in,
/// or replace, the real one.
const KNOWN_TOP: [&str; 8] = [
    "server",
    "credentials",
    "connections",
    "workbench",
    "pith-mcp.json",
    "worktree-meter.json",
    "voice-dictionaries.sqlite3",
    "fast-worktree-checkout",
];
/// Lock file ending a backup leaves out of Bruhs' own folders. Owner
/// content keeps it (D4 ruling).
const LOCK_SUFFIX: &str = ".lock";
/// SQLite side files, left out of Bruhs' own databases. Owner content and a
/// bruh's browser profile, whose databases are copied raw (F15), keep them:
/// without its `-wal` or hot `-journal` a raw copy loses committed data.
const SQLITE_SIDE_SUFFIXES: [&str; 3] = ["-wal", "-shm", "-journal"];
/// Media file extensions under `audio/` that the audio option covers
/// (ruling F9: transcripts, centroids and OCR always go in).
const AUDIO_EXTENSIONS: [&str; 9] = [
    "wav", "m4a", "mp3", "ogg", "opus", "flac", "caf", "aac", "aiff",
];
/// Chromium cache folders inside a bruh's browser profile, never backed up.
const BROWSER_CACHES: [&str; 6] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "ShaderCache",
    "GrShaderCache",
    "DawnCache",
];
/// Absolute paths that are never named as outside the home.
const NEVER_OUTSIDE: [&str; 5] = ["/tmp", "/dev", "/proc", "/private/tmp", "/var/folders"];
/// At most this many outside paths are collected.
const MAX_OUTSIDE: usize = 20;

/// Where an archive entry goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryPath {
    Manifest,
    Keychain,
    WebPart,
    /// A path under the core root.
    Core(String),
    /// A path under the desktop root.
    Desktop(String),
}

/// Checks an archive entry path (D9): `manifest.json`, `keychain.json`,
/// `web/part.bin`, or a relative path under `core/` or `desktop/` whose
/// components are all normal names. Refuses with [`UNSAFE_ENTRY`]:
/// - an empty, `.` or `..` component (so a doubled or trailing `/` too), a
///   leading `/`, a component over 255 bytes, a path over 4096 bytes and
///   more than [`MAX_ENTRY_DEPTH`] components below the root's name;
/// - a backslash, NUL or any control character, and the invisible format,
///   bidi and line or paragraph separator characters that can disguise a
///   name;
/// - a first name a backup never holds ([`EXCLUDED_TOP`], in any case), or
///   one that matches a known top-level name only when case is ignored
///   (`Credentials`, `SERVICE`), I1 ruling;
/// - [`RESERVED_TOP`] as the first name, folded as a volume would fold it
///   (B Task 7 N2).
pub fn safe_entry_path(path: &str) -> Result<EntryPath, &'static str> {
    if path.len() > MAX_PATH_BYTES
        || path
            .chars()
            .any(|c| c.is_control() || c == '\\' || invisible(c))
    {
        return Err(UNSAFE_ENTRY);
    }
    match path {
        "manifest.json" => return Ok(EntryPath::Manifest),
        "keychain.json" => return Ok(EntryPath::Keychain),
        "web/part.bin" => return Ok(EntryPath::WebPart),
        _ => {}
    }
    let (rest, entry): (&str, fn(String) -> EntryPath) =
        if let Some(rest) = path.strip_prefix("core/") {
            (rest, EntryPath::Core)
        } else if let Some(rest) = path.strip_prefix("desktop/") {
            (rest, EntryPath::Desktop)
        } else {
            return Err(UNSAFE_ENTRY);
        };
    let normal = |component: &str| {
        !component.is_empty()
            && component != "."
            && component != ".."
            && component.len() <= MAX_COMPONENT_BYTES
    };
    let first = rest.split('/').next().unwrap_or_default();
    if rest.split('/').count() <= MAX_ENTRY_DEPTH
        && rest.split('/').all(normal)
        && !refused_top(first)
    {
        Ok(entry(rest.to_owned()))
    } else {
        Err(UNSAFE_ENTRY)
    }
}

/// The name two entry paths share on a volume that ignores case and
/// Unicode normalization (APFS, HFS+): lower case, then NFC. A restore
/// refuses two different paths with one key (`NAMES_CLASH`), since one
/// would land on the other.
pub fn folded_entry_key(path: &str) -> String {
    path.nfd().flat_map(char::to_lowercase).nfc().collect()
}

/// Whether an entry's first name is never restored: an excluded top-level
/// name in any case, or a case variant of a known one.
fn refused_top(first: &str) -> bool {
    let variant = |known: &&str| first.eq_ignore_ascii_case(known) && first != *known;
    EXCLUDED_TOP
        .iter()
        .any(|excluded| first.eq_ignore_ascii_case(excluded))
        || KNOWN_TOP.iter().any(variant)
        || CONTENT_FOLDERS.iter().any(variant)
        || DESKTOP_ENTRIES.iter().any(variant)
        || CONFIG_ENTRIES.iter().any(variant)
        || folded_entry_key(first) == RESERVED_TOP
}

/// The format (Cf), line separator (Zl) and paragraph separator (Zp)
/// characters: soft hyphen, zero-width and joiner characters, bidi marks,
/// embeddings, overrides and isolates, the byte order mark, interlinear
/// annotation and tag characters, and the like.
fn invisible(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// Why a path is left out of a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excluded {
    /// It goes in.
    No,
    /// It never goes in.
    Always,
    /// A meeting audio file: in only with [`BackupOptions::audio`].
    Audio,
    /// A bruh's browser profile: in only with
    /// [`BackupOptions::browser_profiles`].
    Browser,
}

/// What D4 says about `rel` (relative to its root, `/`-separated). Lock
/// files and SQLite side files are left out of Bruhs' own folders, but
/// owner content (the content folders and each bruh's `work` folder) keeps
/// them, so a project's `Cargo.lock` or an owner database's journal comes
/// back whole; a bruh's browser profile keeps its SQLite side files. Always
/// out: the broker files under `credentials/brokers` (each holds a live
/// bearer token), a bruh's `browser.pid` and `browser-cache`, and the
/// profile's cache folders (I2 ruling). By option: its `browser` profile
/// and the media files under `audio/`. Everything else goes in, including
/// folders a later Bruhs adds.
pub fn excluded(rel: &str, is_dir: bool) -> Excluded {
    let parts: Vec<&str> = rel.split('/').collect();
    if EXCLUDED_TOP.contains(&parts[0]) {
        return Excluded::Always;
    }
    if parts[0] == "credentials" && parts.get(1) == Some(&"brokers") {
        return Excluded::Always;
    }
    let name = parts.last().copied().unwrap_or_default();
    let in_browser = bruh_folder(&parts) == Some("browser");
    if !is_dir
        && !owner_content(&parts)
        && (name.ends_with(LOCK_SUFFIX)
            || (!in_browser
                && SQLITE_SIDE_SUFFIXES
                    .iter()
                    .any(|suffix| name.ends_with(suffix))))
    {
        return Excluded::Always;
    }
    if let Some(folder) = bruh_folder(&parts) {
        match folder {
            "browser-cache" | "browser.pid" => return Excluded::Always,
            "browser" if parts[4..].iter().any(|part| BROWSER_CACHES.contains(part)) => {
                return Excluded::Always
            }
            "browser" => return Excluded::Browser,
            _ => {}
        }
    }
    if parts[0] == "audio" && !is_dir && parts.len() > 1 && audio_media(name) {
        return Excluded::Audio;
    }
    Excluded::No
}

/// Whether `rel` goes into a backup made with `options`.
pub fn included(rel: &str, is_dir: bool, options: &BackupOptions) -> bool {
    match excluded(rel, is_dir) {
        Excluded::No => true,
        Excluded::Always => false,
        Excluded::Audio => options.audio,
        Excluded::Browser => options.browser_profiles,
    }
}

/// Whether a restore may rewrite paths inside the staged file `rel` (D10).
/// Not under `credentials/` (re-keyed on its own, D12), the content
/// folders, the [`INBOX_STORES`], or a bruh's `work`, `browser` and
/// `browser-cache` folders, all of which hold the owner's own files.
pub fn rewritable(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    parts[0] != "credentials"
        && !owner_content(&parts)
        && !INBOX_STORES.iter().any(|store| {
            rel.strip_prefix(store)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        && !matches!(bruh_folder(&parts), Some("browser" | "browser-cache"))
}

/// Whether a path sits in the owner's own files: a content folder or a
/// bruh's `work` folder.
fn owner_content(parts: &[&str]) -> bool {
    CONTENT_FOLDERS.contains(&parts[0]) || bruh_folder(parts) == Some("work")
}

/// Whether a top-level entry belongs to the desktop app.
pub fn desktop_entry(top: &str) -> bool {
    DESKTOP_ENTRIES.contains(&top)
}

/// The folder right under a bruh's tree, for a path inside
/// `server/bruhs/<id>/<folder>`.
fn bruh_folder<'a>(parts: &[&'a str]) -> Option<&'a str> {
    match parts {
        ["server", "bruhs", _, folder, ..] => Some(folder),
        _ => None,
    }
}

fn audio_media(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        AUDIO_EXTENSIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// A computer's home and data roots, as a backup's manifest names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootsInfo {
    pub home: String,
    pub core: String,
    pub desktop: String,
}

impl RootsInfo {
    /// Whether the core and desktop roots are one folder (Linux).
    pub fn same(&self) -> bool {
        self.core == self.desktop
    }
}

/// The prefixes a restore from `from` onto `to` rewrites (D10, D11, ruling
/// F8), longest `from` first. A one-root backup restored onto two roots
/// sends each of [`DESKTOP_ENTRIES`] to the desktop root and the rest to
/// the core root; a two-root backup onto one root sends both roots there.
/// Equal pairs, a side that isn't absolute or holds a control character,
/// and a second rule for the same `from` are dropped, so the same computer
/// gets no rules.
pub fn rewrite_rules(from: &RootsInfo, to: &RootsInfo) -> Vec<PathRewrite> {
    let mut pairs = Vec::new();
    if from.same() {
        if !to.same() {
            for name in DESKTOP_ENTRIES {
                pairs.push((join(&from.core, name), join(&to.desktop, name)));
            }
        }
    } else if to.same() {
        pairs.push((from.desktop.clone(), to.core.clone()));
    } else {
        pairs.push((from.desktop.clone(), to.desktop.clone()));
    }
    pairs.push((from.core.clone(), to.core.clone()));
    pairs.push((from.home.clone(), to.home.clone()));

    let mut rules: Vec<PathRewrite> = Vec::new();
    for (from, to) in pairs {
        let (from, to) = (trim_slash(&from), trim_slash(&to));
        if !absolute(from) || !absolute(to) || from == to {
            continue;
        }
        if rules.iter().all(|rule| rule.from != from) {
            rules.push(PathRewrite {
                from: from.to_owned(),
                to: to.to_owned(),
            });
        }
    }
    rules.sort_by_key(|rule| std::cmp::Reverse(rule.from.len()));
    rules
}

/// A rule side a restore trusts: absolute, with no control character.
fn absolute(path: &str) -> bool {
    path.starts_with('/') && !path.chars().any(char::is_control)
}

fn join(root: &str, name: &str) -> String {
    format!("{}/{name}", trim_slash(root))
}

fn trim_slash(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        path
    } else {
        trimmed
    }
}

/// Whether `text` is `prefix` or sits under it.
fn under(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `text` with the first matching rule's prefix replaced, or `None` when no
/// rule's `from` is the whole of `text` or a leading folder of it.
pub fn rewrite_path(text: &str, rules: &[PathRewrite]) -> Option<String> {
    let rule = rules.iter().find(|rule| under(text, &rule.from))?;
    Some(format!("{}{}", rule.to, &text[rule.from.len()..]))
}

/// Rewrites every string value and object key in `value`, except what an
/// [`INBOX_FIELD`] holds, and returns how many changed. A rewritten key that
/// lands on an existing key replaces it.
pub fn rewrite_json(value: &mut serde_json::Value, rules: &[PathRewrite]) -> usize {
    match value {
        serde_json::Value::String(text) => match rewrite_path(text, rules) {
            Some(rewritten) => {
                *text = rewritten;
                1
            }
            None => 0,
        },
        serde_json::Value::Array(items) => {
            items.iter_mut().map(|item| rewrite_json(item, rules)).sum()
        }
        serde_json::Value::Object(map) => {
            let mut changed = 0;
            let entries = std::mem::take(map);
            for (key, mut item) in entries {
                if key == INBOX_FIELD {
                    map.insert(key, item);
                    continue;
                }
                if TRANSCRIPT_TEXT_FIELDS.contains(&key.as_str())
                    && matches!(item, serde_json::Value::String(_))
                {
                    map.insert(key, item);
                    continue;
                }
                changed += rewrite_json(&mut item, rules);
                let key = match rewrite_path(&key, rules) {
                    Some(rewritten) => {
                        changed += 1;
                        rewritten
                    }
                    None => key,
                };
                map.insert(key, item);
            }
            changed
        }
        _ => 0,
    }
}

/// The JSON fields and SQLite columns that hold absolute paths, the only
/// places [`collect_outside`] looks (D10 ruling): project paths (threads,
/// work items, bruhs and the credential catalog), agent working folders,
/// meeting and capture audio, and database connection files. A bare `path`
/// isn't one, on purpose: it also names API routes such as `/api/events`,
/// so the worktree and whiteboard `path` fields go unflagged.
pub const PATH_FIELDS: [&str; 19] = [
    "project_path",
    "projectPath",
    "cwd",
    "working_path",
    "workingPath",
    "workspace_path",
    "workspacePath",
    "workspace_root",
    "workspaceRoot",
    "repo_root",
    "repoRoot",
    "worktree_path",
    "worktreePath",
    "connection_path",
    "connectionPath",
    "audio_path",
    "audioPath",
    "wav_path",
    "wavPath",
];

/// Whether a JSON field or SQLite column holds paths.
pub fn path_field(name: &str) -> bool {
    PATH_FIELDS.contains(&name)
}

/// Adds to `into` the absolute paths held in [`PATH_FIELDS`] anywhere in
/// `value` (a field's string, or every string inside its array or object
/// value) that sit under no rule's `from` or `to`, by their first two
/// components (`/Volumes/Work`), up to 20 in all (D10). A path is a string
/// that starts with `/`, has at least two components, no newline and at
/// most 4096 bytes; one with a `.`, `..` or empty component (a single
/// trailing `/` aside) is named whole, since it may lead anywhere. Other
/// strings and object keys are never read.
/// Temporary and system folders are never named, and nothing is when there
/// are no rules, since then nothing moves.
pub fn collect_outside(
    value: &serde_json::Value,
    rules: &[PathRewrite],
    into: &mut BTreeSet<String>,
) {
    walk_outside(value, false, rules, into);
}

/// [`collect_outside`] for a value held in the field or SQLite column
/// `field`: a cell of a [`path_field`] column is read whole, any other
/// cell only through the path fields inside it.
pub fn collect_outside_in(
    field: &str,
    value: &serde_json::Value,
    rules: &[PathRewrite],
    into: &mut BTreeSet<String>,
) {
    walk_outside(value, path_field(field), rules, into);
}

fn walk_outside(
    value: &serde_json::Value,
    in_field: bool,
    rules: &[PathRewrite],
    into: &mut BTreeSet<String>,
) {
    if rules.is_empty() {
        return;
    }
    match value {
        serde_json::Value::String(text) if in_field => note_outside(text, rules, into),
        serde_json::Value::Array(items) => {
            for item in items {
                walk_outside(item, in_field, rules, into);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                walk_outside(item, in_field || path_field(key), rules, into);
            }
        }
        _ => {}
    }
}

fn note_outside(text: &str, rules: &[PathRewrite], into: &mut BTreeSet<String>) {
    if into.len() >= MAX_OUTSIDE
        || !text.starts_with('/')
        || text.len() > MAX_PATH_BYTES
        || text.contains('\n')
    {
        return;
    }
    let body = &text[1..];
    let parts: Vec<&str> = body.strip_suffix('/').unwrap_or(body).split('/').collect();
    let [first, second, ..] = parts[..] else {
        return;
    };
    // A `.`, `..` or empty component can lead anywhere, whatever prefix the
    // text starts with (`/home/ada/../../Volumes/x`), so it is flagged whole.
    if parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        into.insert(text.to_owned());
        return;
    }
    if NEVER_OUTSIDE.iter().any(|prefix| under(text, prefix))
        || rules
            .iter()
            .any(|rule| under(text, &rule.from) || under(text, &rule.to))
    {
        return;
    }
    into.insert(format!("/{first}/{second}"));
}

#[cfg(test)]
mod tests;
