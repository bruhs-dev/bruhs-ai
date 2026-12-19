//! Thread-list sections shared by web and desktop.
//!
//! The thread sidebar's rules: pinned, active, a Working shelf, snooze, and
//! settled. Ranks are local. A missing rank means the
//! thread has not been dragged into a spot.

/// Index of the thread `delta` steps from `active` in `order`, wrapping at
/// both ends; with no active thread, ↓ starts at the top and ↑ at the bottom.
pub fn step_thread_index(order: &[&str], active: Option<&str>, delta: isize) -> Option<usize> {
    if order.is_empty() {
        return None;
    }
    let len = order.len();
    let current = active.and_then(|id| order.iter().position(|t| *t == id));
    Some(match current {
        Some(i) => {
            let step = delta.unsigned_abs() % len;
            if delta >= 0 {
                (i + step) % len
            } else {
                (i + len - step) % len
            }
        }
        None if delta >= 0 => 0,
        None => len - 1,
    })
}

/// Sidebar search: a case-insensitive match on the title or the project
/// name, so typing a project's name lists its threads.
pub fn thread_matches(project_name: &str, title: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || title.to_lowercase().contains(&q) || project_name.to_lowercase().contains(&q)
}

/// Idle threads older than this fold into Settled.
pub const SETTLED_AFTER_MS: i64 = 24 * 60 * 60 * 1000;

/// How long an Undo notification stays up.
pub const UNDO_MS: i64 = 5_000;

/// Whether a focused thread row received the platform's context-menu key.
pub fn is_thread_menu_key(key: &str, shift: bool) -> bool {
    key.eq_ignore_ascii_case("menu")
        || key.eq_ignore_ascii_case("contextmenu")
        || (shift && key.eq_ignore_ascii_case("f10"))
}

/// Whether a focused thread row received the delete shortcut: ⌘⌫ (or
/// Ctrl+Backspace), or the same with Delete. `command` is ⌘ or Ctrl; Shift
/// and Option/Alt make it another shortcut.
pub fn is_thread_delete_key(key: &str, command: bool, shift: bool, alt: bool) -> bool {
    command
        && !shift
        && !alt
        && (key.eq_ignore_ascii_case("backspace") || key.eq_ignore_ascii_case("delete"))
}

/// The thread menu's destructive row, and the card shortcut's name.
pub const THREAD_DELETE_LABEL: &str = "Delete thread";
/// What deleting a thread removes, under the question.
pub const THREAD_DELETE_DETAIL: &str = "This deletes the thread and its chat history.";

/// The question before a thread is deleted.
pub fn thread_delete_question(title: &str) -> String {
    format!("Delete \u{201c}{title}\u{201d}?")
}

/// Settings section that lists archived threads, and its empty state.
pub const ARCHIVED_THREADS_TITLE: &str = "Archived threads";
pub const ARCHIVED_THREADS_EMPTY: &str = "No archived threads";
/// Under the archive question: where the thread can come back from.
pub const THREAD_ARCHIVE_DETAIL: &str = "Restore this thread from Archived threads in Settings.";
/// What deleting an archived thread removes, under the question.
pub const ARCHIVED_DELETE_DETAIL: &str =
    "This deletes the archived thread, its draft and its chat history.";

/// The question before a thread is archived (when Settings asks first).
pub fn thread_archive_question(title: &str) -> String {
    format!("Archive \u{201c}{title}\u{201d}?")
}

/// An archived row's timing line: when it was archived, or for an older
/// record without that time, when it was last active. `age` is the app's
/// compact relative time ("3m", "2d").
pub fn archived_timing(archived: bool, age: &str) -> String {
    let when = if age == "now" {
        "just now".to_owned()
    } else {
        format!("{age} ago")
    };
    if archived {
        format!("Archived {when}")
    } else {
        format!("Last active {when}")
    }
}

/// The Archive card's heading: "1 archived thread", "3 archived threads".
pub fn archived_count(count: usize) -> String {
    if count == 1 {
        "1 archived thread".to_owned()
    } else {
        format!("{count} archived threads")
    }
}

/// Sidebar shelves, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarSection {
    Pinned,
    Active,
    Working,
    Snoozed,
    Settled,
}

/// What a drop does. `index` is the slot in the destination list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragEffect {
    None,
    PinAt(usize),
    UnpinAt(usize),
    ReorderPinned(usize),
    ReorderActive(usize),
    Settle,
    UnsettleAt(usize),
    WakeAt(usize),
}

