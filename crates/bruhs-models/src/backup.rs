//! Backup: one encrypted file with everything Bruhs keeps, and its restore.
//!
//! The wire types the server and the desktop share, the password rule,
//! names and ids, and the lines the desktop shows. Pure and wasm-safe: the
//! encryption lives in `bruhs-backup`, the file work in `bruhs-core`.

use serde::{Deserialize, Deserializer, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::crew::CREW_PROTOCOL;
use crate::EpochMs;

mod copy;
pub use copy::*;
mod paths;
pub use paths::*;

/// The newest manifest format this build reads.
pub const MANIFEST_FORMAT: u16 = 1;
/// A password has at least this many characters.
pub const MIN_PASSWORD_CHARS: usize = 12;
/// A password has at most this many UTF-8 bytes.
pub const MAX_PASSWORD_BYTES: usize = 1024;

/// What goes in besides the data folders.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(default)]
pub struct BackupOptions {
    /// Saved logins, keys and app tokens from the keychain.
    pub keychain: bool,
    /// Meeting audio files (transcripts always go in).
    pub audio: bool,
    /// The bruhs' browser profiles and their sign-ins.
    pub browser_profiles: bool,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            keychain: true,
            audio: true,
            browser_profiles: false,
        }
    }
}

/// The app a backup was made from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackupApp {
    #[default]
    Desktop,
    Web,
    /// An app a newer Bruhs added. Read only: requests refuse it.
    #[serde(other)]
    Other,
}

impl BackupApp {
    /// The app's name inside a sentence ("the desktop app").
    pub const fn label(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Web => "web",
            Self::Other => "other",
        }
    }
}

/// `POST /api/backup`. Write-only: deliberately no `Debug` or `Clone`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBackup {
    pub password: String,
    #[serde(default)]
    pub options: BackupOptions,
    #[serde(deserialize_with = "known")]
    pub app: BackupApp,
    /// The file the desktop's save dialog chose.
    pub destination: String,
    #[serde(default)]
    pub overwrite: bool,
}

/// `POST /api/backup/restore`. Write-only: deliberately no `Debug` or `Clone`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenBackup {
    pub source: OpenSource,
    pub password: String,
}

/// Where the backup to open is: a file on this computer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OpenSource {
    Path { path: String },
}

/// What a restore puts in place: an opened backup or a kept set.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RestoreSource {
    Staged {
        id: String,
    },
    PreRestore {
        stamp: String,
    },
    /// A source a newer Bruhs added. Read only: requests refuse it.
    #[serde(other)]
    Other,
}

/// Only so a `PendingRestore` can default its fields; an empty id is never
/// valid.
impl Default for RestoreSource {
    fn default() -> Self {
        Self::Staged { id: String::new() }
    }
}

/// `POST /api/backup/restore/apply`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApplyRestore {
    #[serde(deserialize_with = "known")]
    pub source: RestoreSource,
    /// The owner confirmed that their data will be replaced.
    pub replace: bool,
    #[serde(default)]
    pub from_desktop: bool,
}

/// The answer to an accepted apply, sent just before the server stops.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApplyAccepted {
    #[serde(default)]
    pub service_stopped: bool,
}

/// What a running job is doing.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobStep {
    Collecting,
    Keychain,
    Writing,
    Checking,
    Preparing,
    /// A step a newer Bruhs added.
    #[serde(other)]
    Other,
}

/// A make or open job.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum JobState {
    Running {
        done_bytes: u64,
        total_bytes: u64,
        step: JobStep,
    },
    Created {
        file: BackupFile,
    },
    Opened {
        preview: Box<RestorePreview>,
    },
    Failed {
        message: String,
    },
    /// A state a newer Bruhs added.
    #[serde(other)]
    Other,
}

/// The read-only `Other` fallbacks above let an older app decode a newer
/// server's answers. A request body never carries one.
trait Known {
    fn is_known(&self) -> bool;
}

impl Known for BackupApp {
    fn is_known(&self) -> bool {
        !matches!(self, Self::Other)
    }
}

