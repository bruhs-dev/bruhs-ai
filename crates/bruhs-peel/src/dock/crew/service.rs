use super::*;
use bruhs_models::{agent::AgentProvider, ids::validate_id};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Default)]
pub(crate) struct History {
    pub runs: Vec<ReactiveRun>,
    pub messages: Vec<RoomMessage>,
    pub cursor: Option<String>,
}

fn valid<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = HashSet::new();
    ids.into_iter()
        .all(|id| validate_id(id).is_ok() && seen.insert(id))
}

pub(super) fn checked(mut s: ReactiveSnapshot) -> Result<Arc<ReactiveSnapshot>, String> {
    if !valid(s.agents.iter().map(|a| a.id.as_str()))
        || !valid(s.bruhs.iter().map(|b| b.agent_id.as_str()))
        || !valid(s.rooms.iter().map(|r| r.room.id.as_str()))
        || !valid(s.proposals.iter().map(|p| p.id.as_str()))
        || !valid(s.outbox.iter().map(|o| o.id.as_str()))
        || !valid(s.runs.iter().map(|r| r.id.as_str()))
        || s.bruhs.iter().any(|b| {
            !s.agents
                .iter()
                .any(|a| a.id == b.agent_id && a.name == b.name)
        })
    {
        return Err("Invalid Crew records. Refresh before continuing.".into());
    }
    rail_order(&mut s.bruhs);
    room_order(&mut s.rooms);
    Ok(Arc::new(s))
}

pub(super) fn load(host: &dyn AutomationHost) -> Result<Arc<ReactiveSnapshot>, String> {
    checked(
        host.snapshot()
            .map_err(|_| "Couldn’t load Crew. Check the local background service and refresh.")?,
    )
}

pub(super) fn history(
    host: &dyn AutomationHost,
    target: &Target,
    before: Option<&str>,
) -> Result<History, String> {
    let mut page = History::default();
    let bad = "This page doesn’t belong to the selected conversation.";
    match target {
        Target::Bruh(id) => {
            page.runs = host.run_page(id, before)?;
            if !valid(page.runs.iter().map(|r| r.id.as_str()))
                || page.runs.iter().any(|r| r.agent_id != *id)
            {
                return Err(bad.into());
            }
            if may_have_more(page.runs.len()) {
                page.cursor = page.runs.last().map(|r| r.id.clone());
            }
        }
        Target::Room(id) => {
            page.messages = host.room_messages(id, before)?;
            if !valid(page.messages.iter().map(|r| r.id.as_str()))
                || page.messages.iter().any(|r| r.room_id != *id)
            {
                return Err(bad.into());
            }
            if may_have_more(page.messages.len()) {
                page.cursor = page.messages.last().map(|r| r.id.clone());
            }
        }
    }
    if page.cursor.as_deref().is_some_and(|id| Some(id) == before) {
        return Err("Couldn’t load earlier messages.".into());
    }
    Ok(page)
}

pub(super) fn trusted(host: &dyn AutomationHost, id: &str, project: &str) -> Result<(), String> {
    if !project.is_empty() && (!Path::new(project).is_absolute() || !host.trusted_bruh(id, project))
    {
        return Err("This project is no longer trusted.".into());
    }
    Ok(())
}

pub(super) fn models(
    host: &dyn AutomationHost,
    id: &str,
    project: &str,
) -> Result<Vec<String>, String> {
    trusted(host, id, project)?;
    let models: Vec<_> = host
        .models(project)?
        .models
        .into_iter()
        .filter(|m| !m.provider.is_external() && !m.is_legacy)
        .map(|m| m.id)
        .collect();
    if models.is_empty() {
        return Err("Enable a model in Providers before creating a bruh.".into());
    }
    Ok(models)
}

pub(super) fn addressed(room: &Room, text: &str, s: &ReactiveSnapshot) -> Vec<String> {
    let members: Vec<_> = s
        .bruhs
        .iter()
        .filter(|b| room.members.contains(&b.agent_id))
        .map(|b| RoomMember {
            agent_id: &b.agent_id,
            name: &b.name,
        })
        .collect();
    recipients(text, room, &members, &RoomAuthor::Owner)
}