/// One thread, borrowed, with the flags the list needs.
#[derive(Clone, Copy, Debug)]
pub struct SidebarFacts<'a> {
    pub id: &'a str,
    pub updated_at_ms: i64,
    pub idle_settle_after_ms: Option<i64>,
    pub pinned: bool,
    pub settled: bool,
    pub pin_rank: Option<i64>,
    pub active_rank: Option<i64>,
    pub snoozed_until_ms: Option<i64>,
    pub working: bool,
    pub needs_you: bool,
    pub active: bool,
    pub unread: bool,
}

/// Ids in shelf order. Each vec is top to bottom.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarGroups {
    pub pinned: Vec<String>,
    pub active: Vec<String>,
    pub working: Vec<String>,
    pub snoozed: Vec<String>,
    pub settled: Vec<String>,
}

impl SidebarGroups {
    /// The order keyboard navigation and ⌘1–9 walk, skipping closed shelves.
    pub fn flattened(&self, folds_open: FoldOpen) -> Vec<String> {
        let mut ids = Vec::new();
        ids.extend(self.pinned.iter().cloned());
        ids.extend(self.active.iter().cloned());
        if folds_open.working {
            ids.extend(self.working.iter().cloned());
        }
        if folds_open.snoozed {
            ids.extend(self.snoozed.iter().cloned());
        }
        if folds_open.settled {
            ids.extend(self.settled.iter().cloned());
        }
        ids
    }
}

/// Which folded shelves are expanded. Closed shelves stay in the groups
/// so their headers can show a count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldOpen {
    pub working: bool,
    pub snoozed: bool,
    pub settled: bool,
}

/// True while `now_ms` is still inside the five-second undo window.
pub fn undo_open(started_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(started_ms) < UNDO_MS && now_ms >= started_ms
}

/// A manually settled thread stays settled. Otherwise an idle, read thread
/// settles after [`SETTLED_AFTER_MS`], pin or not. Selecting a settled thread
/// keeps it in place under Settled instead of jumping it to the top. Working
/// and a thread that needs an answer stay up.
pub fn is_settled(facts: &SidebarFacts<'_>, now_ms: i64) -> bool {
    if facts.working || facts.needs_you {
        return false;
    }
    if facts.settled {
        return true;
    }
    if facts.unread {
        return false;
    }
    facts
        .idle_settle_after_ms
        .is_some_and(|age| now_ms.saturating_sub(facts.updated_at_ms) >= age)
}

fn snoozed(facts: &SidebarFacts<'_>, now_ms: i64) -> bool {
    facts.snoozed_until_ms.is_some_and(|until| until > now_ms) && !facts.needs_you
}

pub fn section(facts: &SidebarFacts<'_>, now_ms: i64, working_section: bool) -> SidebarSection {
    if snoozed(facts, now_ms) {
        return SidebarSection::Snoozed;
    }
    if is_settled(facts, now_ms) {
        return SidebarSection::Settled;
    }
    if facts.pinned {
        return SidebarSection::Pinned;
    }
    // An approval or a question comes back to the active list, ahead of the
    // Working shelf.
    if facts.needs_you {
        return SidebarSection::Active;
    }
    if facts.working && working_section {
        return SidebarSection::Working;
    }
    SidebarSection::Active
}

/// Bucket and sort. `working_section` folds streaming threads under Working
/// and orders Active by recency. With it off, saved ranks apply and
/// unranked threads sit above arranged ones.
pub fn group_threads(
    threads: &[SidebarFacts<'_>],
    now_ms: i64,
    working_section: bool,
) -> SidebarGroups {
    let mut pinned = Vec::new();
    let mut active = Vec::new();
    let mut working = Vec::new();
    let mut snoozed_rows = Vec::new();
    let mut settled = Vec::new();
    for facts in threads {
        match section(facts, now_ms, working_section) {
            SidebarSection::Pinned => pinned.push(*facts),
            SidebarSection::Active => active.push(*facts),
            SidebarSection::Working => working.push(*facts),
            SidebarSection::Snoozed => snoozed_rows.push(*facts),
            SidebarSection::Settled => settled.push(*facts),
        }
    }
    sort_ranked(&mut pinned, |facts| facts.pin_rank);
    if working_section {
        active.sort_by(|a, b| {
            b.needs_you
                .cmp(&a.needs_you)
                .then(b.updated_at_ms.cmp(&a.updated_at_ms))
                .then(a.id.cmp(b.id))
        });
    } else {
        sort_ranked(&mut active, |facts| facts.active_rank);
    }
    working.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms).then(a.id.cmp(b.id)));
    snoozed_rows.sort_by(|a, b| {
        a.snoozed_until_ms
            .cmp(&b.snoozed_until_ms)
            .then(a.id.cmp(b.id))
    });
    settled.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms).then(a.id.cmp(b.id)));
    SidebarGroups {
        pinned: ids(&pinned),
        active: ids(&active),
        working: ids(&working),
        snoozed: ids(&snoozed_rows),
        settled: ids(&settled),
    }
}

