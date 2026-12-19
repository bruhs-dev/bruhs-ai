//! `message_bruh`: an agent in a chat thread hands work to a bruh, an
//! always-on agent of the crew.
//!
//! A bruh's chat lives in the background service, not in the app, so the
//! app sends the message there as a `Chat` with a run id it picked, and a
//! sender that waits reads that run until it ends ([`chat_answer`]). The
//! message carries the same header as a message between threads, so the
//! hop limit holds across both. Bruhs have no thread tools, so a chain
//! never goes on from one.

use super::{
    bruh_delivery_prompt, clip, header_title, hop_limit_reply, next_hop, prompt_hops, short_id,
    Answer, ThreadReply, ANSWER_CHARS, MIN_PREFIX_CHARS, READ_MESSAGE_CHARS,
};
use crate::crew::{rooms_ready, AccessLevel, BruhState, BruhStatus, STOPPED_LINE};
use crate::ids::ThreadId;
use crate::reactive::{ReactiveRun, RunStatus, HISTORY_LIMIT};

/// How often an app reads a waited-for bruh run while it has no news.
pub const BRUH_WAIT_POLL_MS: u32 = 2_000;

/// What `message_bruh` says when the service is older than rooms: it would
/// drop the run id, so a wait could never find the run.
pub const BRUH_SERVICE_OLD: &str =
    "Not sent: the background service is older and can't take messages for bruhs. Tell the user to update it.";

/// What `message_bruh` says before the app knows the service's protocol.
pub const BRUH_SERVICE_UNKNOWN: &str =
    "Not sent: the app hasn't heard from the background service yet. Try again in a moment, and tell the user if it keeps happening.";

/// Why `message_bruh` can't go to the service whose crew protocol is
/// `protocol` (`None` while the app doesn't know it), if it can't.
#[must_use]
pub fn bruh_service_refusal(protocol: Option<u32>) -> Option<&'static str> {
    match protocol {
        None => Some(BRUH_SERVICE_UNKNOWN),
        Some(protocol) if !rooms_ready(protocol) => Some(BRUH_SERVICE_OLD),
        Some(_) => None,
    }
}

/// One `message_bruh` call, as the app sees it.
#[derive(Debug, Clone, Copy)]
pub struct BruhOutgoing<'a> {
    pub caller_id: &'a str,
    pub caller_title: &'a str,
    /// The prompt of the turn that is sending.
    pub caller_prompt: &'a str,
    /// Every thread the app has, to shorten the caller's id.
    pub ids: &'a [&'a str],
    pub name_or_id: &'a str,
    pub message: &'a str,
    /// The sender will wait for the reply, and the app can let it.
    pub wait: bool,
    /// The user's hop limit.
    pub max_hops: u32,
    /// The sending turn runs with Full access
    /// (`ThreadOperation::MessageBruh`'s `caller_full_access`).
    pub caller_full_access: bool,
}

/// A message ready to send to a bruh: [`plan_bruh_message`]'s approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BruhDelivery {
    pub agent_id: String,
    pub name: String,
    /// The chat message to send, header included.
    pub prompt: String,
}

