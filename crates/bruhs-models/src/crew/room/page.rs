//! The rules and copy a room's page shares on every surface: its transcript
//! lines, the rail's order and status, the `@` list and the settings form.

use super::{check_room, join_names, Room, RoomAuthor, RoomMessage, RoomState, FORMER_BRUH};
use crate::crew::{rooms_ready, service_notice, BruhState};
use crate::logic::context_chip::{expand_prompt, ContextChip};
use crate::reactive::{OutboxItem, ReactiveCommand, ReactiveRun, RunStatus};
use crate::EpochMs;

/// The rail's action and the new room's heading.
pub const NEW_ROOM: &str = "New room";
/// The settings heading.
pub const ROOM_SETTINGS: &str = "Room settings";
/// The lead picker's empty choice.
pub const NO_LEAD: &str = "No lead";
/// Under a room that has members but no lead.
pub const NO_LEAD_HINT: &str = "No lead. Write @ and a name to hand a bruh work.";
/// A room with no lines yet.
pub const EMPTY_ROOM: &str = "Nothing here yet. Write @ and a name to hand a bruh work.";
/// A room's page before the crew has loaded.
pub const ROOM_LOADING: &str = "Loading this room…";
/// A room's page once the room is deleted.
pub const ROOM_GONE: &str = "This room no longer exists.";
/// Heads an approval card, before what the bruh asks to do.
pub const APPROVAL_WANTS: &str = "Wants to";
/// A room with no members, in place of the composer.
pub const NO_MEMBERS: &str = "Add a bruh in Room settings to start.";
/// Asked before a room is deleted.
pub const DELETE_ROOM_CONFIRM: &str = "Delete this room and its messages? The bruhs stay.";
/// Shown on an approval card once the owner has decided it.
pub const APPROVAL_DECIDED: &str = "Decided";
/// Heads a question whose card is gone, before what the bruh asked.
pub const QUESTION_ASKED: &str = "Asked";
/// Shown under a question whose card is gone.
pub const QUESTION_ANSWERED: &str = "Answered";
/// The room form's member checklist.
pub const ROOM_MEMBERS: &str = "Members";
/// The room form's lead picker.
pub const ROOM_LEAD: &str = "Lead";
/// Saves a new room.
pub const CREATE_ROOM: &str = "Create room";
/// Saves an existing room's settings.
pub const SAVE_ROOM: &str = "Save";
/// Opens the inline delete confirm in Room settings.
pub const DELETE_ROOM: &str = "Delete room";
/// Confirms [`DELETE_ROOM_CONFIRM`].
pub const DELETE_ROOM_YES: &str = "Delete";
/// Backs out of [`DELETE_ROOM_CONFIRM`].
pub const DELETE_ROOM_NO: &str = "Keep";
/// Reads the page of older lines above a transcript, in a room or a
/// bruh's chat.
pub const LOAD_EARLIER: &str = "Load earlier";
/// The room form's member list while the crew is empty.
pub const NO_BRUHS_YET: &str = "No bruhs yet.";
/// Why New room is off while the crew is empty.
pub const ADD_A_BRUH_FIRST: &str = "Add a bruh first.";

/// Why New room is off, or `None` when it works. An unknown service
/// version counts as not yet, titled plainly with [`NEW_ROOM`]; an older
/// service gives its update notice; an empty crew asks for a bruh first.
#[must_use]
pub fn new_room_block(protocol: Option<u32>, bruhs: usize) -> Option<&'static str> {
    let Some(protocol) = protocol else {
        return Some(NEW_ROOM);
    };
    if !rooms_ready(protocol) {
        return Some(service_notice(protocol, None).map_or(NEW_ROOM, |notice| notice.message()));
    }
    (bruhs == 0).then_some(ADD_A_BRUH_FIRST)
}

/// Why rooms are off: an older service's update notice once its version
/// is known, and `None` while rooms work or the version is still unknown.
#[must_use]
pub fn rooms_reason(protocol: Option<u32>) -> Option<&'static str> {
    let protocol = protocol.filter(|protocol| !rooms_ready(*protocol))?;
    service_notice(protocol, None).map(|notice| notice.message())
}

/// One room as the rail draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomRailRow {
    pub id: String,
    pub name: String,
    /// Who is working, else who is in it.
    pub line: String,
}

