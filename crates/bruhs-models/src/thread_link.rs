//! Messages between chat threads: what an agent running in one thread may
//! ask about the others, and how the app answers.
//!
//! The app that owns the threads (web or desktop) answers every request;
//! the provider, the MCP helper and the server only relay it. A message to
//! another thread is delivered through that thread's prompt queue, so it
//! runs as an ordinary turn there and the user can still edit or remove it
//! while it waits.
//!
//! A delivered message opens with a header line naming the sender and a hop
//! count ([`delivery_prompt`]). The count is read back from the prompt of
//! the turn that sends the next message ([`prompt_hops`]), so a chain of
//! agents messaging each other stops at the user's limit ([`parse_hops`])
//! without either client storing anything new. [`parse_delivery`] reads the
//! header back for display.
//!
//! A sender may wait for the answer inside its tool call: both apps run
//! threads side by side. The recipient's reply to that turn is then the tool
//! result ([`answer_reply`]).

use serde::{Deserialize, Serialize};

use crate::agent::model_label;
use crate::ids::ThreadId;
use crate::roles::{ResolvedRole, RoleBook, MAX_NAME_CHARS};

mod bruh_message;
pub use bruh_message::*;

/// Longest chain of agent-to-agent messages after the user's own prompt,
/// unless the user picks another of [`HOP_CHOICES`].
pub const MAX_HOPS: u32 = 6;
/// The authenticated local broker framing contract.
pub const BROKER_FRAME_BYTES: usize = 256 * 1024;
/// The chain lengths Settings offers.
pub const HOP_CHOICES: [u32; 4] = [2, 4, 6, 10];
/// Threads one `list_threads` reply names.
pub const LIST_LIMIT: usize = 30;
/// Messages `read_thread` returns when the caller gives no limit.
pub const READ_DEFAULT: usize = 6;
/// Most messages one `read_thread` reply returns.
pub const READ_MAX: usize = 20;
/// Longest message one thread may send another, in characters.
pub const MAX_MESSAGE_CHARS: usize = 16_000;
/// Longest title for a thread an agent starts, in characters.
pub const MAX_TITLE_CHARS: usize = 80;
/// Longest thread reference accepted, in bytes.
const MAX_REFERENCE_BYTES: usize = crate::ids::MAX_ID_LEN;
/// Characters of one message kept in a `read_thread` reply.
const READ_MESSAGE_CHARS: usize = 4_000;
/// Longest bruh name or id `message_bruh` accepts, in bytes.
const MAX_BRUH_REFERENCE_BYTES: usize = 128;
/// Characters of messages one `read_thread` reply holds in total.
const READ_TOTAL_CHARS: usize = 16_000;
/// Characters of a waited-for answer returned to the sender.
const ANSWER_CHARS: usize = 16_000;
/// Characters of a thread id shown in replies. A longer prefix, or the whole
/// id, is printed when this many are not unique.
const SHORT_ID_CHARS: usize = 8;
/// Fewest characters accepted as a thread id prefix.
const MIN_PREFIX_CHARS: usize = 4;

const HEADER_OPEN: &str = "[Message from thread \"";
const HEADER_ID: &str = "\" (id ";
const HEADER_HOP: &str = "), hop ";
/// Follows the hop count when the sender waits for the reply.
const HEADER_AWAITED: &str = ", awaiting your reply";

/// The stored hop limit: one of [`HOP_CHOICES`], else [`MAX_HOPS`].
pub fn parse_hops(stored: &str) -> u32 {
    stored
        .trim()
        .parse()
        .ok()
        .filter(|hops| HOP_CHOICES.contains(hops))
        .unwrap_or(MAX_HOPS)
}

/// What the user lets agents do with other threads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadAccess {
    /// List, read and message them.
    #[default]
    Message,
    /// List and read them only.
    Read,
    /// No thread tools at all.
    Off,
}