const STALE: &str = "Crew changed. Refresh and review the latest details before trying again.";

pub(super) fn commit(
    host: &dyn AutomationHost,
    old: &ReactiveSnapshot,
    command: ReactiveCommand,
) -> Result<Arc<ReactiveSnapshot>, String> {
    use ReactiveCommand::*;
    let now = load(host)?;
    if !crew_commands_ready(now.protocol) || old.protocol != now.protocol {
        return Err(STALE.into());
    }
    let check = |id: &str, activate: bool| -> Result<(), String> {
        let b = old.bruhs.iter().find(|b| b.agent_id == id).ok_or(STALE)?;
        let a = old.agents.iter().find(|a| a.id == id).ok_or(STALE)?;
        if !now.agents.contains(a) || !now.bruhs.contains(b) {
            return Err(STALE.into());
        }
        if activate {
            trusted(host, id, &a.project_path)?;
        }
        Ok(())
    };
    let identity = |agent: &ReactiveAgent| -> Result<(), String> {
        if !models(host, &agent.id, &agent.project_path)?.contains(&agent.model) {
            return Err("Choose an available model.".into());
        }
        Ok(())
    };
    match &command {
        CreateBruh { agent, access, .. }
            if *access == BruhAccess::default() && !now.agents.iter().any(|a| a.id == agent.id) =>
        {
            identity(agent)?
        }
        Apply {
            change: ReactiveChange::SaveAgent { agent },
        } => {
            check(&agent.id, true)?;
            identity(agent)?;
        }
        SetBruh {
            agent_id,
            look,
            access,
            effort,
        } => {
            let old = current_settings(&now, agent_id).ok_or(STALE)?;
            let profile_changed = old.look != *look || old.effort != *effort;
            if (profile_changed && !cfg!(target_os = "macos"))
                || (!profile_changed && old.access == *access)
                || (old.effort != *effort
                    && effort.as_deref().is_some_and(|v| {
                        !bruhs_models::logic::run_place::CLAUDE_EFFORTS.contains(&v)
                    }))
                || (old.access != *access
                    && (level_unavailable(access.level, AgentProvider::for_model(&old.model))
                        .is_some()
                        || access.can_deliver && access.level != AccessLevel::Full))
            {
                return Err(STALE.into());
            }
            check(agent_id, raises_access(&old.access, access))?;
        }
        SetComputer { agent_id, on } => {
            let old = current_settings(&now, agent_id).ok_or(STALE)?;
            if old.computer == *on
                || computer_switch_off(
                    old.access.level,
                    AgentProvider::for_model(&old.model),
                    Some(now.protocol),
                )
            {
                return Err(STALE.into());
            }
            check(agent_id, *on)?;
        }
        Chat { agent_id, .. } | ResumeBruh { agent_id } => check(agent_id, true)?,
        StopBruh { agent_id } => check(agent_id, false)?,
        ResumeAll
            if old.bruhs == now.bruhs
                && old.agents == now.agents
                && now.bruhs.iter().any(|b| b.status == BruhStatus::Paused) =>
        {
            for b in &now.bruhs {
                check(&b.agent_id, true)?;
            }
        }
        StopAll if old.bruhs == now.bruhs && old.agents == now.agents => {}
        DecideProposal { id, approve } => {
            let proposal = old.proposals.iter().find(|p| p.id == *id).ok_or(STALE)?;
            let ReactiveChange::SetMemory { agent_id, .. } = &proposal.change else {
                return Err(STALE.into());
            };
            check(agent_id, *approve)?;
            if proposal.status != ProposalStatus::Pending || !now.proposals.contains(proposal) {
                return Err(STALE.into());
            }
        }
        DecideApproval { id, .. } | AnswerOutbox { id, .. } | DismissOutbox { id } => {
            let item = old
                .outbox
                .iter()
                .find(|i| i.id == *id && i.resolved_at.is_none())
                .ok_or(STALE)?;
            check(
                &item.agent_id,
                matches!(
                    command,
                    DecideApproval { approve: true, .. } | AnswerOutbox { .. }
                ),
            )?;
            if !now.outbox.contains(item) {
                return Err(STALE.into());
            }
        }
        ApproveRun { id } | CancelRun { id } => {
            let run = old
                .runs
                .iter()
                .find(|r| r.id == *id && r.status == RunStatus::AwaitingReview)
                .ok_or(STALE)?;
            check(&run.agent_id, matches!(command, ApproveRun { .. }))?;
            if !now.runs.contains(run) {
                return Err(STALE.into());
            }
        }
        CreateRoom { room } | UpdateRoom { room } if rooms_ready(now.protocol) => {
            if old.rooms.iter().find(|r| r.room.id == room.id)
                != now.rooms.iter().find(|r| r.room.id == room.id)
            {
                return Err(STALE.into());
            }
            for id in &room.members {
                check(id, false)?;
            }
        }
        DeleteRoom { id } if rooms_ready(now.protocol) => {
            let room = old.rooms.iter().find(|r| r.room.id == *id).ok_or(STALE)?;
            if !room.working.is_empty() || !now.rooms.contains(room) {
                return Err(STALE.into());
            }
            for member in &room.room.members {
                check(member, false)?;
            }
        }
        PostRoom { room_id, text } if rooms_ready(now.protocol) => {
            let room = old
                .rooms
                .iter()
                .find(|r| r.room.id == *room_id)
                .ok_or(STALE)?;
            if !now.rooms.contains(room) {
                return Err(STALE.into());
            }
            let active = addressed(&room.room, text, old);
            for id in &room.room.members {
                check(id, active.contains(id))?;
            }
        }
        _ => return Err(STALE.into()),
    }
    let result = checked(host.change(command.clone())?)?;
    let confirmed = match command {
        CreateRoom { room } | UpdateRoom { room } => result.rooms.iter().any(|r| r.room == room),
        DeleteRoom { id } => !result.rooms.iter().any(|r| r.room.id == id),
        #[cfg(target_os = "macos")]
        Apply {
            change: ReactiveChange::SaveAgent { agent },
        } => result.agents.contains(&agent),
        SetBruh {
            agent_id,
            access,
            look,
            effort,
        } => result.bruhs.iter().any(|b| {
            b.agent_id == agent_id && b.access == access && b.look == look && b.effort == effort
        }),
        SetComputer { agent_id, on } => result
            .bruhs
            .iter()
            .any(|b| b.agent_id == agent_id && b.computer == on),
        _ => true,
    };
    if !confirmed {
        return Err("Couldn’t verify this change. Refresh before trying again.".into());
    }
    Ok(result)
}