/// The rooms in rail order, each with its status line.
#[must_use]
pub fn room_rail_rows(rooms: &[RoomState], bruhs: &[BruhState]) -> Vec<RoomRailRow> {
    let mut rooms = rooms.to_vec();
    room_order(&mut rooms);
    rooms
        .iter()
        .map(|state| RoomRailRow {
            id: state.room.id.clone(),
            name: state.room.name.clone(),
            line: room_status_line(state, bruhs),
        })
        .collect()
}

/// The heading and closing words of a card whose outbox item is gone, and
/// its accessible name: a question's or an approval's.
#[must_use]
pub fn asked_words(question: bool) -> (&'static str, &'static str) {
    if question {
        (QUESTION_ASKED, QUESTION_ANSWERED)
    } else {
        (APPROVAL_WANTS, APPROVAL_DECIDED)
    }
}

/// The line shown while a bruh has a run in the room.
#[must_use]
pub fn working_line(name: &str) -> String {
    format!("{name} is working")
}

/// One line of a room's transcript as drawn.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::large_enum_variant,
        reason = "cards are a minority of lines; boxing would change the shared API"
    )
)]
#[derive(Debug, Clone, PartialEq)]
pub enum RoomLine {
    Owner {
        message_id: String,
        text: String,
        at: EpochMs,
    },
    Bruh {
        message_id: String,
        agent_id: String,
        text: String,
        failed: bool,
        at: EpochMs,
    },
    System {
        message_id: String,
        text: String,
    },
    /// A question or approval still in the outbox.
    Card {
        message_id: String,
        agent_id: String,
        item: OutboxItem,
    },
    /// A question or approval whose card is gone from the outbox.
    Asked {
        message_id: String,
        agent_id: String,
        summary: String,
        /// A question, not an approval ([`asked_words`]).
        question: bool,
    },
    /// A bruh with a queued or running run in this room.
    Working {
        run_id: String,
        agent_id: String,
    },
}

/// A room's transcript: its messages in `seq` order, then one row per bruh
/// still working in it.
#[must_use]
pub fn room_lines(
    messages: &[RoomMessage],
    runs: &[ReactiveRun],
    outbox: &[OutboxItem],
    room_id: &str,
) -> Vec<RoomLine> {
    let mut ordered: Vec<&RoomMessage> = messages.iter().collect();
    ordered.sort_by_key(|message| message.seq);
    let mut lines: Vec<RoomLine> = ordered
        .into_iter()
        .map(|message| {
            let message_id = message.id.clone();
            match &message.author {
                RoomAuthor::Owner => RoomLine::Owner {
                    message_id,
                    text: message.text.clone(),
                    at: message.created_at,
                },
                RoomAuthor::System => RoomLine::System {
                    message_id,
                    text: message.text.clone(),
                },
                RoomAuthor::Bruh { agent_id } => {
                    let agent_id = agent_id.clone();
                    match &message.outbox_id {
                        Some(outbox_id) => match outbox.iter().find(|item| &item.id == outbox_id) {
                            Some(item) => RoomLine::Card {
                                message_id,
                                agent_id,
                                item: item.clone(),
                            },
                            None => RoomLine::Asked {
                                message_id,
                                agent_id,
                                summary: message.text.clone(),
                                question: message.question,
                            },
                        },
                        None => RoomLine::Bruh {
                            message_id,
                            agent_id,
                            text: message.text.clone(),
                            failed: message.failed,
                            at: message.created_at,
                        },
                    }
                }
            }
        })
        .collect();
    let mut working: Vec<&ReactiveRun> = runs
        .iter()
        .filter(|run| {
            run.trigger.as_ref().and_then(|t| t.room_id()) == Some(room_id)
                && matches!(run.status, RunStatus::Queued | RunStatus::Running)
        })
        .collect();
    working.sort_by_key(|run| run.created_at);
    lines.extend(working.into_iter().map(|run| RoomLine::Working {
        run_id: run.id.clone(),
        agent_id: run.agent_id.clone(),
    }));
    lines
}