impl ThreadAccess {
    pub fn parse(stored: &str) -> Self {
        match stored {
            "read" => Self::Read,
            "off" => Self::Off,
            _ => Self::Message,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Read => "read",
            Self::Off => "off",
        }
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// What an agent asks of the app's threads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ThreadOperation {
    Whiteboard {
        #[serde(default)]
        turn_id: String,
        request: crate::whiteboard::BoardRequest,
    },
    /// Name the app's threads.
    List,
    /// Read the latest messages of one thread.
    Read {
        thread_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Send a message to a thread. No `thread_id` starts a new thread.
    Message {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        message: String,
        /// Hold the tool call until the recipient has replied.
        #[serde(default, skip_serializing_if = "is_false")]
        wait: bool,
        /// The role a new thread starts with: its name, as `list_threads`
        /// prints it. Only for a new thread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
    },
    /// Hand work to a bruh, an always-on agent, by its name or id. It runs
    /// in the bruh's own chat, with the bruh's memory and access.
    MessageBruh {
        name_or_id: String,
        message: String,
        /// Hold the tool call until the bruh has replied.
        #[serde(default, skip_serializing_if = "is_false")]
        wait: bool,
        /// The calling turn runs with Full access. Only the broker sets
        /// it, from the turn's own mode; whatever a model sends is
        /// replaced.
        #[serde(default, skip_serializing_if = "is_false")]
        caller_full_access: bool,
    },
}

impl ThreadOperation {
    /// Whether the operation changes anything. Read-only turns get the rest.
    pub const fn writes(&self) -> bool {
        matches!(self, Self::Message { .. } | Self::MessageBruh { .. })
            || matches!(self, Self::Whiteboard { request, .. } if request.writes())
    }

    /// Whether the caller asked to wait for the recipient's reply.
    pub const fn waits(&self) -> bool {
        matches!(
            self,
            Self::Message { wait: true, .. } | Self::MessageBruh { wait: true, .. }
        )
    }

    /// Reject what no client could answer, before it reaches one.
    pub fn validate(&self) -> Result<(), &'static str> {
        let reference = |id: &str| {
            if id.trim().is_empty() {
                Err("thread_id is empty.")
            } else if id.len() > MAX_REFERENCE_BYTES {
                Err("thread_id is too long.")
            } else {
                Ok(())
            }
        };
        match self {
            Self::Whiteboard { request, .. } => request.validate(),
            Self::List => Ok(()),
            Self::Read { thread_id, .. } => reference(thread_id),
            Self::Message {
                thread_id,
                title,
                message,
                role,
                ..
            } => {
                if let Some(id) = thread_id {
                    reference(id)?;
                }
                if let Some(role) = role {
                    if thread_id.is_some() {
                        return Err(
                            "role is for a new thread: omit thread_id to start one, or omit role.",
                        );
                    }
                    if role.trim().is_empty() || role.chars().count() > MAX_NAME_CHARS {
                        return Err("role is not a role name.");
                    }
                }
                if title
                    .as_deref()
                    .is_some_and(|title| title.chars().count() > MAX_TITLE_CHARS)
                {
                    return Err("title is too long.");
                }
                valid_message(message)
            }
            Self::MessageBruh {
                name_or_id,
                message,
                ..
            } => {
                if name_or_id.trim().is_empty() || name_or_id.len() > MAX_BRUH_REFERENCE_BYTES {
                    return Err("name_or_id is not a bruh name or id.");
                }
                valid_message(message)
            }
        }
    }
}

/// A message one agent may send another: not blank, not too long.
fn valid_message(message: &str) -> Result<(), &'static str> {
    if message.trim().is_empty() {
        return Err("message is empty.");
    }
    if message.chars().count() > MAX_MESSAGE_CHARS {
        return Err("message is too long.");
    }
    Ok(())
}

/// One pending request, streamed to the app that owns the calling thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRequest {
    pub id: String,
    /// The thread whose turn asked.
    pub thread_id: ThreadId,
    pub operation: ThreadOperation,
}

/// The app's answer. `text` is what the model reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadReply {
    pub ok: bool,
    pub text: String,
}

impl ThreadReply {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            ok: true,
            text: text.into(),
        }
    }

    pub fn refused(text: impl Into<String>) -> Self {
        Self {
            ok: false,
            text: text.into(),
        }
    }
}

/// One thread as the app knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadCard<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub project: Option<&'a str>,
    /// A turn is streaming in it.
    pub running: bool,
    /// Prompts waiting in its queue.
    pub queued: usize,
    /// Id of the model it last ran on, if it has run.
    pub model: Option<&'a str>,
    /// Name of its role, if it has one.
    pub role: Option<&'a str>,
}

/// One settled message of a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadLine<'a> {
    pub from_user: bool,
    pub text: &'a str,
}

/// Where a message goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recipient {
    /// The thread with this id.
    Existing(String),
    /// A thread to create with this title, in the sender's project.
    New { title: String },
}

