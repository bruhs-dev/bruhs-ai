//! A local agent's persona becoming a bruh, and memory moved in from another
//! assistant. Imported memory never rides a `CreateBruh`: it reaches a bruh
//! only as a pending `SetMemory` proposal the owner approves (D11 to D13).

use super::lines::fill;
use super::{
    is_hidden_char, persona_lines, PersonaCandidate, CUT_MARK, EXPORT_MEMORY_FROM_TEMPLATE,
    IDENTITY_FROM, MEMORY_WAITS, MOVE_IN_EMPTY, MOVE_IN_TOO_LONG, PASTED_ANSWER_TEMPLATE,
};
use crate::agent::DEFAULT_AGENT_MODEL;
use crate::crew::BruhDraft;
use crate::logic::portable::ImportSource;
use crate::reactive::{
    ProposalStatus, ReactiveChange, ReactiveCommand, ReactiveSnapshot, MAX_TEXT_CHARS,
};
use crate::time::EpochMs;
use std::collections::HashSet;

/// Characters a persona's name keeps.
const MAX_PERSONA_NAME_CHARS: usize = 40;

/// The `IDENTITY.md` labels Bruhs carries into a bruh's instructions, as the
/// file names them.
const NAME_LABEL: &str = "Name";
const CREATURE_LABEL: &str = "Creature";
const VIBE_LABEL: &str = "Vibe";
/// The labels left out, because bruhs use faces.
const EMOJI_LABEL: &str = "Emoji";
const AVATAR_LABEL: &str = "Avatar";

/// The fields of an OpenClaw `IDENTITY.md` (R§4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityFields {
    pub name: Option<String>,
    pub creature: Option<String>,
    pub vibe: Option<String>,
    pub emoji: Option<String>,
    pub avatar: Option<String>,
}

/// Reads `- **Label:** value`, `- Label: value` and `Label: value` lines.
/// Labels match without regard to case, and the first line with a value
/// wins. An empty value, or one that is only a parenthesised placeholder
/// such as `(pick something you like)`, is no value.
pub fn identity_fields(text: &str) -> IdentityFields {
    let mut fields = IdentityFields::default();
    for (label, value) in text.lines().filter_map(identity_line) {
        let slot = [
            (NAME_LABEL, &mut fields.name),
            (CREATURE_LABEL, &mut fields.creature),
            (VIBE_LABEL, &mut fields.vibe),
            (EMOJI_LABEL, &mut fields.emoji),
            (AVATAR_LABEL, &mut fields.avatar),
        ]
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(label));
        if let Some((_, slot)) = slot {
            if slot.is_none() {
                *slot = identity_value(value);
            }
        }
    }
    fields
}

/// One line's label and raw value, when it is shaped like a field.
fn identity_line(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    let line = line.strip_prefix('-').map_or(line, str::trim_start);
    if let Some(bold) = line.strip_prefix("**") {
        let (label, rest) = bold.split_once("**")?;
        return match label.strip_suffix(':') {
            Some(label) => Some((label.trim(), rest)),
            None => Some((label.trim(), rest.trim_start().strip_prefix(':')?)),
        };
    }
    let (label, value) = line.split_once(':')?;
    Some((label.trim(), value))
}

/// A field's value: trimmed, and out of one layer of `*` or `_` emphasis,
/// so `*Pinch*` is Pinch and `_(how do you come across?)_` a placeholder.
fn identity_value(raw: &str) -> Option<String> {
    let value = raw.trim();
    let value = ['*', '_']
        .into_iter()
        .find_map(|mark| value.strip_prefix(mark)?.strip_suffix(mark))
        .map_or(value, str::trim);
    let placeholder = value.starts_with('(') && value.ends_with(')');
    (!value.is_empty() && !placeholder).then(|| value.to_string())
}

/// A Hermes memory file's entries: split on a section sign on its own line,
/// trimmed, with empty entries and exact repeats left out, in file order.
pub fn hermes_entries(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let mut seen = HashSet::new();
    text.split("\n§\n")
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && seen.insert(*entry))
        .map(str::to_string)
        .collect()
}

