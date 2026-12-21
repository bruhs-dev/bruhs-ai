use super::*;
use bruhs_models::{
    crew::{create_command, crew_commands_ready, BruhLook},
    reactive::{ReactiveCommand, ReactiveSnapshot, MAX_TEXT_CHARS},
};

pub trait MoveInHost: Send + Sync {
    fn scan(&self, source: ImportSource, folder: Option<&str>) -> Result<AgentScan, String>;
    fn snapshot(&self) -> Result<ReactiveSnapshot, String>;
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String>;
}

#[derive(Clone)]
pub(crate) struct Crew {
    pub(super) people: Vec<Person>,
}

#[derive(Clone)]
pub(super) struct Person {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) memory: String,
}

impl Crew {
    pub(super) fn read(host: &dyn MoveInHost) -> Result<Self, String> {
        Self::from_snapshot(&host.snapshot()?)
    }
    fn from_snapshot(snapshot: &ReactiveSnapshot) -> Result<Self, String> {
        if !crew_commands_ready(snapshot.protocol) {
            return Err("Update the background service before moving in.".into());
        }
        let mut seen = std::collections::HashSet::new();
        let mut people = Vec::new();
        for bruh in &snapshot.bruhs {
            let mut agents = snapshot
                .agents
                .iter()
                .filter(|agent| agent.id == bruh.agent_id);
            let Some(agent) = agents.next() else {
                return Err("Refresh the crew to load the latest details.".into());
            };
            if !seen.insert(&agent.id)
                || agents.next().is_some()
                || bruh.name != agent.name
                || bruhs_models::ids::validate_id(&agent.id).is_err()
            {
                return Err("The crew changed. Refresh before continuing.".into());
            }
            people.push(Person {
                id: agent.id.clone(),
                name: agent.name.clone(),
                memory: agent.memory.clone(),
            });
        }
        Ok(Self { people })
    }
}

pub(super) enum Plan {
    New { id: String, prefill: ImportPrefill },
    Propose { person: Person, memory: String },
}

pub(crate) struct Receipt {
    pub(super) name: String,
    pub(super) id: String,
    pub(super) status: String,
    pub(super) unconfirmed: Option<String>,
}

impl Plan {
    pub(super) fn build(form: &Form) -> Result<Self, String> {
        if let Some((id, prefill)) = &form.creation {
            let mut prefill = prefill.clone();
            let draft = &mut prefill.draft;
            draft.name = without_hidden_chars(&draft.name).trim().to_owned();
            draft.instructions = without_hidden_chars(&draft.instructions).trim().to_owned();
            if draft.name.is_empty() {
                return Err("Give the bruh a name.".into());
            }
            if [&draft.name, &draft.instructions, &prefill.memory]
                .iter()
                .any(|s| s.chars().count() > MAX_TEXT_CHARS)
            {
                return Err("Shorten the text to 16,000 characters or fewer.".into());
            }
            return Ok(Self::New {
                id: id.clone(),
                prefill,
            });
        }
        let Some(person) = form.person() else {
            return Err("Choose a bruh first.".into());
        };
        let memory = moved_in_memory(&person.memory, &form.answer, &form.heading)?;
        Ok(Self::Propose {
            person: person.clone(),
            memory,
        })
    }

    pub(super) fn run(self, host: &dyn MoveInHost) -> Result<Receipt, String> {
        let snapshot = host.snapshot()?;
        let crew = Crew::from_snapshot(&snapshot)?;
        let (id, name, memory) = match self {
            Self::New { id, prefill } => {
                let draft = &prefill.draft;
                let made = if snapshot.agents.iter().any(|agent| agent.id == id) {
                    snapshot
                } else {
                    host.change(create_command(id.clone(), draft, BruhLook::default(), None))?
                };
                Crew::from_snapshot(&made)?;
                let matching = made.agents.iter().any(|a| {
                    a.id == id
                        && a.name == draft.name
                        && a.instructions == draft.instructions
                        && a.memory.is_empty()
                        && a.model == draft.model
                        && a.enabled
                }) && made.bruhs.iter().any(|b| {
                    b.agent_id == id
                        && b.access == Default::default()
                        && !b.computer
                        && b.vault.is_empty()
                        && b.apps.is_empty()
                        && b.mail.is_empty()
                });
                if !matching {
                    return Err("Couldn’t verify the new read-only bruh. Check the crew before trying again.".into());
                }
                (id, draft.name.clone(), prefill.memory)
            }
            Self::Propose { person, memory } => {
                if !crew.people.iter().any(|p| {
                    p.id == person.id && p.name == person.name && p.memory == person.memory
                }) {
                    return Err(
                        "This bruh changed. Refresh and review the new memory first.".into(),
                    );
                }
                if pending_memory_proposals(&snapshot, &person.id)
                    .iter()
                    .any(|p| p.memory == memory)
                {
                    return Ok(Receipt {
                        status: memory_proposed_line(&person.name),
                        name: person.name,
                        id: person.id,
                        unconfirmed: None,
                    });
                }
                (person.id, person.name, memory)
            }
        };
        let mut receipt = Receipt {
            status: format!("Created {name} with read-only access."),
            id: id.clone(),
            name: name.clone(),
            unconfirmed: None,
        };
        if !memory.trim().is_empty() {
            let sent = host.change(propose_memory(id.clone(), memory.clone()));
            if sent.is_ok_and(|s| {
                pending_memory_proposals(&s, &id)
                    .iter()
                    .any(|p| p.memory == memory)
            }) {
                receipt.status = memory_proposed_line(&name);
            } else {
                receipt.status = format!("Couldn’t confirm the memory proposal for {name}. Check pending proposals before retrying.");
                receipt.unconfirmed = Some(memory);
            }
        }
        Ok(receipt)
    }
}