/// What identifies a line as drawn: a line is redrawn only when this changes.
#[must_use]
pub fn room_line_key(line: &RoomLine) -> String {
    match line {
        RoomLine::Owner { message_id, .. } => format!("owner:{message_id}"),
        RoomLine::Bruh {
            message_id, failed, ..
        } => format!("bruh:{message_id}:{failed}"),
        RoomLine::System { message_id, .. } => format!("system:{message_id}"),
        RoomLine::Card {
            message_id, item, ..
        } => format!(
            "card:{}:{}:{:?}",
            message_id,
            item.resolved_at.is_some(),
            item.approval.as_ref().map(|approval| approval.state)
        ),
        RoomLine::Asked { message_id, .. } => format!("asked:{message_id}"),
        RoomLine::Working { run_id, .. } => format!("working:{run_id}"),
    }
}

/// What a transcript follows: it scrolls to its newest line whenever this
/// changes. It is the newest message's id and the last line's key: a
/// room's first messages load above any working line, which stays last,
/// so the newest message changes even when the last line does not, while
/// Load earlier puts messages above and changes neither.
#[must_use]
pub fn room_follow_key(lines: &[RoomLine]) -> (Option<String>, Option<String>) {
    let newest = lines
        .iter()
        .rev()
        .find_map(line_message_id)
        .map(str::to_string);
    (newest, lines.last().map(room_line_key))
}

/// The text a line draws as Markdown, as the thread chat draws a reply: a
/// bruh's message. The owner's words stay as typed, as thread chats show
/// the user's turns, and failed and system lines stay plain.
#[must_use]
pub fn room_markdown(line: &RoomLine) -> Option<&str> {
    match line {
        RoomLine::Bruh {
            text,
            failed: false,
            ..
        } => Some(text),
        _ => None,
    }
}

/// What a screen reader should hear when the transcript changes: the
/// lines below `newest`, the newest message it showed before, apart from
/// the owner's own and the working lines. `None` on opening (no `newest`
/// yet), when lines only loaded above it, or when nothing new is worth
/// reading.
#[must_use]
pub fn room_announcement(
    lines: &[RoomLine],
    newest: Option<&str>,
    bruhs: &[BruhState],
) -> Option<String> {
    let newest = newest?;
    let at = lines
        .iter()
        .position(|line| line_message_id(line) == Some(newest))?;
    let said: Vec<String> = lines[at + 1..]
        .iter()
        .filter_map(|line| match line {
            RoomLine::Bruh { agent_id, text, .. } => {
                Some(format!("{}: {text}", author_name(agent_id, bruhs)))
            }
            RoomLine::System { text, .. } => Some(text.clone()),
            RoomLine::Card { agent_id, item, .. } => {
                let asked = item
                    .approval
                    .as_ref()
                    .map_or(item.title.as_str(), |approval| approval.summary.as_str());
                Some(format!("{}: {asked}", author_name(agent_id, bruhs)))
            }
            RoomLine::Asked {
                agent_id, summary, ..
            } => Some(format!("{}: {summary}", author_name(agent_id, bruhs))),
            RoomLine::Owner { .. } | RoomLine::Working { .. } => None,
        })
        .collect();
    (!said.is_empty()).then(|| said.join("\n"))
}

/// The message a line draws, or `None` for a working line.
fn line_message_id(line: &RoomLine) -> Option<&str> {
    match line {
        RoomLine::Owner { message_id, .. }
        | RoomLine::Bruh { message_id, .. }
        | RoomLine::System { message_id, .. }
        | RoomLine::Card { message_id, .. }
        | RoomLine::Asked { message_id, .. } => Some(message_id),
        RoomLine::Working { .. } => None,
    }
}

/// Puts a page of messages into those shown, replacing repeats by id, in
/// `seq` order.
pub fn merge_messages(shown: &mut Vec<RoomMessage>, page: Vec<RoomMessage>) {
    for message in page {
        match shown.iter_mut().find(|known| known.id == message.id) {
            Some(known) => *known = message,
            None => shown.push(message),
        }
    }
    shown.sort_by_key(|message| message.seq);
}

/// A bruh's current name, or [`FORMER_BRUH`] once it is deleted.
#[must_use]
pub fn author_name(agent_id: &str, bruhs: &[BruhState]) -> String {
    bruhs
        .iter()
        .find(|bruh| bruh.agent_id == agent_id)
        .map_or_else(|| FORMER_BRUH.to_string(), |bruh| bruh.name.clone())
}