/// Unranked rows first, newest activity first. Ranked rows follow in rank
/// order. Equal keys fall back to id so the order is stable.
fn sort_ranked(rows: &mut [SidebarFacts<'_>], rank: impl Fn(&SidebarFacts<'_>) -> Option<i64>) {
    rows.sort_by(|a, b| match (rank(a), rank(b)) {
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, None) => b.updated_at_ms.cmp(&a.updated_at_ms).then(a.id.cmp(b.id)),
        (Some(left), Some(right)) => left.cmp(&right).then(a.id.cmp(b.id)),
    });
}

fn ids(rows: &[SidebarFacts<'_>]) -> Vec<String> {
    rows.iter().map(|facts| facts.id.to_string()).collect()
}

/// Where a drag lands. Drops into Working or Snooze do nothing: those
/// shelves are not places a thread is put by hand. Reordering the active
/// list is off while the Working section is on.
pub fn drag_effect(
    from: SidebarSection,
    onto: SidebarSection,
    index: usize,
    working_section: bool,
) -> DragEffect {
    if matches!(onto, SidebarSection::Working | SidebarSection::Snoozed) {
        return DragEffect::None;
    }
    if onto == SidebarSection::Settled {
        return if from == SidebarSection::Settled {
            DragEffect::None
        } else {
            DragEffect::Settle
        };
    }
    match (from, onto) {
        (SidebarSection::Pinned, SidebarSection::Pinned) => DragEffect::ReorderPinned(index),
        (SidebarSection::Pinned, SidebarSection::Active) => DragEffect::UnpinAt(index),
        (SidebarSection::Active, SidebarSection::Pinned) => DragEffect::PinAt(index),
        (SidebarSection::Active, SidebarSection::Active) => {
            if working_section {
                DragEffect::None
            } else {
                DragEffect::ReorderActive(index)
            }
        }
        (SidebarSection::Working, SidebarSection::Pinned) => DragEffect::PinAt(index),
        (SidebarSection::Working, SidebarSection::Active) => DragEffect::None,
        (SidebarSection::Snoozed, SidebarSection::Pinned) => DragEffect::PinAt(index),
        (SidebarSection::Snoozed, SidebarSection::Active) => DragEffect::WakeAt(index),
        (SidebarSection::Settled, SidebarSection::Pinned) => DragEffect::PinAt(index),
        (SidebarSection::Settled, SidebarSection::Active) => DragEffect::UnsettleAt(index),
        _ => DragEffect::None,
    }
}

/// Move `id` to `index` in `order`. An index past the end appends.
pub fn place_id(order: &[impl AsRef<str>], id: &str, index: usize) -> Vec<String> {
    let mut ids: Vec<String> = order
        .iter()
        .map(|item| item.as_ref().to_string())
        .filter(|item| item != id)
        .collect();
    let index = index.min(ids.len());
    ids.insert(index, id.to_string());
    ids
}

/// Ranks for a top-to-bottom list. `0` is the top.
pub fn ranks_for(ids: &[impl AsRef<str>]) -> Vec<(String, i64)> {
    ids.iter()
        .enumerate()
        .map(|(index, id)| {
            (
                id.as_ref().to_string(),
                i64::try_from(index).unwrap_or(i64::MAX),
            )
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeUnit {
    Minutes,
    Hours,
    Days,
}

impl SnoozeUnit {
    /// The custom snooze dialog's unit choices, in order.
    pub const ALL: [Self; 3] = [Self::Minutes, Self::Hours, Self::Days];

    /// Choice label, also the web `<select>` value.
    pub fn label(self) -> &'static str {
        match self {
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Days => "days",
        }
    }

    /// The unit for a choice label. Anything else means hours, the default.
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|unit| unit.label() == label)
            .unwrap_or(Self::Hours)
    }
}

/// A positive duration from `now_ms`. One day is 24 hours. `None` when the
/// amount is zero or the sum overflows.
pub fn snooze_after(now_ms: i64, amount: u64, unit: SnoozeUnit) -> Option<i64> {
    if amount == 0 {
        return None;
    }
    let unit_ms: u64 = match unit {
        SnoozeUnit::Minutes => 60_000,
        SnoozeUnit::Hours => 3_600_000,
        SnoozeUnit::Days => 86_400_000,
    };
    let delta = amount.checked_mul(unit_ms)?;
    now_ms.checked_add(i64::try_from(delta).ok()?)
}

/// Which preset snooze time a menu row offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeWhen {
    InAnHour,
    LaterToday,
    Tomorrow,
    NextWeek,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnoozePreset {
    pub when: SnoozeWhen,
    pub label: &'static str,
    pub until_ms: i64,
}

/// Soonest first: in an hour, later today (18:00 local, or three hours when
/// that has passed), tomorrow at 09:00, and a week from today at 09:00.
/// `utc_offset_minutes` is minutes east of UTC.
pub fn snooze_presets(now_ms: i64, utc_offset_minutes: i32) -> Vec<SnoozePreset> {
    let offset_ms = i64::from(utc_offset_minutes).saturating_mul(60_000);
    let local = now_ms.saturating_add(offset_ms);
    let day = 86_400_000;
    let day_start = local - local.rem_euclid(day);
    let local_minute = (local - day_start) / 60_000;
    let later = if local_minute < 18 * 60 {
        day_start + 18 * 3_600_000 - offset_ms
    } else {
        now_ms.saturating_add(3 * 3_600_000)
    };
    let at_local =
        |day_index: i64, minute: i64| day_start + day_index * day + minute * 60_000 - offset_ms;
    vec![
        SnoozePreset {
            when: SnoozeWhen::InAnHour,
            label: "In 1 hour",
            until_ms: now_ms.saturating_add(3_600_000),
        },
        SnoozePreset {
            when: SnoozeWhen::LaterToday,
            label: "Later today",
            until_ms: later,
        },
        SnoozePreset {
            when: SnoozeWhen::Tomorrow,
            label: "Tomorrow",
            until_ms: at_local(1, 9 * 60),
        },
        SnoozePreset {
            when: SnoozeWhen::NextWeek,
            label: "Next week",
            until_ms: at_local(7, 9 * 60),
        },
    ]
}

/// The thread menu row that opens the custom snooze dialog.
pub const SNOOZE_CUSTOM_LABEL: &str = "Custom…";
/// Title of the dialog that snoozes a thread until a chosen time.
pub const SNOOZE_CUSTOM_TITLE: &str = "Snooze until";

/// When the custom snooze dialog snoozes a thread to: a positive whole
/// `amount` of `unit` from now wins; otherwise `chosen_ms`, the picked date
/// and time, while it is still ahead. `None` leaves the dialog open.
pub fn custom_snooze_until(
    now_ms: i64,
    amount: &str,
    unit: SnoozeUnit,
    chosen_ms: Option<i64>,
) -> Option<i64> {
    match amount.trim().parse::<u64>() {
        Ok(amount) if amount > 0 => snooze_after(now_ms, amount, unit),
        _ => chosen_ms.filter(|&until| until > now_ms),
    }
}

/// What a thread card's menu needs to know about its thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadMenuFacts {
    pub pinned: bool,
    pub settled: bool,
    /// Snoozed until a time that is still ahead.
    pub snoozed: bool,
    /// The client currently cannot start another title request.
    pub title_action_disabled: bool,
    /// The thread is open and its composer holds a draft.
    pub has_draft: bool,
    pub has_project: bool,
    /// Whether this client archives threads (desktop), and whether it can
    /// archive this one now. `None` leaves the row out.
    pub archive: Option<bool>,
}