impl Known for RestoreSource {
    fn is_known(&self) -> bool {
        !matches!(self, Self::Other)
    }
}

fn known<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Known,
{
    let value = T::deserialize(deserializer)?;
    if value.is_known() {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("unknown variant"))
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BackupJob {
    pub id: String,
    pub state: JobState,
}

/// A finished backup file.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BackupFile {
    pub name: String,
    pub bytes: u64,
    /// Where the desktop saved it.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// A path prefix a restore rewrites.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PathRewrite {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(default)]
pub struct BackupCounts {
    pub bruhs: u32,
    pub vault_entries: u32,
    pub keychain_items: u32,
    pub files: u64,
}

/// What an opened backup holds, shown before the owner confirms.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct RestorePreview {
    pub id: String,
    pub made_at_ms: EpochMs,
    pub made_on: BackupApp,
    pub app_version: String,
    pub source_home: String,
    #[serde(default)]
    pub rewrites: Vec<PathRewrite>,
    #[serde(default)]
    pub outside_home: Vec<String>,
    #[serde(default)]
    pub counts: BackupCounts,
    pub bytes: u64,
    #[serde(default)]
    pub has_web_part: bool,
    #[serde(default)]
    pub has_keychain: bool,
    #[serde(default)]
    pub has_audio: bool,
    #[serde(default)]
    pub has_browser_profiles: bool,
    #[serde(default)]
    pub skipped_links: u32,
    /// Owner files the backup left out by name (final review A minor).
    #[serde(default)]
    pub skipped_names: u32,
    /// Files that changed while the backup read them.
    #[serde(default)]
    pub changed_files: u32,
}

/// A manifest's release name is at most this many bytes, printable ASCII
/// (final review A minor): it is shown in the restore's confirmation.
pub const MANIFEST_VERSION_MAX_BYTES: usize = 64;
/// A manifest's home and roots are at most this many bytes each.
pub const MANIFEST_PATH_MAX_BYTES: usize = 4096;
/// A manifest's operating system name is at most this many bytes.
const MANIFEST_OS_MAX_BYTES: usize = 64;

/// Whether `path` is a plain absolute path: rooted, with no `.`, `..` or
/// prefix. A backup names only such roots, and a restore takes only them
/// (final review A minor: one rule for both).
pub fn clean_absolute(path: &str) -> bool {
    path == "/"
        || path.strip_prefix('/').is_some_and(|rest| {
            rest.split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..")
        })
}

/// Whether a home or root can be named in a manifest: a plain absolute
/// path ([`clean_absolute`]) of at most [`MANIFEST_PATH_MAX_BYTES`], with
/// no control or invisible character. Making a backup and opening one ask
/// the same (final review A minor).
pub fn root_text_fits(path: &str) -> bool {
    let visible = |c: char| {
        !c.is_control()
            && !matches!(
                c,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
            )
    };
    path.len() <= MANIFEST_PATH_MAX_BYTES && clean_absolute(path) && path.chars().all(visible)
}

/// Whether `version` can be a manifest's release name: printable ASCII of
/// at most [`MANIFEST_VERSION_MAX_BYTES`]. Making a backup and opening one
/// ask the same (final re-review m6).
pub fn release_name_fits(version: &str) -> bool {
    short_ascii(version, MANIFEST_VERSION_MAX_BYTES)
}

fn short_ascii(text: &str, max: usize) -> bool {
    text.len() <= max && text.chars().all(|c| c.is_ascii_graphic())
}