/// The rail's order: name without case, then id.
pub fn room_order(rooms: &mut [RoomState]) {
    rooms.sort_by(|a, b| {
        a.room
            .name
            .to_lowercase()
            .cmp(&b.room.name.to_lowercase())
            .then_with(|| a.room.id.cmp(&b.room.id))
    });
}

/// "Ada, Bo and Cy", or "No members".
#[must_use]
pub fn members_line(room: &Room, bruhs: &[BruhState]) -> String {
    let names: Vec<String> = room
        .members
        .iter()
        .map(|id| author_name(id, bruhs))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    if names.is_empty() {
        "No members".to_string()
    } else {
        join_names(&names)
    }
}

/// The rail's second line: who is working, else who is in the room.
#[must_use]
pub fn room_status_line(state: &RoomState, bruhs: &[BruhState]) -> String {
    let names: Vec<String> = state
        .working
        .iter()
        .map(|id| author_name(id, bruhs))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    match names.as_slice() {
        [] => members_line(&state.room, bruhs),
        [one] => working_line(one),
        many => format!("{} are working", join_names(many)),
    }
}

/// An `@` being typed at `caret`: the byte index of the `@` and the text
/// after it. The `@` opens at the start or after whitespace or `(`, and the
/// text after it holds no whitespace.
#[must_use]
pub fn mention_query(text: &str, caret: usize) -> Option<(usize, String)> {
    let before = text.get(..caret)?;
    let at = before.rfind(|c: char| c == '@' || c.is_whitespace())?;
    if !before[at..].starts_with('@') {
        return None;
    }
    let opens = before[..at]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || c == '(');
    opens.then(|| (at, before[at + 1..].to_string()))
}

/// The room's members the query names: name starts with it, then name
/// contains it, each in the room's member order.
#[must_use]
pub fn member_hits<'a>(room: &Room, bruhs: &'a [BruhState], query: &str) -> Vec<&'a BruhState> {
    let query = query.to_lowercase();
    let members: Vec<&BruhState> = room
        .members
        .iter()
        .filter_map(|id| bruhs.iter().find(|bruh| &bruh.agent_id == id))
        .collect();
    let prefix = |bruh: &&BruhState| bruh.name.to_lowercase().starts_with(&query);
    let contains = |bruh: &&BruhState| bruh.name.to_lowercase().contains(&query);
    members
        .iter()
        .copied()
        .filter(prefix)
        .chain(
            members
                .iter()
                .copied()
                .filter(|bruh| !prefix(bruh) && contains(bruh)),
        )
        .collect()
}

/// The room's members who are still in the crew, in room order.
#[must_use]
pub fn member_states(room: &Room, bruhs: &[BruhState]) -> Vec<BruhState> {
    room.members
        .iter()
        .filter_map(|id| bruhs.iter().find(|bruh| bruh.agent_id == *id).cloned())
        .collect()
}

/// Why the room composer is off, or `None` while it posts. An older
/// service gives its reason (empty while the version is still unknown); a
/// room without members asks for one.
#[must_use]
pub fn room_composer_block(
    rooms_ready: bool,
    rooms_reason: Option<&'static str>,
    members: usize,
) -> Option<&'static str> {
    if !rooms_ready {
        return Some(rooms_reason.unwrap_or_default());
    }
    (members == 0).then_some(NO_MEMBERS)
}

/// The hint under the room composer: a room with members but no lead only
/// hands work to the bruhs a post names.
#[must_use]
pub fn room_composer_hint(room: &Room) -> Option<&'static str> {
    (!room.members.is_empty() && room.lead.is_none()).then_some(NO_LEAD_HINT)
}

/// The post a room draft sends: its text with each chip read out, or
/// `None` for a blank draft. The owner's words are sent as written.
#[must_use]
pub fn room_post(room_id: &str, text: &str, chips: &[ContextChip]) -> Option<ReactiveCommand> {
    if text.trim().is_empty() {
        return None;
    }
    Some(ReactiveCommand::PostRoom {
        room_id: room_id.to_string(),
        text: expand_prompt(text, chips),
    })
}

