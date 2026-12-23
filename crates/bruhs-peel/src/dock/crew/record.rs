use super::*;

pub(super) enum Request<'a> {
    Item(&'a OutboxItem),
    Run(&'a ReactiveRun),
}

fn line(buffer: &mut TextBuffer, label: &str, text: &str) {
    buffer.push_styled(label, appearance::theme().secondary);
    buffer.push("\n");
    buffer.push(text);
    buffer.push("\n\n");
}

pub(super) fn card(item: &OutboxItem) -> String {
    let mut text = format!("{}\n{}", item.title, item.message);
    if let Some(a) = &item.approval {
        text.push_str(&format!("\n{}\n{}", a.tool, a.summary));
        if let Some(detail) = &a.detail {
            text.push_str(&format!("\n{detail}"));
        }
        if let Some(status) = approval_outcome(item) {
            text.push_str(&format!("\n{status}"));
        }
    }
    text
}

impl Crew {
    pub(super) fn requests(&self) -> Vec<Request<'_>> {
        let Some(b) = self.bruh() else {
            return Vec::new();
        };
        self.snapshot
            .outbox
            .iter()
            .filter(|o| {
                o.agent_id == b.agent_id
                    && o.resolved_at.is_none()
                    && o.approval
                        .as_ref()
                        .is_none_or(|a| a.state == ApprovalState::Waiting)
            })
            .map(Request::Item)
            .chain(
                self.snapshot
                    .runs
                    .iter()
                    .filter(|r| r.agent_id == b.agent_id && r.status == RunStatus::AwaitingReview)
                    .map(Request::Run),
            )
            .collect()
    }
    pub(super) fn request(&self) -> Option<Request<'_>> {
        if self.tab != Tab::Requests {
            return None;
        }
        self.requests().into_iter().nth(self.index)
    }
    pub(super) fn question(&self) -> Option<&str> {
        let Request::Item(item) = self.request()? else {
            return None;
        };
        (item.approval.is_none() && item.kind == OutboxKind::Ask).then_some(&item.id)
    }
    pub(super) fn proposals(&self) -> Vec<imports::PendingMemory<'_>> {
        self.bruh().map_or_else(Vec::new, |b| {
            imports::pending_memory_proposals(&self.snapshot, &b.agent_id)
        })
    }
    pub(super) fn count(&self) -> usize {
        match self.tab {
            #[cfg(target_os = "macos")]
            Tab::Computer => 0,
            Tab::Chat | Tab::Access | Tab::Routines => 0,
            Tab::Memory => self.proposals().len(),
            Tab::Requests => self.requests().len(),
        }
    }
    pub(super) fn render_record(&mut self) {
        self.detail = if let Some(agent) = self.agent() {
            Some(self.bruh_record(agent))
        } else {
            self.room().map(|room| self.room_record(room))
        };
    }
    fn bruh_record(&self, a: &ReactiveAgent) -> TextSnapshot {
        let mut buffer = TextBuffer::default();
        match self.tab {
            #[cfg(target_os = "macos")]
            Tab::Computer => {}
            Tab::Routines => {}
            Tab::Access => {
                buffer.push(&self.permission_text(a));
            }
            Tab::Memory => {
                if let Some(p) = self.proposals().get(self.index) {
                    if imports::memory_proposal_drops(&a.memory, p.memory) {
                        line(&mut buffer, "Memory changed", imports::MEMORY_CHANGED)
                    }
                    line(&mut buffer, imports::PROPOSED_MEMORY, p.memory);
                    line(&mut buffer, "Before approving", imports::PROPOSED_HINT);
                }
                line(
                    &mut buffer,
                    "Current memory",
                    if a.memory.is_empty() {
                        "No saved memory yet."
                    } else {
                        &a.memory
                    },
                );
                line(&mut buffer, "Instructions", &a.instructions);
                line(&mut buffer, "Model", &a.model);
                line(
                    &mut buffer,
                    "Project",
                    if a.project_path.is_empty() {
                        "No project"
                    } else {
                        &a.project_path
                    },
                );
            }
            Tab::Requests => match self.request() {
                Some(Request::Run(r)) => line(&mut buffer, "Waiting for review", &r.prompt),
                Some(Request::Item(item)) => line(&mut buffer, &a.name, &card(item)),
                None => buffer.push("No open requests."),
            },
            Tab::Chat => {
                let lines = transcript(&a.id, &self.runs, &self.snapshot.outbox);
                if lines.is_empty() && cfg!(target_os = "macos") {
                    buffer.push_styled("Nothing here yet. Say hi.", appearance::theme().secondary);
                } else if lines.is_empty() {
                    line(
                        &mut buffer,
                        &a.name,
                        "Send a message to start a conversation.",
                    )
                }
                for item in lines {
                    match item {
                        TranscriptItem::Owner {
                            text,
                            caption,
                            pending,
                            ..
                        } => line(
                            &mut buffer,
                            caption.as_deref().unwrap_or(if pending {
                                "You · Pending"
                            } else {
                                "You"
                            }),
                            &text,
                        ),
                        TranscriptItem::Bruh {
                            text,
                            trigger,
                            failed,
                            ..
                        } => {
                            let name = if failed {
                                format!("{} · Failed", a.name)
                            } else if let Some(label) = trigger {
                                format!("{} · {label}", a.name)
                            } else {
                                a.name.clone()
                            };
                            line(&mut buffer, &name, &text);
                        }
                        TranscriptItem::Review { prompt, .. } => {
                            line(&mut buffer, "Waiting for review · Open Requests", &prompt)
                        }
                        TranscriptItem::Card { item } => line(&mut buffer, &a.name, &card(&item)),
                    }
                }
            }
        }
        buffer.snapshot().start_at_top(self.tab != Tab::Chat)
    }
    fn room_record(&self, room: &Room) -> TextSnapshot {
        let mut buffer = TextBuffer::default();
        let name = |id: &str| author_name(id, &self.snapshot.bruhs);
        line(
            &mut buffer,
            ROOM_MEMBERS,
            &members_line(room, &self.snapshot.bruhs),
        );
        if let Some(id) = &room.lead {
            line(&mut buffer, ROOM_LEAD, &name(id));
        }
        let lines = room_lines(
            &self.messages,
            &self.snapshot.runs,
            &self.snapshot.outbox,
            &room.id,
        );
        if lines.is_empty() {
            buffer.push(EMPTY_ROOM)
        }
        for item in lines {
            match item {
                RoomLine::Owner { text, .. } => line(&mut buffer, "You", &text),
                RoomLine::Bruh {
                    agent_id,
                    text,
                    failed,
                    ..
                } => {
                    let mut who = name(&agent_id);
                    if failed {
                        who.push_str(" · Failed")
                    }
                    line(&mut buffer, &who, &text);
                }
                RoomLine::System { text, .. } => line(&mut buffer, "Room", &text),
                RoomLine::Card { agent_id, item, .. } => line(
                    &mut buffer,
                    &format!("{} · Open this bruh’s requests", name(&agent_id)),
                    &card(&item),
                ),
                RoomLine::Asked {
                    agent_id, summary, ..
                } => line(&mut buffer, &name(&agent_id), &summary),
                RoomLine::Working { agent_id, .. } => {
                    line(&mut buffer, &name(&agent_id), "Working…")
                }
            }
        }
        buffer.snapshot()
    }
}