/// What a scan read from one workspace or home, before it is assembled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaTexts {
    pub source: ImportSource,
    /// The Hermes profile name, else the source's label.
    pub fallback_name: String,
    pub identity: Option<IdentityFields>,
    /// (file label, text), in priority order.
    pub instructions: Vec<(String, String)>,
    /// (file label, text), in priority order.
    pub memory: Vec<(String, String)>,
}

/// A persona's name, job and memory, each within [`MAX_TEXT_CHARS`] and
/// free of NUL, so the store takes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssembledPersona {
    pub name: String,
    pub instructions: String,
    pub memory: String,
    /// Some text was cut to fit.
    pub clipped: bool,
    /// Labels of the identity fields left out, such as "Emoji".
    pub dropped_identity: Vec<String>,
}

/// The instructions are an identity block (`Identity from IDENTITY.md`, then
/// a line for each of Name, Creature and Vibe that is set) and then each
/// instruction file under `## <file>`. The memory is each memory file under
/// `## <source label>: <file>`. Each is cut to [`MAX_TEXT_CHARS`].
pub fn assemble_persona(texts: &PersonaTexts) -> AssembledPersona {
    let identity = texts.identity.clone().unwrap_or_default();
    let mut identity_lines = Vec::new();
    if let Some(name) = clean_name(identity.name.as_deref()) {
        identity_lines.push(format!("{NAME_LABEL}: {name}"));
    }
    for (label, value) in [
        (CREATURE_LABEL, &identity.creature),
        (VIBE_LABEL, &identity.vibe),
    ] {
        if let Some(value) = value {
            identity_lines.push(format!("{label}: {value}"));
        }
    }
    let mut sections = Vec::with_capacity(texts.instructions.len() + 1);
    if !identity_lines.is_empty() {
        // No label: the block's first line is its own heading.
        let block = format!("{IDENTITY_FROM}\n{}", identity_lines.join("\n"));
        sections.push((String::new(), block));
    }
    sections.extend(texts.instructions.iter().cloned());
    let (instructions, instructions_cut) = fit_sections(
        &sections,
        |label| {
            if label.is_empty() {
                String::new()
            } else {
                format!("## {label}")
            }
        },
        MAX_TEXT_CHARS,
    );
    let source = texts.source.label();
    let (memory, memory_cut) = fit_sections(
        &texts.memory,
        |label| format!("## {source}: {label}"),
        MAX_TEXT_CHARS,
    );
    let dropped_identity = [
        (EMOJI_LABEL, &identity.emoji),
        (AVATAR_LABEL, &identity.avatar),
    ]
    .into_iter()
    .filter(|(_, value)| value.is_some())
    .map(|(label, _)| label.to_string())
    .collect();
    AssembledPersona {
        name: persona_name(identity.name.as_deref(), &texts.fallback_name),
        instructions,
        memory,
        clipped: instructions_cut || memory_cut,
        dropped_identity,
    }
}

/// The shared cut rule: each non-empty section, as its heading (when there
/// is one), a blank line and its trimmed text less any NUL, joined by blank
/// lines. Whole sections go in while they fit `budget` characters; the first that
/// doesn't is cut at a character to end with [`CUT_MARK`] inside the budget,
/// and the ones after it are dropped. The flag says whether anything was cut.
fn fit_sections(
    sections: &[(String, String)],
    heading: impl Fn(&str) -> String,
    budget: usize,
) -> (String, bool) {
    let mut out = String::new();
    let mut used = 0;
    for (label, text) in sections {
        // A NUL is invisible and makes the store refuse the whole text.
        let text = text.replace('\0', "");
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let head = heading(label);
        let mut piece = String::new();
        if !out.is_empty() {
            piece.push_str("\n\n");
        }
        if !head.is_empty() {
            piece.push_str(&head);
            piece.push_str("\n\n");
        }
        piece.push_str(text);
        out.push_str(&piece);
        used += piece.chars().count();
        if used > budget {
            let keep = budget.saturating_sub(CUT_MARK.chars().count());
            let mut cut = take_chars(&out, keep).trim_end().to_string();
            cut.push_str(CUT_MARK);
            return (cut, true);
        }
    }
    (out, false)
}