/// The draft to put back after the service refused the post made from
/// `posted` (its text and chips): the post, unless the owner has written
/// something new since.
#[must_use]
pub fn refused_draft(
    draft: &str,
    posted: Option<(String, Vec<ContextChip>)>,
) -> Option<(String, Vec<ContextChip>)> {
    posted.filter(|_| draft.trim().is_empty())
}

/// The web composer's last post until the service takes it or refuses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPost {
    pub text: String,
    pub chips: Vec<ContextChip>,
    /// An error that showed while the post was on its way. A refusal ends
    /// the wait in the same step, so this one is not the post's and never
    /// brings it back.
    seen_error: Option<String>,
}

impl PendingPost {
    #[must_use]
    pub fn new(text: String, chips: Vec<ContextChip>) -> Self {
        Self {
            text,
            chips,
            seen_error: None,
        }
    }
}

/// What became of `posted`, as the crew's `error` and `busy` (a command on
/// its way) now say: the draft to put back when the service refused it
/// (see [`refused_draft`]). A post the service took is forgotten, and so is
/// one whose only error showed while it was still on its way, so a second
/// Send never posts it twice.
#[must_use]
pub fn settle_post(
    posted: &mut Option<PendingPost>,
    draft: &str,
    error: Option<&str>,
    busy: bool,
) -> Option<(String, Vec<ContextChip>)> {
    let post = posted.as_mut()?;
    if busy {
        if let Some(error) = error {
            post.seen_error = Some(error.to_string());
        }
        return None;
    }
    let refused = error.is_some_and(|error| post.seen_error.as_deref() != Some(error));
    let post = posted.take()?;
    refused
        .then(|| refused_draft(draft, Some((post.text, post.chips))))
        .flatten()
}

/// The room settings form.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoomForm {
    pub name: String,
    pub members: Vec<String>,
    pub lead: Option<String>,
}

impl RoomForm {
    #[must_use]
    pub fn from_room(room: &Room) -> Self {
        Self {
            name: room.name.clone(),
            members: room.members.clone(),
            lead: room.lead.clone(),
        }
    }

    /// Adds or removes a member; removing the lead clears it.
    pub fn toggle_member(&mut self, agent_id: &str) {
        if let Some(at) = self.members.iter().position(|id| id == agent_id) {
            self.members.remove(at);
            if self.lead.as_deref() == Some(agent_id) {
                self.lead = None;
            }
        } else {
            self.members.push(agent_id.to_string());
        }
    }
}

/// The form a room dialog opens with: blank for a new room, else the room
/// without members who have left the crew (and a lead who left with them),
/// so an untouched form still saves.
#[must_use]
pub fn room_form_for(room: Option<&Room>, crew: &[BruhState]) -> RoomForm {
    let Some(room) = room else {
        return RoomForm::default();
    };
    let mut form = RoomForm::from_room(room);
    form.members
        .retain(|id| crew.iter().any(|bruh| bruh.agent_id == *id));
    if form
        .lead
        .as_ref()
        .is_some_and(|lead| !form.members.contains(lead))
    {
        form.lead = None;
    }
    form
}

/// The lead picker's choices as (agent id, name): [`NO_LEAD`] with an empty
/// id, then each checked member in crew order.
#[must_use]
pub fn lead_choices(form: &RoomForm, crew: &[BruhState]) -> Vec<(String, String)> {
    std::iter::once((String::new(), NO_LEAD.to_string()))
        .chain(
            crew.iter()
                .filter(|bruh| form.members.contains(&bruh.agent_id))
                .map(|bruh| (bruh.agent_id.clone(), bruh.name.clone())),
        )
        .collect()
}

/// The command a saved form sends: create for a new room, update for a
/// changed one, `None` when nothing changed, or the first rule it breaks.
pub fn room_command(
    existing: Option<&Room>,
    id: &str,
    form: &RoomForm,
    eligible: &[&str],
) -> Result<Option<ReactiveCommand>, &'static str> {
    let room = Room {
        id: id.to_string(),
        name: form.name.trim().to_string(),
        members: form.members.clone(),
        lead: form.lead.clone(),
    };
    check_room(&room, eligible)?;
    Ok(match existing {
        Some(current) if *current == room => None,
        Some(_) => Some(ReactiveCommand::UpdateRoom { room }),
        None => Some(ReactiveCommand::CreateRoom { room }),
    })
}

#[cfg(test)]
mod tests;
