//! Device-scoped projection of the running native desktop. No credential-form data.
use crate::logic::app_link::{
    PromptDestination, PromptLinkError, PromptModel, PromptPullRequest, PromptRepository,
};
use crate::logic::user_question::{QuestionAnswer, QuestionReply, UserQuestion};
use crate::Uuid;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod markdown;
mod pin;
pub mod tasks;
pub use markdown::*;
pub use pin::*;

/// Matches the local workspace bridge's input frame.
pub const REQUEST_BYTES: usize = 64 * 1024;
/// Half a frame bounds phone snapshots and leaves room for metadata.
pub const RESPONSE_BYTES: usize = REQUEST_BYTES / 2;
/// Worst-case JSON escaping needs six bytes per input byte; leave two shares for metadata.
pub const TEXT_BYTES: usize = RESPONSE_BYTES / 8;
/// Reuses the local workspace bridge's page count.
pub const PAGE_SIZE: usize = crate::reactive::HISTORY_LIMIT;
/// Matches the desktop client's initial SSE network cadence. One snapshot per tick.
pub const REFRESH_MS: u64 = 1000;

/// A local reply in the paired device's workspace. Its ID becomes the
/// command ID when the computer can reserve a sequence number.
#[derive(Clone, Deserialize, Serialize, Debug, PartialEq, Eq)]
pub struct MobileQueuedPrompt {
    pub id: Uuid,
    pub thread_id: String,
    pub text: String,
    /// Terminal failures stay visible without blocking later replies.
    pub issue: Option<String>,
}

impl MobileQueuedPrompt {
    pub fn matches(&self, thread: &str, text: &str) -> bool {
        self.thread_id == thread && self.text == text.trim() && self.issue.is_none()
    }

    pub fn action(&self) -> MobileAction {
        MobileAction::Prompt {
            thread_id: self.thread_id.clone(),
            text: self.text.clone(),
        }
    }
}