/// The first `n` characters of `text`.
fn take_chars(text: &str, n: usize) -> &str {
    text.char_indices()
        .nth(n)
        .map_or(text, |(at, _)| &text[..at])
}

/// `raw` without hidden characters, trimmed and cut to
/// [`MAX_PERSONA_NAME_CHARS`], when anything is left.
fn clean_name(raw: Option<&str>) -> Option<String> {
    let kept: String = raw?.chars().filter(|c| !is_hidden_char(*c)).collect();
    let name = take_chars(kept.trim(), MAX_PERSONA_NAME_CHARS).trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

/// IDENTITY's name when it has one, else `fallback` (the Hermes profile
/// name or the source's label), each cleaned the same way.
pub fn persona_name(raw: Option<&str>, fallback: &str) -> String {
    clean_name(raw)
        .or_else(|| clean_name(Some(fallback)))
        .unwrap_or_default()
}

/// The Create bruh dialog's starting values for a persona. The memory stays
/// out: it is proposed once the bruh exists ([`after_created`]).
pub fn draft_from_persona(persona: &PersonaCandidate, fallback_model: &str) -> BruhDraft {
    BruhDraft {
        name: persona.name.clone(),
        instructions: persona.instructions.clone(),
        model: fallback_model.to_string(),
        effort: None,
    }
}

/// A persona as the Create bruh dialog takes it: the draft, the memory to
/// propose after creation, and the preview lines shown under the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPrefill {
    pub draft: BruhDraft,
    pub memory: String,
    pub lines: Vec<String>,
}

/// The prefill for **Make this bruh**, on [`DEFAULT_AGENT_MODEL`], its
/// instructions and memory through [`without_hidden_chars`].
pub fn prefill_from_persona(persona: &PersonaCandidate) -> ImportPrefill {
    let mut draft = draft_from_persona(persona, DEFAULT_AGENT_MODEL);
    // What the owner reviews, in the Job field and on the Approve card,
    // carries no hidden or reordering characters from the persona's files.
    draft.instructions = without_hidden_chars(&draft.instructions);
    ImportPrefill {
        draft,
        memory: without_hidden_chars(&persona.memory),
        lines: persona_lines(persona),
    }
}

/// What to send once the bruh made from `prefill` appears as `agent_id`:
/// its memory as a proposal, or nothing when it has none.
pub fn after_created(prefill: &ImportPrefill, agent_id: &str) -> Option<ReactiveCommand> {
    (!prefill.memory.trim().is_empty())
        .then(|| propose_memory(agent_id.to_string(), prefill.memory.clone()))
}

/// What By prompt's **Make a bruh** starts from: the answer in the area,
/// when there is any, waiting as the new bruh's memory proposal under
/// `## <from>`, so pasted or exported memory isn't lost for want of a
/// bruh. Nothing in the area opens a blank bruh (`Ok(None)`); text over
/// the cap is refused with its copy, and the area keeps it.
pub fn prefill_for_answer(answer: &str, from: &str) -> Result<Option<ImportPrefill>, &'static str> {
    match moved_in_memory("", answer, from) {
        Ok(memory) => Ok(Some(ImportPrefill {
            draft: BruhDraft {
                name: String::new(),
                instructions: String::new(),
                model: DEFAULT_AGENT_MODEL.to_string(),
                effort: None,
            },
            memory,
            lines: vec![MEMORY_WAITS.to_string()],
        })),
        Err(MOVE_IN_EMPTY) => Ok(None),
        Err(copy) => Err(copy),
    }
}