/// The bruh `reference` names: its whole id, else the one bruh with that
/// name (any case), else the one bruh whose id starts with it.
///
/// # Errors
///
/// The refusal to return to the model when no bruh, or more than one, fits.
pub fn resolve_bruh<'a>(
    reference: &str,
    bruhs: &'a [BruhState],
) -> Result<&'a BruhState, ThreadReply> {
    let reference = reference.trim();
    if let Some(exact) = bruhs.iter().find(|bruh| bruh.agent_id == reference) {
        return Ok(exact);
    }
    let wanted = reference.to_lowercase();
    let named: Vec<&BruhState> = bruhs
        .iter()
        .filter(|bruh| bruh.name.trim().to_lowercase() == wanted)
        .collect();
    let candidates = if named.is_empty() && reference.chars().count() >= MIN_PREFIX_CHARS {
        bruhs
            .iter()
            .filter(|bruh| bruh.agent_id.starts_with(reference))
            .collect()
    } else {
        named
    };
    match candidates.as_slice() {
        [only] => Ok(only),
        [] => Err(ThreadReply::refused(format!(
            "Not sent: no bruh is called \"{}\". list_threads names them.",
            header_title(reference)
        ))),
        several => Err(ThreadReply::refused(format!(
            "Not sent: \"{}\" matches more than one bruh: {}. Use the id from list_threads.",
            header_title(reference),
            several
                .iter()
                .map(|bruh| header_title(&bruh.name))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Decide a `message_bruh` call.
///
/// # Errors
///
/// The refusal to return to the model: the hop limit, an unknown or
/// ambiguous bruh, one that is paused or off, or a Full access bruh when
/// the sending turn doesn't run with Full access.
pub fn plan_bruh_message(
    outgoing: &BruhOutgoing<'_>,
    bruhs: &[BruhState],
) -> Result<BruhDelivery, ThreadReply> {
    let max_hops = outgoing.max_hops;
    let Some(hops) = next_hop(prompt_hops(outgoing.caller_prompt), max_hops) else {
        return Err(hop_limit_reply(max_hops));
    };
    let bruh = resolve_bruh(outgoing.name_or_id, bruhs)?;
    let name = header_title(&bruh.name);
    match bruh.status {
        BruhStatus::Paused => {
            return Err(ThreadReply::refused(format!(
                "Not sent: {name} is paused. Tell the user; they can resume it."
            )))
        }
        BruhStatus::Off => {
            return Err(ThreadReply::refused(format!(
                "Not sent: {name} is off. Tell the user."
            )))
        }
        BruhStatus::Asleep | BruhStatus::Working | BruhStatus::NeedsYou => {}
    }
    // A Full bruh runs anything without asking, so only a turn that may do
    // as much hands it work. Read only and Ask first bruhs ask the owner.
    if bruh.access.level == AccessLevel::Full && !outgoing.caller_full_access {
        return Err(ThreadReply::refused(format!(
            "Not sent: {name} has Full access, and this thread doesn't. Ask the user to message {name} themselves, or to give this thread Full access."
        )));
    }
    Ok(BruhDelivery {
        agent_id: bruh.agent_id.clone(),
        name,
        prompt: bruh_delivery_prompt(
            outgoing.caller_title,
            short_id(outgoing.caller_id, outgoing.ids),
            hops,
            max_hops,
            outgoing.wait,
            outgoing.message,
        ),
    })
}

/// The `message_bruh` reply once the message is sent and nobody waits.
pub fn bruh_sent_reply(name: &str) -> ThreadReply {
    let name = header_title(name);
    ThreadReply::ok(format!(
        "Sent to {name}. Its answer stays in {name}'s chat in the crew and does not come back here, so finish this turn."
    ))
}

/// The `message_bruh` reply when the sender waited: the bruh's answer, or
/// why there is none.
pub fn bruh_answer_reply(name: &str, answer: Answer<'_>) -> ThreadReply {
    let name = header_title(name);
    match answer {
        Answer::Replied(text) if text.trim().is_empty() => ThreadReply::ok(format!(
            "{name} finished without writing a reply. Its chat in the crew shows what it did."
        )),
        Answer::Replied(text) => ThreadReply::ok(format!(
            "{name} answered:\n\n{}",
            clip(text.trim(), ANSWER_CHARS)
        )),
        Answer::Stopped => ThreadReply::refused(format!("{name} was stopped before it answered.")),
        Answer::Failed(error) => ThreadReply::refused(format!(
            "{name} could not answer: {}",
            clip(error.trim(), READ_MESSAGE_CHARS)
        )),
        Answer::Removed => ThreadReply::refused(format!("{name} never ran the message.")),
    }
}

/// How the chat run `run_id` ended, following the run it was merged into.
/// `None` while it is queued or running, or while `runs` does not show it.
pub fn chat_answer<'a>(runs: &'a [ReactiveRun], run_id: &str) -> Option<Answer<'a>> {
    let mut id = run_id;
    // Each step moves to another run, so a loop of merges ends here.
    for _ in 0..=runs.len() {
        let run = runs.iter().find(|run| run.id == id)?;
        match run.status {
            RunStatus::Merged => id = run.merged_into.as_deref()?,
            RunStatus::Completed => {
                return Some(Answer::Replied(run.result.as_deref().unwrap_or("")))
            }
            RunStatus::Cancelled => return Some(Answer::Stopped),
            RunStatus::Failed | RunStatus::Interrupted => {
                return Some(Answer::Failed(run.error.as_deref().unwrap_or(STOPPED_LINE)))
            }
            RunStatus::AwaitingReview | RunStatus::Queued | RunStatus::Running => return None,
        }
    }
    None
}

/// A `message_bruh` call held until the bruh's chat run `run_id` ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BruhWait {
    pub request_id: String,
    /// The thread whose turn waits.
    pub caller: ThreadId,
    pub agent_id: String,
    /// The bruh's name, for the reply.
    pub name: String,
    pub run_id: String,
    /// A page of the bruh's runs has shown the run, so one that no longer
    /// does may have gone.
    pub seen: bool,
}

/// Take the bruh waits that are over, each with its reply.
///
/// `pages` holds the newest runs of each bruh that could be read, a page of
/// at most [`HISTORY_LIMIT`] (the service's page size), read after every
/// page passed before. A wait ends when its run has ended, when the bruh
/// has left a crew that still has bruhs (an empty one may not have loaded),
/// or when its run, shown once, is missing from a page that is not full (a
/// full page may only have pushed it past its end). A bruh with no page
/// keeps its waits until the next read.
pub fn due_bruh_answers(
    waits: &mut Vec<BruhWait>,
    crew: &[BruhState],
    pages: &[(String, Vec<ReactiveRun>)],
) -> Vec<(BruhWait, ThreadReply)> {
    let mut due = Vec::new();
    waits.retain_mut(|wait| {
        // An empty crew is one not read yet as often as one that lost its
        // last bruh, so it ends nothing on its own.
        let left = !crew.is_empty() && crew.iter().all(|bruh| bruh.agent_id != wait.agent_id);
        let reply = if left {
            Some(bruh_answer_reply(&wait.name, Answer::Removed))
        } else if let Some((_, runs)) = pages.iter().find(|(id, _)| *id == wait.agent_id) {
            match chat_answer(runs, &wait.run_id) {
                Some(answer) => Some(bruh_answer_reply(&wait.name, answer)),
                None if runs.iter().any(|run| run.id == wait.run_id) => {
                    wait.seen = true;
                    None
                }
                None if wait.seen && runs.len() < HISTORY_LIMIT => {
                    Some(bruh_answer_reply(&wait.name, Answer::Removed))
                }
                None => None,
            }
        } else {
            None
        };
        match reply {
            Some(reply) => {
                due.push((wait.clone(), reply));
                false
            }
            None => true,
        }
    });
    due
}

/// Whether a `message_bruh` sent during turn `sent` of its thread still
/// waits: only while that same turn runs (`now`). Once it ends or another
/// begins, the broker has ended the call.
#[must_use]
pub fn same_turn(sent: Option<u64>, now: Option<u64>) -> bool {
    sent.is_some() && sent == now
}

/// Forget the bruh waits of `caller`, whose turn is over: the broker has
/// already ended its calls.
pub fn forget_bruh_waits_of(waits: &mut Vec<BruhWait>, caller: &str) {
    waits.retain(|wait| wait.caller.as_str() != caller);
}

#[cfg(test)]
mod tests;
