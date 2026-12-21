use super::*;
use crate::chat::ThreadCall;
use board::{BoardOperation, BoardProposal, BoardRequest, BoardRequester, ProposalStatus};
use bruhs_models::thread_link::{ThreadAccess, ThreadOperation, ThreadReply};
use serde_json::json;
use std::collections::VecDeque;

mod review;
#[cfg(test)]
mod tests;
use review::{Choice, Review};

const REQUEST: Key = "board-agent-request";
const MAX_PENDING: usize = 32;
const MAX_DECISIONS: usize = 128;
const MISSING: &str = "The board is unavailable or private in the calling project.";
const WRONG_TURN: &str = "This proposal does not belong to this thread and turn.";

#[derive(Clone)]
pub(super) enum Change {
    Ready(u64, Result<Arc<Answer>, String>),
    Review(String),
    Decide(peel::ButtonBinding, Choice),
    Saved(String, Result<i64, String>),
}

fn change(event: Change) -> Action {
    edit(Command::Agent(event))
}

#[derive(Default)]
pub(super) struct State {
    pending: Option<Pending>,
    records: Vec<BoardProposal>,
    decisions: VecDeque<Decision>,
    committing: Option<String>,
    pub(super) review: Option<Review>,
    pub(super) defer_review: bool,
}

struct Pending {
    ticket: u64,
    key: u64,
    scope: Scope,
    call: ThreadCall,
}

#[derive(PartialEq, Eq, Clone)]
struct Scope {
    requester: BoardRequester,
    project: String,
    generation: u64,
    access: ThreadAccess,
}

struct Decision {
    id: String,
    board_id: String,
    project: String,
    requester: BoardRequester,
    status: ProposalStatus,
}

#[derive(Clone)]
pub(super) enum Answer {
    Catalog(Vec<BoardSummary>),
    Board(Arc<BoardDocument>, ThreadReply),
    Proposal(Arc<BoardDocument>, Box<BoardProposal>),
    Status(Arc<BoardDocument>, String),
}

impl State {
    fn proposal(&self, id: &str) -> Option<&BoardProposal> {
        self.records.iter().find(|p| p.id == id)
    }

    fn finish(&mut self, id: &str, status: ProposalStatus) {
        let Some(index) = self.records.iter().position(|p| p.id == id) else {
            return;
        };
        let proposal = self.records.remove(index);
        if self.decisions.len() >= MAX_DECISIONS {
            self.decisions.pop_front();
        }
        self.decisions.push_back(Decision {
            id: proposal.id,
            board_id: proposal.board_id,
            project: proposal.project_path,
            requester: proposal.requester,
            status,
        });
    }

    fn status_record(&self, id: &str, scope: &Scope) -> Result<(&str, ProposalStatus), String> {
        let matches = |requester: &BoardRequester, project: &str| {
            requester == &scope.requester && project == scope.project
        };
        if let Some(proposal) = self.proposal(id) {
            if matches(&proposal.requester, &proposal.project_path) {
                return Ok((&proposal.board_id, ProposalStatus::Pending));
            }
        }
        self.decisions
            .iter()
            .find(|entry| entry.id == id && matches(&entry.requester, &entry.project))
            .map(|entry| (entry.board_id.as_str(), entry.status.clone()))
            .ok_or_else(|| WRONG_TURN.into())
    }

    fn status_board(
        &self,
        request: &BoardRequest,
        scope: &Scope,
    ) -> Result<Option<String>, String> {
        if let BoardRequest::Status { proposal_id } = request {
            return Ok(Some(self.status_record(proposal_id, scope)?.0.to_owned()));
        }
        Ok(None)
    }
}

