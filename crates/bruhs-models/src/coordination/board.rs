//! The orchestration board: where each agent task stands between its first
//! turn and its merge.
//!
//! Lanes are derived from task state, verification children and linked pull
//! requests. Nobody drags a card into "Ready": a card is ready when its pull
//! request can merge, so the board cannot disagree with the work. The host
//! supplies each task's [`TaskLink`] (branch and pull requests it read); this
//! module only classifies, so every surface shows the same lanes.
use super::{CoordinatedTask, CoordinationSnapshot, LivingSpec, Relationship, TaskState};
use crate::{
    delivery::{Check, Pull},
    ids::ThreadId,
    EpochMs,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// A column on the board, in delivery order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    /// The agent is writing, or has written, changes without a reviewable PR.
    Building,
    /// An agent review is available or running, or PR checks need attention.
    Validating,
    /// A PR waits on people: review, requested changes or a conflict.
    InReview,
    /// Every open PR can merge now.
    Ready,
    /// Every linked PR merged; the card leaves the lanes.
    Done,
}

impl Lane {
    /// The lanes shown as columns; [`Lane::Done`] lives with archived work.
    pub const COLUMNS: [Self; 4] = [
        Self::Building,
        Self::Validating,
        Self::InReview,
        Self::Ready,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Building => "Building",
            Self::Validating => "Validating",
            Self::InReview => "In review",
            Self::Ready => "Ready",
            Self::Done => "Done",
        }
    }
}

/// What a status asks of the reader. Surfaces map it to Bruhs tokens:
/// action is persimmon, info blueberry, warning durian, danger lychee,
/// success pandan, neutral longan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Neutral,
    Info,
    Action,
    Warning,
    Danger,
    Success,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardStatus {
    pub label: String,
    pub tone: Tone,
    /// Work is in progress right now (an agent turn or running checks).
    pub busy: bool,
}