/// The Move in dialog's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveInTab {
    OpenClaw,
    Hermes,
    ByPrompt,
}

/// How the Move in dialog opens: on a tab, and for By prompt, optionally
/// with the answer area filled and the heading it goes under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveInStart {
    pub tab: MoveInTab,
    pub text: Option<String>,
    pub from: Option<String>,
}

/// `text` without the characters that hide or reorder it (controls, format
/// characters such as U+202E and U+200B, and the like), keeping newline and
/// tab; a line or paragraph separator keeps its break as a newline. Text an
/// import shows the owner for review goes through this first.
pub fn without_hidden_chars(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\u{2028}' | '\u{2029}') {
                '\n'
            } else {
                c
            }
        })
        .filter(|c| matches!(c, '\n' | '\t') || !is_hidden_char(*c))
        .collect()
}

/// `current` memory with `pasted` added under `## <from>`. The pasted text
/// goes through [`without_hidden_chars`] and is trimmed. Nothing to add is
/// [`MOVE_IN_EMPTY`]; a result over [`MAX_TEXT_CHARS`] characters is
/// [`MOVE_IN_TOO_LONG`].
pub fn moved_in_memory(current: &str, pasted: &str, from: &str) -> Result<String, &'static str> {
    let kept = without_hidden_chars(pasted);
    let text = kept.trim();
    if text.is_empty() {
        return Err(MOVE_IN_EMPTY);
    }
    let base = current.trim_end();
    let memory = if base.is_empty() {
        format!("## {from}\n\n{text}")
    } else {
        format!("{base}\n\n## {from}\n\n{text}")
    };
    if memory.chars().count() > MAX_TEXT_CHARS {
        return Err(MOVE_IN_TOO_LONG);
    }
    Ok(memory)
}

/// The heading for a pasted answer: "Pasted answer, 2026-11-21".
pub fn moved_in_from(date: &str) -> String {
    fill(PASTED_ANSWER_TEMPLATE, &[("date", date)])
}

/// The heading for memory from an export: "Claude.ai export".
pub fn export_memory_from(source: ImportSource) -> String {
    fill(EXPORT_MEMORY_FROM_TEMPLATE, &[("label", source.label())])
}

/// The only way imported memory travels: a proposal the owner decides.
pub fn propose_memory(agent_id: String, memory: String) -> ReactiveCommand {
    ReactiveCommand::Propose {
        change: ReactiveChange::SetMemory { agent_id, memory },
    }
}

/// Whether `proposed` doesn't start with the `current` memory (its trailing
/// whitespace aside, as [`moved_in_memory`] drops it), meaning approving
/// would replace a change made after it was proposed (D12). A deletion at
/// the end of the memory, or clearing it, still leaves a prefix and isn't
/// caught; the card shows the full proposed text.
pub fn memory_proposal_drops(current: &str, proposed: &str) -> bool {
    !proposed.starts_with(current.trim_end())
}

/// A pending `SetMemory` proposal for one bruh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingMemory<'a> {
    pub proposal_id: &'a str,
    pub memory: &'a str,
    pub created_at: EpochMs,
}

/// Every pending `SetMemory` proposal for `agent_id`, newest first.
pub fn pending_memory_proposals<'a>(
    snapshot: &'a ReactiveSnapshot,
    agent_id: &str,
) -> Vec<PendingMemory<'a>> {
    let mut pending: Vec<PendingMemory<'a>> = snapshot
        .proposals
        .iter()
        .filter(|proposal| proposal.status == ProposalStatus::Pending)
        .filter_map(|proposal| match &proposal.change {
            ReactiveChange::SetMemory {
                agent_id: id,
                memory,
            } if id == agent_id => Some(PendingMemory {
                proposal_id: &proposal.id,
                memory,
                created_at: proposal.created_at,
            }),
            _ => None,
        })
        .collect();
    pending.sort_by_key(|p| std::cmp::Reverse(p.created_at));
    pending
}

#[cfg(test)]
mod tests;