fn prepare(
    storage: &dyn BoardStorage,
    request: BoardRequest,
    scope: &Scope,
    status_board: Option<String>,
) -> Result<Answer, String> {
    let project = &scope.project;
    let id = match &request {
        BoardRequest::List => {
            let items = storage
                .list(project)
                .map_err(|_| "The board index is unavailable.")?;
            return Ok(Answer::Catalog(
                items
                    .into_iter()
                    .filter(|b| b.agent_read && b.project_path == *project)
                    .take(100)
                    .collect(),
            ));
        }
        BoardRequest::Read { board_id, .. } | BoardRequest::Propose { board_id, .. } => {
            board_id.as_str()
        }
        BoardRequest::Status { .. } => status_board.as_deref().ok_or(WRONG_TURN)?,
    };
    let doc = Arc::new(storage.agent_board(project, id).map_err(|_| MISSING)?);
    if doc.id != id || board::shared_board(&doc, project).is_err() || doc.validate().is_err() {
        return Err(MISSING.into());
    }
    match request {
        BoardRequest::List => unreachable!(),
        BoardRequest::Read { cursor, limit, .. } => {
            let page =
                board::board_page(&doc, cursor.as_deref(), limit).map_err(|e| e.to_string())?;
            Ok(Answer::Board(doc, board::board_tool_reply(page)))
        }
        BoardRequest::Status { proposal_id } => Ok(Answer::Status(doc, proposal_id)),
        BoardRequest::Propose {
            base_revision,
            description,
            edits_json,
            ..
        } => {
            if doc.revision != base_revision {
                return Err(board::BoardError::Conflict.to_string());
            }
            let mut operations =
                board::proposal_operations(&doc, &edits_json, now()).map_err(|e| e.to_string())?;
            for op in &mut operations {
                match op {
                    BoardOperation::Source { source } => {
                        board::validate_relative_path(&source.path).map_err(|e| e.to_string())?;
                        source.sha256 = storage.agent_source(project, &source.path)?;
                        source.stale = false;
                    }
                    BoardOperation::Asset { asset } if doc.assets.get(&asset.id) != Some(asset) => {
                        return Err("Only the owner can import images.".into());
                    }
                    _ => {}
                }
            }
            let proposal =
                BoardProposal::new(&doc, scope.requester.clone(), description, operations)
                    .map_err(|e| e.to_string())?;
            Ok(Answer::Proposal(doc, Box::new(proposal)))
        }
    }
}

impl Sidebar {
    fn board_scope(&self, key: u64, call: &ThreadCall) -> Result<Scope, String> {
        let ThreadOperation::Whiteboard { turn_id, request } = &call.operation else {
            return Err("Invalid board request.".into());
        };
        request.validate()?;
        board::validate_id(turn_id).map_err(|e| e.to_string())?;
        let thread_id = self
            .ids
            .get(usize::try_from(key).map_err(|_| WRONG_TURN)?)
            .ok_or(WRONG_TURN)?;
        let thread = self.threads.get(thread_id).ok_or(WRONG_TURN)?;
        let live = self.live.as_ref().ok_or(WRONG_TURN)?;
        if thread.key != key || !live.working(key) || thread.access == ThreadAccess::Off {
            return Err("The calling thread is no longer available.".into());
        }
        use bruhs_models::agent::{AgentProvider, PermissionMode};
        let writable = match live.turn_access(thread) {
            PermissionMode::Plan => false,
            PermissionMode::Default => matches!(
                AgentProvider::for_model(&thread.model.id),
                AgentProvider::Claude | AgentProvider::Acp
            ),
            PermissionMode::AcceptEdits | PermissionMode::BypassPermissions => true,
        };
        if request.writes() && (thread.access != ThreadAccess::Message || !writable) {
            return Err("The calling turn is read-only.".into());
        }
        let path = thread.reply.project_path();
        if thread.project.is_none()
            || live.missing_project(thread)
            || !std::path::Path::new(path).is_absolute()
        {
            return Err("Attach a project folder before using whiteboard agent tools.".into());
        }
        Ok(Scope {
            requester: BoardRequester {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
            },
            generation: live.generation(key),
            project: path.into(),
            access: thread.access,
        })
    }

    pub(crate) fn revoke_board_call(&mut self, key: u64) {
        if let Some(active) = self.dock.boards.agent.pending.take_if(|p| p.key == key) {
            (active.call.answer)(ThreadReply::refused("Thread messaging was disabled."));
        }
    }

    pub(crate) fn answer_board_request(
        &mut self,
        key: u64,
        call: ThreadCall,
        cx: &mut Context<Action>,
    ) {
        if let Err(message) = self.submit_board_call(key, &call, cx) {
            (call.answer)(ThreadReply::refused(message));
        }
    }