/// A message ready to queue: [`plan_message`]'s approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub recipient: Recipient,
    /// The prompt to queue in the recipient, header included.
    pub prompt: String,
}

/// One `message_thread` call, as the app sees it.
#[derive(Debug, Clone, Copy)]
pub struct Outgoing<'a> {
    pub caller_id: &'a str,
    pub caller_title: &'a str,
    /// The prompt of the turn that is sending.
    pub caller_prompt: &'a str,
    /// Every thread the app has.
    pub ids: &'a [&'a str],
    pub thread_id: Option<&'a str>,
    pub title: Option<&'a str>,
    pub message: &'a str,
    /// The sender will wait for the reply, and the app can let it.
    pub wait: bool,
    /// The user's hop limit.
    pub max_hops: u32,
}

/// A thread a message started. `role` is the name of the role it runs
/// with, if it was given one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Created<'a> {
    pub role: Option<&'a str>,
}

/// What became of a message once it was handed to its recipient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryState {
    /// The recipient began its turn at once.
    Started,
    /// It waits in the recipient's queue.
    Queued,
    /// It waits in the queue, and the sender asked to wait for the reply
    /// but the app cannot hold the call (a paused queue, or nothing free to
    /// run the recipient).
    QueuedNotAwaited,
}

/// How a waited-for message ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer<'a> {
    /// The recipient's turn finished with this reply.
    Replied(&'a str),
    /// The user stopped the recipient's turn.
    Stopped,
    /// The recipient's turn failed with this error.
    Failed(&'a str),
    /// The message left the queue before it ran, or its thread was deleted.
    Removed,
}

/// A delivered message's header, read back from its prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryView<'a> {
    pub from_title: &'a str,
    pub from_id: &'a str,
    pub hops: u32,
    /// The sender is waiting for the reply to this message.
    pub awaited: bool,
    /// What the sending agent wrote.
    pub body: &'a str,
}

impl DeliveryView<'_> {
    /// The line both apps show above the message.
    pub fn caption(&self) -> String {
        if self.awaited {
            format!("From thread “{}”. Waiting for this reply", self.from_title)
        } else {
            format!("From thread “{}”", self.from_title)
        }
    }
}

/// A title on one line with nothing that could end the header early.
fn header_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '"' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        clip(trimmed, MAX_TITLE_CHARS)
    }
}

/// The first `max` characters of `text`, with an ellipsis when cut.
fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

/// The shortest prefix of `id` (at least eight characters) that
/// no other id in `ids` starts with.
pub fn short_id<'a>(id: &'a str, ids: &[&str]) -> &'a str {
    let mut end = id
        .char_indices()
        .nth(SHORT_ID_CHARS)
        .map_or(id.len(), |(index, _)| index);
    loop {
        let prefix = &id[..end];
        // `ids` may or may not hold `id` itself, even twice.
        let unique = !ids
            .iter()
            .any(|other| *other != id && other.starts_with(prefix));
        if unique || end == id.len() {
            return prefix;
        }
        end = id[end..]
            .char_indices()
            .nth(1)
            .map_or(id.len(), |(index, _)| end + index);
    }
}

/// The id in `ids` that `reference` names: the whole id, or a prefix only
/// one id starts with.
pub fn resolve_thread<'a>(reference: &str, ids: &[&'a str]) -> Result<&'a str, ThreadReply> {
    let reference = reference.trim();
    if let Some(exact) = ids.iter().find(|id| **id == reference) {
        return Ok(exact);
    }
    if reference.chars().count() < MIN_PREFIX_CHARS {
        return Err(ThreadReply::refused(
            "No thread has that id. Call list_threads for current ids.",
        ));
    }
    let mut matches = ids.iter().filter(|id| id.starts_with(reference));
    match (matches.next(), matches.next()) {
        (Some(only), None) => Ok(only),
        (Some(_), Some(_)) => Err(ThreadReply::refused(
            "More than one thread id starts with that. Use the full id from list_threads.",
        )),
        _ => Err(ThreadReply::refused(
            "No thread has that id. Call list_threads for current ids.",
        )),
    }
}