/// `manifest.json`, the last entry of a backup. No `deny_unknown_fields`: a
/// newer format is refused by its numbers ([`BackupManifest::readable`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BackupManifest {
    pub format: u16,
    pub app_version: String,
    pub made_at_ms: EpochMs,
    pub made_on: BackupApp,
    pub reactive_protocol: u32,
    #[serde(default)]
    pub web_db_version: Option<u32>,
    pub os: String,
    pub home: String,
    pub core_root: String,
    pub desktop_root: String,
    #[serde(default)]
    pub same_root: bool,
    #[serde(default)]
    pub options: BackupOptions,
    pub files: Vec<ManifestFile>,
    #[serde(default)]
    pub keychain_items: u32,
    #[serde(default)]
    pub skipped_links: u32,
    /// Owner files left out because a restore would refuse their names.
    #[serde(default)]
    pub skipped_names: u32,
    /// Files that changed while they were read; each holds the part there
    /// when the backup listed it (ruling B Task 6 I2).
    #[serde(default)]
    pub changed_files: u32,
    #[serde(default)]
    pub counts: BackupCounts,
}

impl BackupManifest {
    /// Whether the text a restore shows or keeps is within bounds (final
    /// review A minor): the release and system names short printable
    /// ASCII, the home and roots as [`root_text_fits`] asks. A manifest
    /// past them is damaged.
    pub fn text_fits(&self) -> bool {
        release_name_fits(&self.app_version)
            && short_ascii(&self.os, MANIFEST_OS_MAX_BYTES)
            && [&self.home, &self.core_root, &self.desktop_root]
                .iter()
                .all(|root| root_text_fits(root))
    }

    /// Whether this build can restore the backup: neither its format nor its
    /// crew protocol is newer than this build's.
    pub fn readable(&self) -> Result<(), &'static str> {
        if self.format > MANIFEST_FORMAT || self.reactive_protocol > CREW_PROTOCOL {
            Err(NEWER_BACKUP)
        } else {
            Ok(())
        }
    }
}

/// One file in the archive with its size and SHA-256 (lowercase hex).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// How much each option adds.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(default)]
pub struct BackupSizes {
    pub data_bytes: u64,
    pub audio_bytes: u64,
    pub browser_bytes: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(default)]
pub struct LastBackup {
    pub made_at_ms: EpochMs,
    pub app: BackupApp,
    pub bytes: u64,
}

/// A restore scheduled to finish when Bruhs starts again.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct PendingRestore {
    pub source: RestoreSource,
    pub created_at_ms: EpochMs,
}

/// A set of data kept from before a restore.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct PreRestoreInfo {
    pub stamp: String,
    pub made_at_ms: EpochMs,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct StagedRestore {
    pub preview: RestorePreview,
}

/// `GET /api/backup`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct BackupOverview {
    pub supported: bool,
    pub sizes: BackupSizes,
    pub keychain_items: u32,
    pub outside_roots: Vec<String>,
    pub last: Option<LastBackup>,
    pub job: Option<BackupJob>,
    pub pending: Option<PendingRestore>,
    pub staged: Option<StagedRestore>,
    pub pre_restores: Vec<PreRestoreInfo>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct RestoreResult {
    pub applied_at_ms: EpochMs,
    pub stamp: String,
    pub warnings: Vec<String>,
}

/// `GET /api/backup/restore/status`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct RestoreStatus {
    pub pending: Option<PendingRestore>,
    pub result: Option<RestoreResult>,
}

/// The switches in Make a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    Keychain,
    Audio,
    Browsers,
}

/// The password as the key derivation takes it: Unicode NFC, so an "é"
/// typed as one code point on one computer and as "e" plus an accent on
/// another opens the same backup. Every create and open derives from this,
/// never from the typed string. Callers hold the result in `Zeroizing`
/// (this crate has no `zeroize`).
pub fn normalize_password(password: &str) -> String {
    password.nfc().collect()
}

/// A backup password, judged in its [`normalize_password`] form: at least
/// [`MIN_PASSWORD_CHARS`] characters, at most [`MAX_PASSWORD_BYTES`] bytes,
/// no control characters and not only whitespace.
pub fn validate_password(password: &str) -> Result<(), &'static str> {
    // Checked on the typed bytes first, so a huge input is never normalized.
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(PASSWORD_LONG);
    }
    let normalized = normalize_password(password);
    if normalized.len() > MAX_PASSWORD_BYTES {
        Err(PASSWORD_LONG)
    } else if normalized.chars().any(char::is_control) {
        Err(PASSWORD_CONTROL)
    } else if normalized.chars().count() < MIN_PASSWORD_CHARS {
        Err(PASSWORD_SHORT)
    } else if normalized.chars().all(char::is_whitespace) {
        Err(PASSWORD_BLANK)
    } else {
        Ok(())
    }
}