    fn submit_board_call(
        &mut self,
        key: u64,
        call: &ThreadCall,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        let scope = self.board_scope(key, call)?;
        let ThreadOperation::Whiteboard { request, .. } = &call.operation else {
            return Err("Invalid board request.".into());
        };
        let boards = &mut self.dock.boards;
        let state = &mut boards.agent;
        if state.pending.is_some() {
            return Err("Another board request is in progress.".into());
        }
        if request.writes() && state.records.len() >= MAX_PENDING {
            return Err("Review the pending proposals first.".into());
        }
        let storage = boards.storage.clone().ok_or(MISSING)?;
        let target = state.status_board(request, &scope)?;
        let request = request.clone();
        let caller = scope.clone();
        boards.next += 1;
        let ticket = boards.next;
        if !cx.submit(REQUEST, move || {
            change(Change::Ready(
                ticket,
                prepare(&*storage, request, &caller, target).map(Arc::new),
            ))
        }) {
            return Err("Board tools are busy.".into());
        }
        state.pending = Some(Pending {
            ticket,
            key,
            scope,
            call: call.clone(),
        });
        Ok(())
    }

    pub(super) fn board_agent_event(
        &mut self,
        event: Change,
        visible: bool,
        cx: &mut Context<Action>,
    ) {
        match event {
            Change::Ready(ticket, outcome) => {
                let Some(active) = self
                    .dock
                    .boards
                    .agent
                    .pending
                    .take_if(|p| p.ticket == ticket)
                else {
                    return;
                };
                let result = self
                    .board_scope(active.key, &active.call)
                    .and_then(|scope| {
                        if scope != active.scope {
                            return Err(WRONG_TURN.into());
                        }
                        self.dock
                            .boards
                            .reply(&scope, Arc::unwrap_or_clone(outcome?), cx)
                    });
                (active.call.answer)(result.unwrap_or_else(ThreadReply::refused));
            }
            Change::Review(id) if visible => self.dock.boards.open_proposal(&id, cx),
            Change::Decide(binding, choice) if visible => {
                self.dock.boards.decide(binding, choice, cx)
            }
            Change::Saved(id, result) => self.dock.boards.proposal_saved(id, result, visible, cx),
            _ => {}
        }
    }
}

impl Boards {
    fn reply(
        &mut self,
        scope: &Scope,
        answer: Answer,
        cx: &mut Context<Action>,
    ) -> Result<ThreadReply, String> {
        let current = self.seat.as_ref().map(|s| s.input.editor.document());
        if let Answer::Board(doc, _) | Answer::Proposal(doc, _) | Answer::Status(doc, _) = &answer {
            if current.is_some_and(|active| active.id == doc.id && active != doc.as_ref()) {
                return Err(board::BoardError::Conflict.to_string());
            }
        }
        match answer {
            Answer::Catalog(mut rows) => {
                rows.retain(|row| {
                    current.is_none_or(|active| {
                        active.id != row.id
                            || (active.agent_read
                                && active.project_path == scope.project
                                && active.summary() == *row)
                    })
                });
                Ok(board::board_tool_reply(
                    json!({"boards":rows,"store":"native profile"}),
                ))
            }
            Answer::Board(_, reply) => Ok(reply),
            Answer::Status(_, id) => {
                let (_, status) = self.agent.status_record(&id, scope)?;
                Ok(board::board_tool_reply(
                    json!({"proposal_id":id,"status":status}),
                ))
            }
            Answer::Proposal(_, proposal) => {
                let reply = board::board_tool_reply(
                    json!({"proposal_id":proposal.id,"board_id":proposal.board_id,
                "status":"pending", "applied":false,"owner_action":"Open Whiteboards and review the before/after preview. Only the owner can accept or reject."}),
                );
                if reply.ok {
                    if self.project == scope.project && self.fault.is_none() {
                        self.notice =
                            "An agent proposal is ready. Open its board to review the exact edit."
                                .into();
                    }
                    self.agent.records.push(*proposal);
                    cx.announce("Whiteboard proposal ready for review");
                }
                Ok(reply)
            }
        }
    }
}