impl CardStatus {
    fn new(label: &str, tone: Tone, busy: bool) -> Self {
        Self {
            label: label.into(),
            tone,
            busy,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecksState {
    /// The forge reported no checks.
    None,
    Pending,
    Passing,
    Failing,
}

impl ChecksState {
    pub fn of(checks: &[Check]) -> Self {
        if checks.iter().any(Check::failed) {
            Self::Failing
        } else if checks.iter().any(Check::pending) {
            Self::Pending
        } else if checks.is_empty() {
            Self::None
        } else {
            Self::Passing
        }
    }
}

/// The part of a forge pull request the board needs, small enough to send
/// with every card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPull {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: PullState,
    pub checks: ChecksState,
    /// Forge review decision: `APPROVED`, `CHANGES_REQUESTED`,
    /// `REVIEW_REQUIRED`, or none when the repository requires no review.
    pub review_decision: Option<String>,
    /// `MERGEABLE`, `CONFLICTING` or `UNKNOWN` while the forge computes it.
    pub mergeable: String,
    /// Conversation comments plus submitted reviews.
    pub comments: u32,
    /// When the forge last changed the request; for a merged one, about when
    /// it merged.
    #[serde(default)]
    pub updated_at: Option<EpochMs>,
}

impl TaskPull {
    pub fn from_pull(pull: &Pull) -> Self {
        let state = match pull.state.to_ascii_uppercase().as_str() {
            "MERGED" => PullState::Merged,
            "CLOSED" => PullState::Closed,
            _ if pull.draft => PullState::Draft,
            _ => PullState::Open,
        };
        let comments = pull.comments.len().saturating_add(
            pull.reviews
                .iter()
                .filter(|review| !review.body.trim().is_empty())
                .count(),
        );
        Self {
            number: pull.number,
            title: pull.title.clone(),
            url: pull.url.clone(),
            state,
            checks: ChecksState::of(&pull.checks),
            review_decision: pull
                .review_decision
                .clone()
                .filter(|decision| !decision.is_empty()),
            mergeable: pull.mergeable.to_ascii_uppercase(),
            comments: u32::try_from(comments).unwrap_or(u32::MAX),
            updated_at: parse_utc(&pull.updated_at),
        }
    }

    fn open(&self) -> bool {
        matches!(self.state, PullState::Open | PullState::Draft)
    }

    /// The lane this one open PR puts its task in.
    fn lane(&self) -> Lane {
        if self.state == PullState::Draft {
            return Lane::Building;
        }
        if matches!(self.checks, ChecksState::Pending | ChecksState::Failing) {
            return Lane::Validating;
        }
        let approved_or_not_required =
            matches!(self.review_decision.as_deref(), None | Some("APPROVED"));
        if self.mergeable == "MERGEABLE" && approved_or_not_required {
            Lane::Ready
        } else {
            Lane::InReview
        }
    }

    /// What this PR is waiting on, for a card whose agent is not working.
    fn status(&self) -> CardStatus {
        match self.lane() {
            Lane::Building => CardStatus::new("Draft PR", Tone::Neutral, false),
            Lane::Validating if self.checks == ChecksState::Failing => {
                CardStatus::new("Checks failing", Tone::Danger, false)
            }
            Lane::Validating => CardStatus::new("Checks running", Tone::Info, true),
            Lane::InReview if self.mergeable == "CONFLICTING" => {
                CardStatus::new("Merge conflict", Tone::Danger, false)
            }
            Lane::InReview if self.review_decision.as_deref() == Some("CHANGES_REQUESTED") => {
                CardStatus::new("Changes requested", Tone::Warning, false)
            }
            Lane::InReview => CardStatus::new("Awaiting review", Tone::Warning, false),
            Lane::Ready => CardStatus::new("Mergeable", Tone::Success, false),
            Lane::Done => CardStatus::new("Merged", Tone::Success, false),
        }
    }
}

/// What the host found out about one task's code: the branch its working
/// directory is on and the pull requests opened from it or linked to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLink {
    #[serde(skip)]
    pub workspace_fingerprint: Option<String>,
    pub branch: Option<String>,
    pub pulls: Vec<TaskPull>,
}

/// Whether a review still matches the request, specification and workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewFreshness {
    MatchesTask,
    TaskChanged,
    SpecificationChanged,
    SpecificationUnavailable,
    WorkspaceChanged,
    ContextUnavailable,
}

/// An agent report to inspect, not an independently established test outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReview {
    pub task_id: ThreadId,
    pub state: TaskState,
    pub freshness: ReviewFreshness,
    pub spec_revision: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardCard {
    pub id: ThreadId,
    pub title: String,
    pub lane: Lane,
    pub status: CardStatus,
    pub project_path: String,
    pub branch: Option<String>,
    pub pulls: Vec<TaskPull>,
    pub model: String,
    /// The catalog name for `model`, for display.
    pub model_label: String,
    pub relationship: Relationship,
    pub parent_id: Option<ThreadId>,
    /// Delegated and forked tasks (each its own card).
    pub children: u32,
    pub active_children: u32,
    /// Verification runs folded into this card.
    pub verifications: u32,
    /// The newest report, including why it may no longer cover this task.
    #[serde(default)]
    pub verification: Option<VerificationReview>,
    pub approvals: u32,
    pub archived: bool,
    pub updated_at: EpochMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskBoard {
    pub revision: u64,
    pub cards: Vec<BoardCard>,
    /// The host is still reading branches or pull requests; ask again soon.
    #[serde(default)]
    pub refreshing: bool,
    /// The last pull request lookup that failed, for the reader to fix.
    #[serde(default)]
    pub link_error: Option<String>,
}

fn fold_into(task: &CoordinatedTask) -> Option<&ThreadId> {
    match task.relationship {
        Relationship::Root | Relationship::Delegate | Relationship::Fork => None,
        Relationship::Verify | Relationship::SideChat => task.parent_id.as_ref(),
    }
}

/// Whether one task gets its own card. Use [`BoardIndex`] for a whole snapshot.
pub fn has_card(task: &CoordinatedTask, snapshot: &CoordinationSnapshot) -> bool {
    fold_into(task).is_none_or(|parent| snapshot.tasks.iter().all(|task| &task.id != parent))
}

/// Worktree lookup and card construction share the same snapshot and parent lookup.
pub struct BoardIndex<'a> {
    snapshot: &'a CoordinationSnapshot,
    children: HashMap<&'a ThreadId, Vec<&'a CoordinatedTask>>,
}