/// The error for a password typed twice, if any. The two match when their
/// [`normalize_password`] forms do, since that is what the key comes from.
pub fn password_pair_error(first: &str, second: &str) -> Option<&'static str> {
    match validate_password(first) {
        Err(message) => Some(message),
        Ok(()) if normalize_password(first) != normalize_password(second) => Some(PASSWORDS_DIFFER),
        Ok(()) => None,
    }
}

/// `"{n} {one}"` when `n` is 1, else `"{n} {other}"`.
fn plural(n: u64, one: &str, other: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { other })
}

/// The extension every backup file has.
pub const BACKUP_EXTENSION: &str = "bruhsbak";

/// The file name a backup is written under: `name` as it is when its
/// extension is already [`BACKUP_EXTENSION`], else `name` with it appended
/// (`notes` becomes `notes.bruhsbak`, `x.zip` becomes `x.zip.bruhsbak`). A
/// leading dot doesn't start an extension, as `Path::extension` reads it.
pub fn with_backup_extension(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name[dot + 1..] == *BACKUP_EXTENSION => name.to_owned(),
        _ => format!("{name}.{BACKUP_EXTENSION}"),
    }
}

/// The filled [`SERVER_ANSWERED`].
pub fn server_answered(status: u16) -> String {
    fill(SERVER_ANSWERED, &[("status", &status.to_string())])
}

/// `bruhs-backup-YYYY-MM-DD-HHMM.bruhsbak`, in UTC.
pub fn backup_file_name(made_at_ms: EpochMs) -> String {
    let (year, month, day, hour, minute) = utc_parts(made_at_ms);
    format!("bruhs-backup-{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}.bruhsbak")
}

/// `YYYY-MM-DD HH:MM UTC`.
pub fn format_utc(at: EpochMs) -> String {
    let (year, month, day, hour, minute) = utc_parts(at);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// Year, month, day, hour and minute in UTC, from the civil calendar
/// (Howard Hinnant's `civil_from_days`), with no time-zone data.
fn utc_parts(at: EpochMs) -> (i64, i64, i64, i64, i64) {
    let minutes = at.as_millis().div_euclid(60_000);
    let days = minutes.div_euclid(1440);
    let minute_of_day = minutes.rem_euclid(1440);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day, minute_of_day / 60, minute_of_day % 60)
}

/// A job, upload or staged-restore id: 32 lowercase hex characters.
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(is_lower_hex)
}

/// A kept set's stamp: `YYYY-MM-DD-HHMM-<4 lowercase hex>`.
pub fn valid_stamp(stamp: &str) -> bool {
    let bytes = stamp.as_bytes();
    bytes.len() == 20
        && bytes.iter().enumerate().all(|(index, &byte)| match index {
            4 | 7 | 10 | 15 => byte == b'-',
            16..=19 => is_lower_hex(byte),
            _ => byte.is_ascii_digit(),
        })
}

fn is_lower_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

/// A size in 1000-based units: "0 B", "512 KB", "1.2 MB", "3.4 GB". Whole
/// numbers up to KB, one decimal from MB up.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let exact = u128::from(bytes);
    let kilobytes = (exact + 500) / 1000;
    if kilobytes < 1000 {
        return format!("{kilobytes} KB");
    }
    let units = [
        ("MB", 1_000_000_u128),
        ("GB", 1_000_000_000),
        ("TB", 1_000_000_000_000),
    ];
    let mut tenths = 0;
    let mut name = "TB";
    for (unit, size) in units {
        tenths = (exact * 10 + size / 2) / size;
        name = unit;
        if tenths < 10_000 {
            break;
        }
    }
    format!("{}.{} {name}", tenths / 10, tenths % 10)
}

