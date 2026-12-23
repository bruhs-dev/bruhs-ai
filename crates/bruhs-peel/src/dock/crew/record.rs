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

fn owner(buffer: &mut TextBuffer, name: &str, text: &str) {
    if cfg!(target_os = "macos") {
        prose::owner(buffer, name, text)
    } else {
        line(buffer, name, text)
    }
}
fn answer(buffer: &mut TextBuffer, name: &str, text: &str, failed: bool) {
    if cfg!(target_os = "macos") {
        prose::answer(buffer, name, text, failed)
    } else {
        line(buffer, name, text)
    }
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

fn chat_card(
    buffer: &mut TextBuffer,
    links: &mut Vec<peel::TextAction<Action>>,
    item: &OutboxItem,
    rev: u64,
) {
    let theme = appearance::theme();
    let padding = 12;
    buffer.set_paragraph(Some(peel::Paragraph {
        inset: padding,
        end_inset: padding,
        line_height: 21,
        decoration: Some(peel::TextDecoration::Background {
            color: theme.surface,
            radius: 7,
            padding_x: padding,
            padding_y: 10,
            border: Some(appearance::card_ring(theme.surface)),
        }),
        ..Default::default()
    }));
    if item.approval.is_some() {
        buffer.push_styled(&card(item), theme.body);
    } else {
        buffer.push_styled(&item.title, theme.body);
        if !item.message.is_empty() {
            buffer.push_styled("\n", theme.body);
            buffer.push_styled(&item.message, theme.secondary);
        }
    }
    if item.resolved_at.is_some() && item.approval.is_none() {
        buffer.push_styled("\n", theme.body);
        let answer = item
            .answer
            .as_ref()
            .map_or_else(|| "Dismissed".to_owned(), |a| format!("You answered: {a}"));
        buffer.push_styled(&answer, theme.secondary);
    }
    if item.is_open_question()
        && item
            .approval
            .as_ref()
            .is_none_or(|a| a.state == ApprovalState::Waiting)
    {
        let (label, verb) = if item.approval.is_some() {
            ("Review", "Review")
        } else {
            ("Reply", "Reply to")
        };
        buffer.push_styled("\n", theme.body);
        let start = buffer.snapshot().utf16_len();
        buffer.push_styled(
            label,
            peel::TextStyle {
                underline: true,
                ..theme.body
            },
        );
        let end = buffer.snapshot().utf16_len();
        links.push(peel::TextAction::new(
            start..end,
            format!("{verb} {}", item.title),
            edit(Edit::Request(rev, item.id.clone())),
        ));
    }
    buffer.push_styled("\n", theme.body);
    buffer.set_paragraph(None);
    buffer.push("\n\n");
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
        let mut links = Vec::new();
        let mut inline = Vec::new();
        self.detail = if let Some(agent) = self.agent() {
            Some(self.bruh_record(agent, &mut links, &mut inline))
        } else {
            self.room().map(|room| self.room_record(room))
        };
        if cfg!(target_os = "macos") && self.tab == Tab::Chat {
            if let Some(text) = &self.detail {
                crate::panel::append_links(text, &mut links, |url| {
                    edit(Edit::Link(prose::Link::Open(url)))
                });
            }
        }
        self.links = links.into();
        self.inline = inline;
    }
    fn bruh_record(
        &self,
        a: &ReactiveAgent,
        links: &mut Vec<peel::TextAction<Action>>,
        inline: &mut Vec<OutboxItem>,
    ) -> TextSnapshot {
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
                let mut lines = transcript(&a.id, &self.runs, &self.snapshot.outbox);
                if lines.is_empty() && cfg!(target_os = "macos") {
                    buffer.push_styled("Nothing here yet. Say hi.", appearance::theme().secondary);
                } else if lines.is_empty() {
                    line(
                        &mut buffer,
                        &a.name,
                        "Send a message to start a conversation.",
                    )
                }
                if cfg!(target_os = "macos") {
                    *inline = replies::trailing(&mut lines);
                }
                for item in lines {
                    match item {
                        TranscriptItem::Owner {
                            text,
                            caption,
                            pending,
                            ..
                        } => {
                            let label = caption.as_deref().unwrap_or(if pending {
                                "You · Pending"
                            } else {
                                "You"
                            });
                            owner(&mut buffer, label, &text);
                        }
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
                            answer(&mut buffer, &name, &text, failed);
                        }
                        TranscriptItem::Review { prompt, .. } => {
                            line(&mut buffer, "Waiting for review · Open Requests", &prompt)
                        }
                        TranscriptItem::Card { item } if cfg!(target_os = "macos") => {
                            chat_card(&mut buffer, links, &item, self.rev);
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
                RoomLine::Owner { text, .. } => owner(&mut buffer, "You", &text),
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
                    answer(&mut buffer, &who, &text, failed);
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