impl<'a> BoardIndex<'a> {
    pub fn new(snapshot: &'a CoordinationSnapshot) -> Self {
        // Register every task before attaching children. A missing parent leaves
        // the child on the board, even when it is a verification or side chat.
        let mut children: HashMap<_, Vec<_>> = snapshot
            .tasks
            .iter()
            .map(|task| (&task.id, Vec::new()))
            .collect();
        for task in &snapshot.tasks {
            if let Some(siblings) = task.parent_id.as_ref().and_then(|id| children.get_mut(id)) {
                siblings.push(task);
            }
        }
        Self { snapshot, children }
    }

    /// Tasks with their own card, in snapshot order.
    pub fn card_tasks(&self) -> impl Iterator<Item = &'a CoordinatedTask> + '_ {
        self.snapshot
            .tasks
            .iter()
            .filter(|task| fold_into(task).is_none_or(|parent| !self.children.contains_key(parent)))
    }

    pub fn cards(&self, links: &BTreeMap<ThreadId, TaskLink>) -> Vec<BoardCard> {
        let mut cards = self
            .card_tasks()
            .map(|task| {
                card(
                    task,
                    &self.children[&task.id],
                    &self.snapshot.specs,
                    links.get(&task.id),
                )
            })
            .collect::<Vec<_>>();
        cards.sort_by(|a, b| {
            a.lane
                .cmp(&b.lane)
                .then_with(|| urgency(b).cmp(&urgency(a)))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        cards
    }
}

/// Every carded task in `snapshot`, most urgent first within each lane:
/// approvals, then failures, then the most recently updated.
pub fn cards(
    snapshot: &CoordinationSnapshot,
    links: &BTreeMap<ThreadId, TaskLink>,
) -> Vec<BoardCard> {
    BoardIndex::new(snapshot).cards(links)
}

fn urgency(card: &BoardCard) -> u8 {
    match card.status.tone {
        Tone::Action => 2,
        Tone::Danger => 1,
        _ => 0,
    }
}

fn card(
    task: &CoordinatedTask,
    children: &[&CoordinatedTask],
    specs: &[LivingSpec],
    link: Option<&TaskLink>,
) -> BoardCard {
    // All children here have a parent in the snapshot.
    let carded = children.iter().filter(|child| fold_into(child).is_none());
    let verifications = children
        .iter()
        .filter(|child| child.relationship == Relationship::Verify)
        .copied()
        .collect::<Vec<_>>();
    let pulls: Vec<TaskPull> = link
        .map(|link| {
            link.pulls
                .iter()
                .filter(|pull| belongs_to(task, pull))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let verification = verification_review(task, &verifications, specs, link);
    let (lane, pull_status) = lane(task, &pulls, verification.as_ref());
    let status = status(task, pull_status, verification.as_ref());
    let updated_at = children
        .iter()
        .map(|child| child.updated_at)
        .chain([task.updated_at])
        .max()
        .unwrap_or(task.updated_at);
    BoardCard {
        id: task.id.clone(),
        title: task.title.clone(),
        lane,
        status,
        project_path: task.project_path.clone(),
        branch: link.and_then(|link| link.branch.clone()),
        pulls,
        model: task.model.clone(),
        model_label: crate::agent::model_label(&task.model),
        relationship: task.relationship,
        parent_id: task.parent_id.clone(),
        children: count(carded.clone().count()),
        active_children: count(
            carded
                .filter(|child| child.state.active() || child.state == TaskState::Ready)
                .count(),
        ),
        verifications: count(verifications.len()),
        verification,
        approvals: count(task.approvals.len()),
        // Work that is running again belongs in the lanes even if a stale
        // archive mark survived.
        archived: task.archived_at.is_some()
            && !task.state.active()
            && task.state != TaskState::Ready,
        updated_at,
    }
}

/// Branch names get reused. A request that merged or closed before the task
/// existed is earlier work on the same name, not this task's; an open one
/// always counts, since a task may pick up an existing request.
fn belongs_to(task: &CoordinatedTask, pull: &TaskPull) -> bool {
    pull.open() || pull.updated_at.is_none_or(|at| at >= task.created_at)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The lane, and the status of the open PR that holds the task back (the
/// least advanced one), when there is one.
fn lane(
    task: &CoordinatedTask,
    pulls: &[TaskPull],
    verification: Option<&VerificationReview>,
) -> (Lane, Option<CardStatus>) {
    if let Some(behind) = pulls
        .iter()
        .filter(|pull| pull.open())
        .min_by_key(|pull| pull.lane())
    {
        return (behind.lane(), Some(behind.status()));
    }
    let idle = !task.state.active() && task.state != TaskState::Ready;
    if idle && merged_after_last_prompt(task, pulls) {
        return (
            Lane::Done,
            Some(CardStatus::new("Merged", Tone::Success, false)),
        );
    }
    if verification.is_some_and(|review| review.freshness == ReviewFreshness::MatchesTask) {
        (Lane::Validating, None)
    } else {
        (Lane::Building, None)
    }
}

fn verification_review(
    task: &CoordinatedTask,
    verifications: &[&CoordinatedTask],
    specs: &[LivingSpec],
    link: Option<&TaskLink>,
) -> Option<VerificationReview> {
    let latest = verifications
        .iter()
        .max_by_key(|run| (run.created_at, run.source_revision, run.updated_at))?;
    Some(VerificationReview {
        task_id: latest.id.clone(),
        state: latest.state,
        freshness: review_freshness(task, latest, specs, link),
        spec_revision: latest.spec_revision,
    })
}

fn review_freshness(
    task: &CoordinatedTask,
    review: &CoordinatedTask,
    specs: &[LivingSpec],
    link: Option<&TaskLink>,
) -> ReviewFreshness {
    if task.spec_id != review.spec_id {
        return ReviewFreshness::SpecificationChanged;
    }
    if let Some(spec_id) = &task.spec_id {
        let Some(spec) = specs.iter().find(|spec| &spec.id == spec_id) else {
            return ReviewFreshness::SpecificationUnavailable;
        };
        if review.spec_revision != Some(spec.revision) {
            return ReviewFreshness::SpecificationChanged;
        }
    }
    if task.working_path != review.working_path {
        return ReviewFreshness::WorkspaceChanged;
    }
    if review.source_revision.is_none() {
        return ReviewFreshness::ContextUnavailable;
    }
    // Compare the actual requests, so two messages in the same millisecond
    // cannot leave a stale report current. Bringing back an assistant answer
    // does not ask for new work and must not invalidate its own review.
    let requests = task
        .messages
        .iter()
        .filter(|message| message.role == "user");
    let reviewed_requests = review
        .source_context
        .iter()
        .filter(|message| message.role == "user");
    if !requests
        .map(|message| (message.at, message.text.as_str()))
        .eq(reviewed_requests.map(|message| (message.at, message.text.as_str())))
    {
        return ReviewFreshness::TaskChanged;
    }
    if review.state == TaskState::Completed {
        let (Some(saved), Some(current)) = (
            review.review_workspace.as_deref(),
            link.and_then(|link| link.workspace_fingerprint.as_deref()),
        ) else {
            return ReviewFreshness::ContextUnavailable;
        };
        if saved != current {
            return ReviewFreshness::WorkspaceChanged;
        }
    }
    ReviewFreshness::MatchesTask
}

/// Whether a merged request covers the task's latest work. A prompt sent
/// after the last merge is new work on the branch, so the card stays on the
/// board. A merge with no known time counts.
fn merged_after_last_prompt(task: &CoordinatedTask, pulls: &[TaskPull]) -> bool {
    let last_prompt = last_prompt(task);
    pulls
        .iter()
        .filter(|pull| pull.state == PullState::Merged)
        .any(|pull| pull.updated_at.is_none_or(|merged| merged >= last_prompt))
}

fn last_prompt(task: &CoordinatedTask) -> EpochMs {
    task.messages
        .iter()
        .filter(|message| message.role == "user")
        .map(|message| message.at)
        .max()
        .unwrap_or(task.created_at)
}

/// `YYYY-MM-DDTHH:MM:SS` UTC, as GitHub and GitLab report times; anything
/// else is unknown rather than guessed.
fn parse_utc(text: &str) -> Option<EpochMs> {
    let bytes = text.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let field = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (field(0..4)?, field(5..7)?, field(8..10)?);
    let (hour, minute, second) = (field(11..13)?, field(14..16)?, field(17..19)?);
    let zone = text
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if !matches!(zone, "Z" | "" | "+00:00")
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    EpochMs::new(seconds.checked_mul(1_000)?).ok()
}

fn status(
    task: &CoordinatedTask,
    pull_status: Option<CardStatus>,
    verification: Option<&VerificationReview>,
) -> CardStatus {
    match task.state {
        TaskState::Running => return CardStatus::new("Working", Tone::Info, true),
        TaskState::WaitingApproval => {
            return CardStatus::new("Needs approval", Tone::Action, false)
        }
        TaskState::WaitingChild => return CardStatus::new("Waiting on delegate", Tone::Info, true),
        TaskState::Ready => return CardStatus::new("Queued", Tone::Neutral, false),
        TaskState::Limited if task.resume_at.is_some() => {
            return CardStatus::new("Resumes at reset", Tone::Warning, false)
        }
        TaskState::Limited => return CardStatus::new("Usage limit", Tone::Warning, false),
        TaskState::Failed => return CardStatus::new("Failed", Tone::Danger, false),
        TaskState::Interrupted => return CardStatus::new("Interrupted", Tone::Warning, false),
        TaskState::Cancelled => return CardStatus::new("Stopped", Tone::Neutral, false),
        TaskState::Completed => {}
    }
    if let Some(status) = pull_status {
        return status;
    }
    if let Some(review) = verification {
        match review.freshness {
            ReviewFreshness::SpecificationUnavailable => {
                return CardStatus::new("Specification unavailable", Tone::Warning, false);
            }
            ReviewFreshness::ContextUnavailable => {
                return CardStatus::new("Review context unavailable", Tone::Warning, false);
            }
            ReviewFreshness::TaskChanged
            | ReviewFreshness::SpecificationChanged
            | ReviewFreshness::WorkspaceChanged => {
                return CardStatus::new("Review outdated", Tone::Warning, false);
            }
            ReviewFreshness::MatchesTask => {}
        }
        return match review.state {
            TaskState::Completed => CardStatus::new("Review ready", Tone::Action, false),
            TaskState::Failed => CardStatus::new("Verifier failed", Tone::Danger, false),
            TaskState::Interrupted => CardStatus::new("Review interrupted", Tone::Warning, false),
            TaskState::Limited => CardStatus::new("Verifier usage limit", Tone::Warning, false),
            TaskState::Cancelled => CardStatus::new("Review stopped", Tone::Neutral, false),
            TaskState::WaitingApproval => {
                CardStatus::new("Verifier needs approval", Tone::Action, false)
            }
            TaskState::Running | TaskState::WaitingChild | TaskState::Ready => {
                CardStatus::new("Verifying", Tone::Info, true)
            }
        };
    }
    CardStatus::new("Idle", Tone::Neutral, false)
}

#[cfg(test)]
mod tests;
