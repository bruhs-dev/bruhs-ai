use super::{Live, Request, Thread};
use bruhs_models::{
    agent::{AgentProvider, PermissionMode},
    thread_link::ThreadAccess,
};
use std::path::Path;

impl Request {
    /// On project-aware launches, allow the Mac host to offer shared boards
    /// separately while keeping the turn's inter-thread tools disabled.
    pub fn shared_boards_only(&self) -> bool {
        self.project_scoped
            && self.thread_access == ThreadAccess::Off
            && self
                .project_path
                .as_deref()
                .is_some_and(|p| Path::new(p).is_absolute())
    }
}

pub(super) struct BoardTurn {
    project: String,
    access: ThreadAccess,
    can_propose: bool,
    turn_id: Option<String>,
}

fn can_propose(model: &str, mode: PermissionMode, access: ThreadAccess) -> bool {
    access != ThreadAccess::Read
        && match mode {
            PermissionMode::Plan => false,
            PermissionMode::Default => matches!(
                AgentProvider::for_model(model),
                AgentProvider::Claude | AgentProvider::Acp
            ),
            PermissionMode::AcceptEdits | PermissionMode::BypassPermissions => true,
        }
}

impl BoardTurn {
    pub(super) fn new(request: &Request, thread: &Thread) -> Option<Self> {
        if !request.project_scoped
            || (request.thread_access == ThreadAccess::Off && !request.shared_boards_only())
        {
            return None;
        }
        let project = request
            .project_path
            .as_deref()
            .unwrap_or_else(|| thread.reply.project_path());
        Path::new(project).is_absolute().then(|| Self {
            project: project.to_owned(),
            access: request.thread_access,
            can_propose: can_propose(
                &request.model,
                request.permission_mode,
                request.thread_access,
            ),
            turn_id: None,
        })
    }
}

impl Live {
    pub(crate) fn board_only_turn(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .filter(|state| state.running.is_some())
            .and_then(|state| state.board_turn.as_ref())
            .is_some_and(|turn| turn.access == ThreadAccess::Off)
    }

    pub(crate) fn check_board_turn(
        &mut self,
        thread: &Thread,
        turn_id: &str,
        writes: bool,
    ) -> Result<(), &'static str> {
        let writable = can_propose(&thread.model.id, self.turn_access(thread), thread.access);
        let turn = self
            .conversations
            .get_mut(&thread.key)
            .filter(|state| state.running.is_some())
            .and_then(|state| state.board_turn.as_mut())
            .ok_or("The calling turn has no project board access.")?;
        if turn.access != thread.access
            || turn.project != thread.reply.project_path()
            || turn.turn_id.as_deref().is_some_and(|id| id != turn_id)
        {
            return Err("The calling turn or its board access changed.");
        }
        if writes && (!turn.can_propose || !writable) {
            return Err("The calling turn is read-only.");
        }
        turn.turn_id.get_or_insert_with(|| turn_id.to_owned());
        Ok(())
    }
}