/// One row of a thread card's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadMenuEntry {
    /// Pin, or Unpin when pinned.
    Pin {
        pinned: bool,
    },
    /// Settle, or Unsettle when settled.
    Settle {
        settled: bool,
    },
    Wake,
    Snooze(SnoozePreset),
    /// Opens the custom snooze dialog.
    SnoozeCustom,
    ProjectSettings,
    Rename,
    /// Disabled when the client cannot start another title request.
    RegenerateTitle {
        enabled: bool,
    },
    DiscardDraft,
    /// Disabled while the thread runs.
    Archive {
        enabled: bool,
    },
    /// Always the last row, in the destructive color.
    Delete,
    /// Hairline between groups.
    Separator,
}

impl ThreadMenuEntry {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Pin { pinned: true } => "Unpin",
            Self::Pin { pinned: false } => "Pin",
            Self::Settle { settled: true } => "Unsettle",
            Self::Settle { settled: false } => "Settle",
            Self::Wake => "Wake thread",
            Self::Snooze(preset) => preset.label,
            Self::SnoozeCustom => SNOOZE_CUSTOM_LABEL,
            Self::ProjectSettings => "Project settings",
            Self::Rename => "Rename",
            Self::RegenerateTitle { .. } => "Regenerate title",
            Self::DiscardDraft => "Discard draft",
            Self::Archive { .. } => "Archive thread",
            Self::Delete => THREAD_DELETE_LABEL,
            Self::Separator => "",
        }
    }

    /// Whether the row can be chosen. Separators cannot.
    pub fn enabled(&self) -> bool {
        match self {
            Self::RegenerateTitle { enabled } | Self::Archive { enabled } => *enabled,
            Self::Separator => false,
            _ => true,
        }
    }

    /// Whether the row destroys data, so it reads in the danger color.
    pub fn destructive(&self) -> bool {
        matches!(self, Self::Delete)
    }
}