/// The `list_threads` reply. `threads` is most recent first; `caller` is the
/// id of the thread that asked. `bruhs` is the crew `message_bruh` reaches.
pub fn list_reply(
    threads: &[ThreadCard<'_>],
    caller: &str,
    roles: &[ResolvedRole],
    bruhs: &[crate::crew::BruhState],
) -> ThreadReply {
    let ids: Vec<&str> = threads.iter().map(|thread| thread.id).collect();
    let mut text =
        String::from("Threads, most recent first (id · title · project · state · model · role):\n");
    for thread in threads.iter().take(LIST_LIMIT) {
        let state = if thread.id == caller {
            "this thread".to_string()
        } else {
            match (thread.running, thread.queued) {
                (true, 0) => "running".to_string(),
                (true, queued) => format!("running, {queued} queued"),
                (false, 0) => "idle".to_string(),
                (false, queued) => format!("idle, {queued} queued"),
            }
        };
        text.push_str(&format!(
            "{} · {} · {} · {state} · {} · {}\n",
            short_id(thread.id, &ids),
            header_title(thread.title),
            thread.project.map_or("no project", str::trim),
            thread
                .model
                .map_or_else(|| "no model yet".to_string(), model_label),
            thread.role.map_or("no role", str::trim),
        ));
    }
    if threads.len() > LIST_LIMIT {
        text.push_str(&format!(
            "{} older threads not shown.\n",
            threads.len() - LIST_LIMIT
        ));
    }
    if !roles.is_empty() {
        text.push_str("\nRoles a new thread can start with (message_thread's role, by name):\n");
        for role in roles {
            text.push_str(&role_line(role));
        }
    }
    if !bruhs.is_empty() {
        let ids: Vec<&str> = bruhs.iter().map(|bruh| bruh.agent_id.as_str()).collect();
        text.push_str("\nBruhs (always-on agents; message one with message_bruh by name):\n");
        for bruh in bruhs {
            text.push_str(&format!(
                "{} · {} · {}\n",
                header_title(&bruh.name),
                short_id(&bruh.agent_id, &ids),
                bruh.status.label().to_lowercase(),
            ));
        }
    }
    ThreadReply::ok(text)
}

/// One role as an agent sees it: name, model and what to hand it.
fn role_line(role: &ResolvedRole) -> String {
    let model = role
        .model
        .as_deref()
        .map_or_else(|| "the sender's model".to_string(), model_label);
    if role.use_for.is_empty() {
        format!("{} · {model}\n", role.name)
    } else {
        format!("{} · {model} · {}\n", role.name, role.use_for)
    }
}

/// The role a `message_thread` call asked for, as it runs in `project`.
/// `Ok(None)` when it asked for none.
///
/// # Errors
///
/// The refusal to return to the model when no role has that name; it lists
/// the roles there are.
pub fn pick_role(
    book: &RoleBook,
    project: &str,
    wanted: Option<&str>,
) -> Result<Option<ResolvedRole>, ThreadReply> {
    let Some(wanted) = wanted else {
        return Ok(None);
    };
    if let Some(role) = book.resolve(wanted, project) {
        return Ok(Some(role));
    }
    let roles = book.resolved(project);
    if roles.is_empty() {
        return Err(ThreadReply::refused(
            "Not sent: the user has not set up any roles. Send again without role.",
        ));
    }
    let mut text = format!(
        "Not sent: there is no role named \"{}\". The roles are:\n",
        header_title(wanted)
    );
    for role in &roles {
        text.push_str(&role_line(role));
    }
    Err(ThreadReply::refused(text))
}

/// The `read_thread` reply: the last `limit` settled messages of a thread,
/// oldest first, each clipped, the whole reply inside a fixed budget.
pub fn read_reply(
    title: &str,
    running: bool,
    lines: &[ThreadLine<'_>],
    limit: Option<u32>,
) -> ThreadReply {
    let limit = limit
        .and_then(|limit| usize::try_from(limit).ok())
        .map_or(READ_DEFAULT, |limit| limit.clamp(1, READ_MAX));
    let spoken: Vec<&ThreadLine<'_>> = lines
        .iter()
        .filter(|line| !line.text.trim().is_empty())
        .collect();
    let mut kept: Vec<(bool, String)> = Vec::new();
    let mut budget = READ_TOTAL_CHARS;
    for line in spoken.iter().rev().take(limit) {
        let text = clip(line.text.trim(), READ_MESSAGE_CHARS);
        let cost = text.chars().count();
        if cost > budget && !kept.is_empty() {
            break;
        }
        budget = budget.saturating_sub(cost);
        kept.push((line.from_user, text));
    }
    kept.reverse();
    let state = if running {
        "a turn is running; its reply is not included"
    } else {
        "idle"
    };
    let mut text = format!(
        "Thread \"{}\" ({state}). Last {} of {} messages:\n",
        header_title(title),
        kept.len(),
        spoken.len(),
    );
    if kept.is_empty() {
        text.push_str("\n(no messages yet)\n");
    }
    for (from_user, body) in kept {
        text.push_str(if from_user {
            "\nUser:\n"
        } else {
            "\nAssistant:\n"
        });
        text.push_str(&body);
        text.push('\n');
    }
    ThreadReply::ok(text)
}

/// The prompt a recipient thread runs: a header naming the sender and the
/// hop count, then the message. `awaited` tells the recipient its reply is
/// returned to the sender, so it must not message back.
pub fn delivery_prompt(
    from_title: &str,
    from_id: &str,
    hops: u32,
    max_hops: u32,
    awaited: bool,
    message: &str,
) -> String {
    delivery_header(
        from_title,
        from_id,
        hops,
        max_hops,
        awaited,
        "Answer it with message_thread to that id only if it asks for an answer.",
        message,
    )
}

/// [`delivery_prompt`] for a bruh. A bruh has no thread tools, so when
/// nobody waits it is told its reply stays in its own chat.
pub(crate) fn bruh_delivery_prompt(
    from_title: &str,
    from_id: &str,
    hops: u32,
    max_hops: u32,
    awaited: bool,
    message: &str,
) -> String {
    delivery_header(
        from_title,
        from_id,
        hops,
        max_hops,
        awaited,
        "Its agent does not see your reply; it stays in this chat.",
        message,
    )
}

/// The header both deliveries share. `unawaited_hint` closes it when the
/// sender does not wait; [`parse_delivery`] never reads it.
fn delivery_header(
    from_title: &str,
    from_id: &str,
    hops: u32,
    max_hops: u32,
    awaited: bool,
    unawaited_hint: &str,
    message: &str,
) -> String {
    let (mark, how) = if awaited {
        (
            HEADER_AWAITED,
            "and that agent is waiting: your final reply to this message is returned to it, so do not message it back.",
        )
    } else {
        ("", unawaited_hint)
    };
    format!(
        "{HEADER_OPEN}{}{HEADER_ID}{from_id}{HEADER_HOP}{hops}/{max_hops}{mark}. It was sent by that thread's agent, not typed by the user. {how}]\n\n{}",
        header_title(from_title),
        message.trim(),
    )
}

/// The header of a delivered message, or `None` for a prompt the user
/// wrote.
pub fn parse_delivery(prompt: &str) -> Option<DeliveryView<'_>> {
    let trimmed = prompt.trim_start();
    let (first, rest) = trimmed.split_once('\n').unwrap_or((trimmed, ""));
    let named = first.strip_prefix(HEADER_OPEN)?;
    // The last occurrence: a title may hold the same text.
    let hop_at = named.rfind(HEADER_HOP)?;
    let (from_title, from_id) = named[..hop_at].rsplit_once(HEADER_ID)?;
    let after = &named[hop_at + HEADER_HOP.len()..];
    let (count, after) = after.split_once('/')?;
    let hops = count.parse().ok()?;
    let limit_end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    Some(DeliveryView {
        from_title,
        from_id,
        hops,
        awaited: after[limit_end..].starts_with(HEADER_AWAITED),
        body: rest.trim_start(),
    })
}

/// How many agent-to-agent hops led to `prompt`: the count in its delivery
/// header, or 0 for a prompt the user wrote.
pub fn prompt_hops(prompt: &str) -> u32 {
    parse_delivery(prompt).map_or(0, |delivery| delivery.hops)
}

/// `prompt` without its delivery header: what the sending agent wrote. A
/// prompt the user wrote comes back whole. For titles and previews.
pub fn delivery_body(prompt: &str) -> &str {
    parse_delivery(prompt).map_or(prompt, |delivery| delivery.body)
}

/// The hop count of a message sent after `hops` earlier ones: one more,
/// or `None` when that passes `max_hops`.
pub fn next_hop(hops: u32, max_hops: u32) -> Option<u32> {
    hops.checked_add(1).filter(|next| *next <= max_hops)
}

/// The refusal once a chain of agent messages reached the user's limit.
fn hop_limit_reply(max_hops: u32) -> ThreadReply {
    ThreadReply::refused(format!(
        "Not sent: this conversation between threads reached its limit of {max_hops} messages without the user. Summarize where things stand and let the user decide what happens next."
    ))
}

/// Decide a `message_thread` call.
///
/// # Errors
///
/// The refusal to return to the model: the hop limit, an unknown or
/// ambiguous recipient, or a thread messaging itself.
pub fn plan_message(outgoing: &Outgoing<'_>) -> Result<Delivery, ThreadReply> {
    let max_hops = outgoing.max_hops;
    let Some(hops) = next_hop(prompt_hops(outgoing.caller_prompt), max_hops) else {
        return Err(hop_limit_reply(max_hops));
    };
    let recipient = match outgoing.thread_id {
        Some(reference) => {
            let id = resolve_thread(reference, outgoing.ids)?;
            if id == outgoing.caller_id {
                return Err(ThreadReply::refused(
                    "Not sent: that is this thread. Pick another thread, or omit thread_id to start a new one.",
                ));
            }
            Recipient::Existing(id.to_string())
        }
        None => Recipient::New {
            title: header_title(
                outgoing
                    .title
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| outgoing.message.trim().lines().next().unwrap_or_default()),
            ),
        },
    };
    Ok(Delivery {
        recipient,
        prompt: delivery_prompt(
            outgoing.caller_title,
            short_id(outgoing.caller_id, outgoing.ids),
            hops,
            max_hops,
            outgoing.wait,
            outgoing.message,
        ),
    })
}