pub fn valid_mobile_prompt(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= RESPONSE_BYTES && !text.trim_start().starts_with('/')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileScope {
    TerminalInput,
    Terminal,
    Read,
    Prompt,
    Approve,
    Diff,
    LinkedDrafts,
    Usage,
}
pub type MobileScopes = BTreeSet<MobileScope>;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileDevice {
    pub id: Uuid,
    pub name: String,
    pub scopes: MobileScopes,
    pub expires_at_ms: i64,
    pub last_seen_ms: Option<i64>,
    pub revoked: bool,
}
/// Private bootstrap input. Deliberately has no Debug implementation.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MobilePairInput {
    pub secret: String,
    pub name: String,
}
/// Private issuance response. Raw tokens never enter the desktop's device catalog.
#[derive(Deserialize, Serialize)]
pub struct MobilePairResult {
    /// Issued only during an explicit pinned Remote pairing, never in the QR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_token: Option<String>,
    pub token: String,
    pub device: MobileDevice,
    pub next_sequence: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileSessionInfo {
    pub device: MobileDevice,
    pub next_sequence: u64,
    pub last_command: Option<MobileCommandReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileCommand {
    pub id: Uuid,
    pub sequence: u64,
    pub action: MobileAction,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MobileAction {
    TerminalInput {
        session: Uuid,
        input: TerminalInput,
    },
    SetModel {
        thread_id: String,
        expected_model: String,
        model: String,
    },
    Prompt {
        thread_id: String,
        text: String,
    },
    Permission {
        thread_id: String,
        turn_generation: u64,
        request_id: String,
        review_hash: String,
        decision: MobileDecision,
    },
    AnswerQuestion {
        thread_id: String,
        turn_generation: u64,
        request_id: String,
        review_hash: String,
        reply: MobileQuestionReply,
    },
    OpenLinkedDraft {
        target: MobileLinkTarget,
    },
    ContinueLinkedDraft {
        link_id: Uuid,
        choice: MobileLinkChoice,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TerminalInput {
    Text(String),
    Enter,
    Backspace,
    Tab,
    Escape,
    Interrupt,
    Up,
    Down,
    Left,
    Right,
}
impl TerminalInput {
    pub fn valid(&self) -> bool {
        match self {
            Self::Text(s) => !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control),
            _ => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileConsole {
    pub session: Uuid,
    pub text: String,
}

impl MobileAction {
    pub fn scope(&self) -> MobileScope {
        match self {
            Self::TerminalInput { .. } => MobileScope::TerminalInput,
            Self::SetModel { .. } | Self::Prompt { .. } | Self::AnswerQuestion { .. } => {
                MobileScope::Prompt
            }
            Self::Permission { .. } => MobileScope::Approve,
            Self::OpenLinkedDraft { .. } | Self::ContinueLinkedDraft { .. } => {
                MobileScope::LinkedDrafts
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileLinkTarget {
    /// Desktop-owned project identity. Never accept a local path from a phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<Uuid>,
    pub repository: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub pull_request: Option<String>,
}

impl MobileLinkTarget {
    /// The host validates the target without accepting prompt text or an execution path.
    pub fn destination(&self) -> Result<PromptDestination, PromptLinkError> {
        if self.project_id.is_some() && (self.repository.is_some() || self.pull_request.is_some()) {
            return Err(PromptLinkError::DuplicateTarget);
        }
        if let Some(pull) = &self.pull_request {
            if self.repository.is_some() || self.provider.is_some() || self.model.is_some() {
                return Err(PromptLinkError::DuplicateTarget);
            }
            return PromptPullRequest::parse(pull)
                .map(PromptDestination::PullRequest)
                .ok_or(PromptLinkError::PullRequest);
        }
        let repository = self
            .repository
            .as_deref()
            .map(|repository| {
                PromptRepository::parse(repository).ok_or(PromptLinkError::Repository)
            })
            .transpose()?;
        let model = PromptModel::parse(self.provider.as_deref(), self.model.as_deref())?;
        Ok(PromptDestination::New { repository, model })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileLinkChoice {
    Clone,
    Checkout,
    WithoutProject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MobileLinkStatus {
    Preparing,
    MissingRepository {
        repository: String,
        clone_parent: Option<String>,
        error: Option<String>,
    },
    Checkout {
        project: String,
        error: Option<String>,
    },
    Ready {
        thread_id: String,
        model: String,
        model_fallback: bool,
        without_project: bool,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileLinkedDraft {
    pub link_id: Uuid,
    #[serde(flatten)]
    pub state: MobileLinkStatus,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileDecision {
    Allow,
    Deny,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MobileCommandOutcome {
    Pending,
    Accepted {
        queued: bool,
    },
    Rejected {
        reason: String,
    },
    /// Reservation reached disk, but completion cannot be established. Never replay it.
    Unconfirmed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileCommandReceipt {
    pub id: Uuid,
    pub sequence: u64,
    pub outcome: MobileCommandOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileThreadState {
    Idle,
    Running,
    NeedsApproval,
    LaptopAction,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileTurn {
    Running { started_at_ms: i64 },
    Finished,
    Failed,
    Stopped,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileThread {
    /// Latest context meter for this visible thread. No device or account usage data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<crate::logic::context_meter::ContextReading>,
    /// Older desktops and threads without an assistant response have no turn metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn: Option<MobileTurn>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    pub id: String,
    pub title: String,
    pub project: String,
    pub updated_at_ms: i64,
    pub state: MobileThreadState,
    #[serde(default)]
    pub needs_answer: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileThreadPage {
    pub threads: Vec<MobileThread>,
    pub next_offset: Option<usize>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub index: usize,
    pub role: String,
    pub text: String,
    pub byte_offset: usize,
    pub full_bytes: usize,
    pub streaming: bool,
    /// A safe, user-facing explanation for an interrupted turn, never raw CLI output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    pub reference: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobilePermission {
    pub request_id: String,
    pub turn_generation: u64,
    pub tool: String,
    pub input: String,
    pub review_hash: String,
    /// Oversized/incomplete reviews can be denied, but must be allowed on the laptop.
    pub can_allow: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileQuestion {
    pub request_id: String,
    pub turn_generation: u64,
    pub review_hash: String,
    pub questions: Vec<UserQuestion>,
    pub responding: bool,
    pub error: Option<String>,
    #[serde(default)]
    pub can_attach: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markdown: Vec<MobileQuestionMarkdown>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MobileQuestionReply {
    Answer { answers: Vec<MobileQuestionAnswer> },
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileQuestionAnswer {
    pub selected: Vec<usize>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<crate::Uuid>,
}

impl From<MobileQuestionReply> for QuestionReply {
    fn from(reply: MobileQuestionReply) -> Self {
        match reply {
            MobileQuestionReply::Skip => Self::Skip,
            MobileQuestionReply::Answer { answers } => Self::Answer {
                answers: answers
                    .into_iter()
                    .map(|answer| QuestionAnswer {
                        selected: answer.selected,
                        text: answer.text,
                        attachments: answer.attachments,
                    })
                    .collect(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileThreadSnapshot {
    pub thread: MobileThread,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub messages: Vec<MobileMessage>,
    pub next_before: Option<usize>,
    pub permission: Option<MobilePermission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<MobileQuestion>,
    pub queued_prompts: usize,
    pub laptop_action_required: bool,
}

impl MobileThreadSnapshot {
    /// Check a decision against the visible request or a fresh read before
    /// submitting it. Device access and final authorization belong to the host.
    pub fn matches_permission(&self, action: &MobileAction) -> bool {
        let MobileAction::Permission {
            thread_id,
            turn_generation,
            request_id,
            review_hash,
            decision,
        } = action
        else {
            return false;
        };
        self.thread.id == *thread_id
            && self.permission.as_ref().is_some_and(|request| {
                request.turn_generation == *turn_generation
                    && request.request_id == *request_id
                    && request.review_hash == *review_hash
                    && (*decision == MobileDecision::Deny || request.can_allow)
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileTextPage {
    pub text: String,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub revision: String,
    pub source_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MobileRead {
    Console,
    Terminal,
    Models {
        thread_id: Option<String>,
        project_id: Option<Uuid>,
    },
    Projects,
    Limits {
        environment: Option<String>,
    },
    History(MobileUsageQuery),
    LinkedDraft {
        link_id: Uuid,
    },
    Threads {
        offset: usize,
    },
    Thread {
        thread_id: String,
        before: Option<usize>,
    },
    Message {
        thread_id: String,
        index: usize,
        reference: String,
        offset: usize,
        revision: Option<String>,
    },
    Diff {
        thread_id: String,
        offset: usize,
        revision: Option<String>,
    },
    QuestionLink(MobileQuestionLink),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileQuestionLink {
    pub thread_id: String,
    pub request_id: String,
    pub turn_generation: u64,
    pub review_hash: String,
    pub link: String,
    pub offset: usize,
    pub revision: Option<String>,
}

impl MobileRead {
    pub fn scope(&self) -> MobileScope {
        match self {
            Self::Console => MobileScope::TerminalInput,
            Self::Terminal => MobileScope::Terminal,
            Self::Models {
                thread_id: Some(_), ..
            } => MobileScope::Prompt,
            Self::Models { .. } | Self::LinkedDraft { .. } | Self::Projects => {
                MobileScope::LinkedDrafts
            }
            Self::Limits { .. } | Self::History(_) => MobileScope::Usage,
            Self::Diff { .. } | Self::QuestionLink(_) => MobileScope::Diff,
            _ => MobileScope::Read,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum MobileReadReply {
    Console(Option<MobileConsole>),
    Terminal(Option<String>),
    History(Box<MobileUsageHistory>),
    Models(Vec<crate::runtime_models::ModelChoice>),
    Projects(Vec<MobileProject>),
    Limits(MobileLimits),
    LinkedDraft(MobileLinkedDraft),
    Threads(MobileThreadPage),
    Thread(Box<MobileThreadSnapshot>),
    Text(MobileTextPage),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileProject {
    /// Only listed project IDs are valid destinations for new threads on this host.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub existing_only: bool,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub branch: Option<String>,
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MobileUsageQuery {
    /// Zero denotes the rolling 24-hour view.
    pub days: u16,
    pub providers: u8,
    pub environments: Option<Vec<String>>,
}

impl Default for MobileUsageQuery {
    fn default() -> Self {
        Self {
            days: 30,
            providers: crate::agent_extensions::ALL_USAGE_PROVIDERS,
            environments: None,
        }
    }
}

/// Bounded chart series. No raw receipts, prompts, session IDs or account names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MobileUsageSeries {
    pub provider: crate::agent::AgentProvider,
    pub sessions: u64,
    pub total: crate::agent_extensions::UsageTotal,
    /// Processed tokens and estimated USD in the order of the chart labels.
    pub points: Vec<(u64, Option<f64>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MobileUsageHistory {
    pub environments: Vec<String>,
    pub partial: bool,
    pub loaded_at: i64,
    pub total: crate::agent_extensions::UsageTotal,
    pub cost: crate::agent_extensions::UsageEstimate,
    pub savings: Option<f64>,
    pub savings_partial: bool,
    pub labels: Vec<String>,
    pub series: Vec<MobileUsageSeries>,
    pub models: Vec<(
        crate::agent::AgentProvider,
        String,
        crate::agent_extensions::UsageTotal,
    )>,
    pub more_models: bool,
    pub by_speed: Vec<(String, f64)>,
    pub cli_costs: Vec<(String, u64, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileLimits {
    pub environments: Vec<String>,
    pub rows: Vec<MobileLimit>,
    pub partial: bool,
}

/// A quota reading with no sign-in details, management links or credit handles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileLimit {
    pub pool_left: u8,
    pub pool_refill: u8,
    /// The pool's outlook to its next refill, worded as the Usage window
    /// words it ("Runs out around Thu 14:00", "About 40% left at reset").
    pub pace: Option<String>,
    pub provider: String,
    pub account_number: usize,
    pub name: String,
    pub used_percent: u8,
    pub resets_at: Option<i64>,
    pub observed_at: i64,
}

/// Byte-based pages preserve UTF-8 and never copy the full message first.
pub fn text_slice(
    text: &str,
    offset: usize,
    budget: usize,
) -> Result<(&str, Option<usize>), &'static str> {
    if offset > text.len() || !text.is_char_boundary(offset) {
        return Err("This text page changed. Reload it before continuing.");
    }
    let mut end = offset.saturating_add(budget).min(text.len());
    while end > offset && !text.is_char_boundary(end) {
        end -= 1;
    }
    if end == offset && offset < text.len() {
        return Err("The text page budget cannot fit its next character.");
    }
    Ok((&text[offset..end], (end < text.len()).then_some(end)))
}
pub fn text_tail(text: &str, budget: usize) -> (usize, &str) {
    let mut start = text.len().saturating_sub(budget);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    (start, &text[start..])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_project_offer_preserves_legacy_wire_format_and_marks_limited_hosts() {
        let original = serde_json::json!({
            "id": Uuid::new_v4(),
            "name": "Example",
            "current": true,
            "branch": null,
        });
        let mut project: MobileProject = serde_json::from_value(original.clone()).unwrap();
        assert!(!project.existing_only);
        assert_eq!(serde_json::to_value(&project).unwrap(), original);
        project.existing_only = true;
        let offered = serde_json::to_value(&project).unwrap();
        assert_eq!(offered["existing_only"], true);
        assert_eq!(
            serde_json::from_value::<MobileProject>(offered).unwrap(),
            project
        );
    }

    #[test]
    fn mobile_project_selection_is_exclusive_and_legacy_targets_round_trip() {
        let mut target: MobileLinkTarget = serde_json::from_str(r#"{"provider":"codex"}"#).unwrap();
        assert!(serde_json::to_value(&target)
            .unwrap()
            .get("project_id")
            .is_none());
        target.project_id = Some(Uuid::new_v4());
        assert!(target.destination().is_ok());
        target.repository = Some("owner/repo".into());
        assert!(matches!(
            target.destination(),
            Err(PromptLinkError::DuplicateTarget)
        ));
        target.repository = None;
        target.provider = None;
        target.pull_request = Some("owner/repo#4".into());
        assert!(matches!(
            target.destination(),
            Err(PromptLinkError::DuplicateTarget)
        ));
    }

    #[test]
    fn mobile_text_pages_preserve_utf8_and_bad_offsets_are_actionable() {
        let text = "A🦀東京Z";
        let mut offset = 0;
        let mut restored = String::new();
        loop {
            let (part, next) = text_slice(text, offset, 4).unwrap();
            restored.push_str(part);
            if let Some(next) = next {
                offset = next;
            } else {
                break;
            }
        }
        assert_eq!(restored, text);
        assert!(text_slice(text, 2, 4).is_err());
        let (offset, tail) = text_tail(text, 5);
        assert_eq!(&text[offset..], tail);
        assert!(tail.len() <= 5);
    }
}