#[cfg(target_os = "macos")]
pub(super) fn same_plugins(before: &ReactiveSnapshot, now: &ReactiveSnapshot, id: &str) -> bool {
    let old = before.bruhs.iter().find(|b| b.agent_id == id);
    let current = now.bruhs.iter().find(|b| b.agent_id == id);
    old.zip(current)
        .is_some_and(|(a, b)| a.apps == b.apps && a.mail == b.mail)
}

#[cfg(target_os = "macos")]
pub(super) fn finish_settings(
    host: &dyn AutomationHost,
    before: &ReactiveSnapshot,
    fresh: &ReactiveSnapshot,
    expected: &BruhSettings,
    command: ReactiveCommand,
) -> Result<Arc<ReactiveSnapshot>, String> {
    let (agent_id, partial) = match &command {
        ReactiveCommand::SetComputer { agent_id, .. } =>
            (agent_id,"Earlier changes were saved. Couldn’t confirm Computer. Refresh before trying again."),
        ReactiveCommand::SetBruh { agent_id, .. } =>
            (agent_id,"The identity was saved. Couldn’t confirm the remaining settings. Refresh before trying again."),
        _ => return Err(STALE.into()),
    };
    let old = before
        .agents
        .iter()
        .find(|a| &a.id == agent_id)
        .ok_or(partial)?;
    let agent = fresh
        .agents
        .iter()
        .find(|a| &a.id == agent_id)
        .ok_or(partial)?;
    if before.protocol != fresh.protocol
        || old.project_path != agent.project_path
        || !same_plugins(before, fresh, agent_id)
        || current_settings(fresh, agent_id).as_ref() != Some(expected)
    {
        return Err(partial.into());
    }
    commit(host, fresh, command).map_err(|_| partial.to_owned())
}