/// Puts named values into a copy template in one pass, so a value that
/// itself holds braces (a path) is never read as a placeholder.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let name = &after[..close];
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value, close))
        });
        match value {
            Some((value, close)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What an opened backup holds, as label and value pairs: when it was
/// made, whether a newer Bruhs than `running` made it, what it holds, how its
/// paths move, and what it lacks.
pub fn preview_facts(preview: &RestorePreview, running: &str) -> Vec<(&'static str, String)> {
    let counts = preview.counts;
    let holds = fill(
        PREVIEW_COUNTS,
        &[
            (
                "bruhs",
                &plural(u64::from(counts.bruhs), COUNT_BRUH, COUNT_BRUHS),
            ),
            (
                "entries",
                &plural(
                    u64::from(counts.vault_entries),
                    COUNT_VAULT_ENTRY,
                    COUNT_VAULT_ENTRIES,
                ),
            ),
            (
                "items",
                &plural(
                    u64::from(counts.keychain_items),
                    COUNT_KEYCHAIN_ITEM,
                    COUNT_KEYCHAIN_ITEMS,
                ),
            ),
            ("files", &plural(counts.files, COUNT_FILE, COUNT_FILES)),
            ("size", &format_bytes(preview.bytes)),
        ],
    );
    let made = fill(
        PREVIEW_MADE,
        &[
            ("date", &format_utc(preview.made_at_ms)),
            ("app", preview.made_on.label()),
            ("version", &preview.app_version),
        ],
    );
    let mut facts = vec![(PREVIEW_MADE_LABEL, made)];
    if crate::updates::is_newer(&preview.app_version, running) {
        facts.push((
            PREVIEW_NEWER_LABEL,
            fill(PREVIEW_NEWER, &[("running", running)]),
        ));
    }
    facts.push((PREVIEW_HOLDS_LABEL, holds));
    facts.extend(preview.rewrites.iter().map(|rewrite| {
        (
            PREVIEW_PATHS_LABEL,
            fill(
                PREVIEW_REWRITE,
                &[("from", &rewrite.from), ("to", &rewrite.to)],
            ),
        )
    }));
    if !preview.outside_home.is_empty() {
        facts.push((PREVIEW_OUTSIDE_LABEL, preview.outside_home.join(", ")));
    }
    let mut missing: Vec<String> = [
        (preview.has_web_part, PREVIEW_WEB),
        (!preview.has_keychain, PREVIEW_NO_KEYCHAIN),
        (!preview.has_audio, PREVIEW_NO_AUDIO),
        (!preview.has_browser_profiles, PREVIEW_NO_BROWSERS),
    ]
    .into_iter()
    .filter(|&(lacks, _)| lacks)
    .map(|(_, what)| what.to_owned())
    .collect();
    missing.extend(counted(
        preview.skipped_links,
        PREVIEW_SKIPPED_LINK,
        PREVIEW_SKIPPED_LINKS,
    ));
    missing.extend(counted(
        preview.skipped_names,
        PREVIEW_SKIPPED_NAME,
        PREVIEW_SKIPPED_NAMES,
    ));
    if !missing.is_empty() {
        facts.push((PREVIEW_MISSING_LABEL, missing.join(", ")));
    }
    facts.extend(
        counted(
            preview.changed_files,
            PREVIEW_CHANGED_FILE,
            PREVIEW_CHANGED_FILES,
        )
        .map(|line| (PREVIEW_CHANGED_LABEL, line)),
    );
    facts
}

/// The progress line of a running job; `None` once it has finished.
pub fn job_line(state: &JobState) -> Option<String> {
    let JobState::Running {
        done_bytes,
        total_bytes,
        step,
    } = state
    else {
        return None;
    };
    let template = match step {
        JobStep::Collecting => JOB_COLLECTING,
        JobStep::Keychain => JOB_KEYCHAIN,
        JobStep::Writing => JOB_WRITING,
        JobStep::Checking => JOB_CHECKING,
        JobStep::Preparing => JOB_PREPARING,
        JobStep::Other => JOB_WORKING,
    };
    Some(fill(
        template,
        &[
            ("done", &format_bytes(*done_bytes)),
            ("total", &format_bytes(*total_bytes)),
        ],
    ))
}

/// A kept set in the Kept from earlier restores group.
pub fn pre_restore_line(info: &PreRestoreInfo) -> String {
    fill(
        PRE_RESTORE_LINE,
        &[
            ("date", &format_utc(info.made_at_ms)),
            ("size", &format_bytes(info.bytes)),
        ],
    )
}

/// A kept set's row title; its size goes under it.
pub fn pre_restore_title(info: &PreRestoreInfo) -> String {
    fill(PRE_RESTORE_TITLE, &[("date", &format_utc(info.made_at_ms))])
}

/// The line under the title.
pub fn last_backup_line(last: &LastBackup) -> String {
    fill(
        LAST_BACKUP_LINE,
        &[
            ("date", &format_utc(last.made_at_ms)),
            ("app", last.app.label()),
            ("size", &format_bytes(last.bytes)),
        ],
    )
}

/// A switch's label.
pub fn option_label(kind: OptionKind) -> &'static str {
    match kind {
        OptionKind::Keychain => KEYCHAIN_OPTION,
        OptionKind::Audio => AUDIO_OPTION,
        OptionKind::Browsers => BROWSERS_OPTION,
    }
}

/// The line under a switch: its item count or size. `amount` is the item
/// count for [`OptionKind::Keychain`] and a byte size for the others.
pub fn option_amount_line(kind: OptionKind, amount: u64) -> String {
    match kind {
        _ if amount == 0 => OPTION_NONE.into(),
        OptionKind::Keychain => plural(amount, COUNT_ITEM, COUNT_ITEMS),
        OptionKind::Audio | OptionKind::Browsers => format_bytes(amount),
    }
}

/// The line once a backup is saved.
pub fn created_line(file: &BackupFile) -> String {
    fill(
        CREATED_DESKTOP,
        &[("name", &file.name), ("size", &format_bytes(file.bytes))],
    )
}

/// The note for data under a path override outside the roots (D23), if
/// there is any.
pub fn outside_roots_line(outside: &[String]) -> Option<String> {
    (!outside.is_empty()).then(|| fill(OUTSIDE_ROOTS, &[("list", &outside.join(", "))]))
}

/// The filled [`NO_SPACE`]: `needed` more bytes must be freed.
pub fn no_space(needed: u64) -> String {
    fill(NO_SPACE, &[("size", &format_bytes(needed))])
}

/// The warning for owner files and folders a backup left out by name, if
/// it left any out.
pub fn skipped_names_line(skipped: u32) -> Option<String> {
    counted(skipped, SKIPPED_NAME, SKIPPED_NAMES)
}

/// `one` or `other` filled with `n`, or `None` for zero.
fn counted(n: u32, one: &str, other: &str) -> Option<String> {
    let template = match n {
        0 => return None,
        1 => one,
        _ => other,
    };
    Some(fill(template, &[("n", &n.to_string())]))
}

/// The warning for files that changed while a backup read them, if any.
pub fn changed_files_line(changed: u32) -> Option<String> {
    counted(changed, CHANGED_FILE, CHANGED_FILES)
}

/// The warning for keychain items a catalog names but the keychain
/// doesn't hold, if any.
pub fn missing_items_line(missing: u32) -> Option<String> {
    counted(missing, MISSING_ITEM, MISSING_ITEMS)
}

/// The warning for today's keychain items a restore couldn't remove, if
/// any (final review B-I2).
pub fn items_stayed_line(stayed: u32) -> Option<String> {
    counted(stayed, ITEM_STAYED, ITEMS_STAYED)
}

/// The warning for a bruh whose browser was still busy, so its profile
/// stayed out of the backup.
pub fn browser_busy_line(name: &str) -> String {
    fill(BROWSER_BUSY, &[("name", name)])
}

#[cfg(test)]
mod tests;