/// The `message_thread` reply once the message is handed over and nobody
/// waits for its answer.
pub fn delivered_reply(
    recipient_id: &str,
    recipient_title: &str,
    ids: &[&str],
    created: Option<Created<'_>>,
    state: DeliveryState,
) -> ThreadReply {
    let what = match created {
        Some(Created { role: Some(role) }) => format!("Started a new {role} thread"),
        Some(Created { role: None }) => "Started a new thread".to_string(),
        None => "Sent to thread".to_string(),
    };
    let when = match state {
        DeliveryState::Started => "It is running now.",
        DeliveryState::Queued => {
            "It is queued there and runs when the app is free to run that thread."
        }
        DeliveryState::QueuedNotAwaited => {
            "It is queued there and runs when the app is free to run that thread, so this call could not wait for it."
        }
    };
    ThreadReply::ok(format!(
        "{what} {} \"{}\". {when} The reply reaches this thread later as its own message; end this turn now rather than waiting or checking for it.",
        short_id(recipient_id, ids),
        header_title(recipient_title),
    ))
}

/// The `message_thread` reply when the sender waited: the recipient's
/// answer, or why there is none.
pub fn answer_reply(
    recipient_id: &str,
    recipient_title: &str,
    ids: &[&str],
    answer: Answer<'_>,
) -> ThreadReply {
    let thread = format!(
        "Thread {} \"{}\"",
        short_id(recipient_id, ids),
        header_title(recipient_title)
    );
    match answer {
        Answer::Replied(text) if text.trim().is_empty() => ThreadReply::ok(format!(
            "{thread} finished its turn without writing a reply. Use read_thread to see what it did."
        )),
        Answer::Replied(text) => ThreadReply::ok(format!(
            "{thread} answered:\n\n{}",
            clip(text.trim(), ANSWER_CHARS)
        )),
        Answer::Stopped => ThreadReply::refused(format!(
            "{thread} was stopped by the user before it answered."
        )),
        Answer::Failed(error) => ThreadReply::refused(format!(
            "{thread} could not answer: {}",
            clip(error.trim(), READ_MESSAGE_CHARS)
        )),
        Answer::Removed => ThreadReply::refused(format!(
            "{thread} never ran the message: it was removed from that thread before its turn."
        )),
    }
}

/// The refusal when the recipient is itself waiting on another thread, so a
/// second wait could never finish.
pub fn recipient_waiting_reply(
    recipient_id: &str,
    recipient_title: &str,
    ids: &[&str],
) -> ThreadReply {
    ThreadReply::refused(format!(
        "Not sent: thread {} \"{}\" is itself waiting for another thread's reply, so it cannot answer inside this call. Send again without wait.",
        short_id(recipient_id, ids),
        header_title(recipient_title),
    ))
}

#[cfg(test)]
mod tests;