impl ThreadMenuFacts {
    pub fn shelf_actions(self) -> Vec<ThreadMenuEntry> {
        let mut rows = vec![
            ThreadMenuEntry::Pin {
                pinned: self.pinned,
            },
            ThreadMenuEntry::Settle {
                settled: self.settled,
            },
        ];
        if self.snoozed {
            rows.push(ThreadMenuEntry::Wake);
        }
        rows
    }

    pub fn edit_actions(self) -> Vec<ThreadMenuEntry> {
        let mut rows = vec![
            ThreadMenuEntry::Rename,
            ThreadMenuEntry::RegenerateTitle {
                enabled: !self.title_action_disabled,
            },
        ];
        if self.has_draft {
            rows.push(ThreadMenuEntry::DiscardDraft);
        }
        rows
    }

    pub fn removal_actions(self) -> impl Iterator<Item = ThreadMenuEntry> {
        self.archive
            .map(|enabled| ThreadMenuEntry::Archive { enabled })
            .into_iter()
            .chain([ThreadMenuEntry::Delete])
    }
}

/// A single-level thread menu with inline snooze presets.
pub fn thread_menu(
    facts: ThreadMenuFacts,
    now_ms: i64,
    utc_offset_minutes: i32,
) -> Vec<ThreadMenuEntry> {
    let mut rows = facts.shelf_actions();
    if facts.has_project {
        rows.push(ThreadMenuEntry::ProjectSettings);
    }
    rows.push(ThreadMenuEntry::Separator);
    rows.extend(
        snooze_presets(now_ms, utc_offset_minutes)
            .into_iter()
            .map(ThreadMenuEntry::Snooze),
    );
    rows.extend([ThreadMenuEntry::SnoozeCustom, ThreadMenuEntry::Separator]);
    rows.extend(facts.edit_actions());
    rows.push(ThreadMenuEntry::Separator);
    rows.extend(facts.removal_actions());
    rows
}

/// Apply thread title instructions to a candidate title.
///
/// A `prefix:` line is placed first. `max N` caps the length in characters.
/// Other lines stay on the instruction record for the person who wrote them;
/// this build does not send them to a model.
pub fn apply_title_instructions(title: &str, instructions: &str) -> String {
    let mut title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        title = "New thread".to_string();
    }
    let mut prefix: Option<String> = None;
    let mut max_chars: Option<usize> = None;
    for line in instructions.lines() {
        let line = line.trim();
        if let Some(rest) = strip_prefix_ignore_ascii_case(line, "prefix:") {
            let rest = rest.trim();
            if !rest.is_empty() {
                prefix = Some(rest.to_string());
            }
        } else if let Some(rest) = strip_prefix_ignore_ascii_case(line, "max ") {
            if let Some(n) = rest
                .split_whitespace()
                .next()
                .and_then(|token| token.parse().ok())
                .filter(|n: &usize| *n > 0)
            {
                max_chars = Some(n);
            }
        }
    }
    if let Some(prefix) = prefix {
        if !title.starts_with(&prefix) {
            title = format!("{prefix} {title}");
        }
    }
    if let Some(max_chars) = max_chars {
        if title.chars().count() > max_chars {
            title = title.chars().take(max_chars).collect::<String>();
            title = title.trim_end().to_string();
        }
    }
    title
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let mut value_chars = value.chars();
    for expected in prefix.chars() {
        let next = value_chars.next()?;
        if !next.eq_ignore_ascii_case(&expected) {
            return None;
        }
    }
    Some(&value[prefix.len()..])
}

#[cfg(test)]
mod tests;
