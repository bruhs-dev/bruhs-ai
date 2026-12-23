use super::*;
use crate::appearance;
use bruhs_models::num::ToIntSaturating;
use peel::{
    column, document, drawing, label, row, spacer, ButtonBinding, ControlStyle, TextBuffer,
    TextSnapshot,
};

#[derive(Clone, Copy)]
pub(in crate::dock::boards) enum Choice {
    Close,
    Next,
    Reject,
    Accept,
}

pub(in crate::dock::boards) struct Review {
    id: String,
    binding: ButtonBinding,
    description: String,
    details: TextSnapshot,
    before: preview::Preview,
    after: preview::Preview,
    candidate: Arc<BoardDocument>,
}

impl Review {
    fn new(seat: &Seat, proposal: &BoardProposal) -> Result<Self, String> {
        let doc = seat.input.editor.document();
        let candidate = proposal.preview(doc, now()).map_err(|e| e.to_string())?;
        let before = preview::Preview::new(doc, seat.images.clone(), false)?;
        let after = preview::Preview::new(&candidate, seat.images.clone(), false)?;
        let exact = json!({
            "before_metadata": {"title":doc.title,"background":doc.background,"sources":doc.sources,"assets":doc.assets},
            "exact_operations":proposal.operations,
            "description":proposal.description,
        });
        let mut text = TextBuffer::default();
        text.push(&serde_json::to_string_pretty(&exact).map_err(|e| e.to_string())?);
        Ok(Self {
            id: proposal.id.clone(),
            binding: ButtonBinding::default(),
            candidate: Arc::new(candidate),
            description: proposal.description.clone(),
            before,
            after,
            details: text.snapshot().start_at_top(true),
        })
    }

    pub(in crate::dock::boards) fn dialog(&self, boards: &Boards, area: Rect) -> Dialog<Action> {
        let theme = appearance::theme();
        use bruhs_ui::controls::ButtonStyle::Outline;
        let controls = appearance::controls();
        let width = boards
            .seat
            .as_ref()
            .map_or(area.width, |s| s.size.0.min(area.width));
        let top = if area.height >= 470. { 44. } else { 0. };
        let height = area.height - top;
        let w = (width * 0.5).max(1.);
        let next = boards.proposals().nth(1).is_some();
        let extra = if next { 28. } else { 0. };
        let h = ((height - 151. - extra) * 0.58).clamp(22., 320.).floor();
        let chart = |name: &str, key, canvas: &preview::Preview| {
            drawing(key, name, canvas.fitted((w, h)), |_| None).drawing_font(theme.body.font)
        };
        let act = |choice| change(Change::Decide(self.binding.clone(), choice));
        let dismiss = act(Choice::Close);
        let ready = boards.can_accept(&self.id);
        let title = if ready {
            "Review agent edit"
        } else {
            "Review agent edit · Read only"
        };
        let badge = label("board-proposal-title", title)
            .control_style(ControlStyle {
                text: appearance::small_action(),
                centered: true,
                ..Default::default()
            })
            .width(if ready { 141 } else { 218 })
            .height(23)
            .background(theme.selection)
            .corner_radius(5);
        let description =
            label("board-proposal-description", &self.description).control_style(ControlStyle {
                text: theme.body,
                truncate_tail: true,
                ..Default::default()
            });
        let mut nodes = vec![
            row([badge, description])
                .center_items()
                .gap(6)
                .padding_xy(12, 0)
                .height(46),
            row([
                label("board-before-title", "Before"),
                label("board-after-title", "After"),
            ])
            .height(20)
            .gap(0),
            row([
                chart("Before proposed edit", "board-before", &self.before),
                chart("After proposed edit", "board-after", &self.after),
            ])
            .gap(0)
            .height(h.to_u16_saturating()),
            document(
                "board-proposal-details",
                "Description, before metadata and exact operations",
                self.details.clone(),
            )
            .height(
                (height - 151. - extra - h)
                    .clamp(32., 160.)
                    .floor()
                    .to_u16_saturating(),
            ),
        ];
        let option = |key, title, action| {
            controls
                .small_button(key, title, None, action, Outline, theme.window)
                .button_binding(&self.binding)
                .height(28)
                .width(width.to_u16_saturating())
        };
        nodes.push(
            option(
                "board-proposal-accept",
                "Accept exact edit",
                act(Choice::Accept),
            )
            .enabled(ready),
        );
        nodes.push(option(
            "board-proposal-reject",
            "Reject",
            act(Choice::Reject),
        ));
        if next {
            nodes.push(option(
                "board-proposal-next",
                "Next proposal",
                act(Choice::Next),
            ));
        }
        nodes.push(option(
            "board-proposal-close",
            "Close preview",
            dismiss.clone(),
        ));
        nodes.push(spacer());
        Dialog {
            bounds: Rect {
                x: area.x + area.width - width,
                y: area.y + top,
                width,
                height,
            },
            body: column(nodes).gap(0).background(theme.window),
            dismiss,
        }
    }
}

impl Boards {
    fn proposals(&self) -> impl Iterator<Item = &BoardProposal> {
        let current = self.seat.as_ref().map(|s| s.input.editor.document());
        self.agent.records.iter().filter(move |p| {
            current.is_some_and(|doc| {
                doc.id == p.board_id && doc.project_path == p.project_path && doc.agent_read
            })
        })
    }

    pub(in crate::dock::boards) fn show_review_action(&self) -> bool {
        !self.agent.defer_review && self.prompt.is_none() && self.proposals().next().is_some()
    }

    pub(in crate::dock::boards) fn review_button(&self) -> Option<View<Action>> {
        let proposal = self.proposals().next()?;
        let title = format!(
            "Review agent proposal: {}",
            proposal.description.lines().next().unwrap_or_default()
        );
        let width = self.seat.as_ref()?.size.0.to_u16_saturating();
        Some(
            appearance::controls()
                .small_button(
                    "board-review",
                    &title,
                    None,
                    change(Change::Review(proposal.id.clone())),
                    bruhs_ui::controls::ButtonStyle::Outline,
                    appearance::theme().window,
                )
                .accessibility(title)
                .width(width)
                .enabled(!self.busy && !self.editing()),
        )
    }

    fn can_accept(&self, id: &str) -> bool {
        if self.busy || self.fault.is_some() || !self.can_replace() {
            return false;
        }
        let Some(seat) = self.seat.as_ref() else {
            return false;
        };
        let Some(record) = self.agent.proposal(id) else {
            return false;
        };
        let doc = seat.input.editor.document();
        seat.writer.is_some()
            && doc.agent_read
            && doc.id == record.board_id
            && self.project == doc.project_path
            && doc.project_path == record.project_path
            && doc.revision == record.base_revision
    }

    pub(super) fn open_proposal(&mut self, id: &str, cx: &mut Context<Action>) {
        if self.busy || self.editing() || self.blocked {
            return;
        }
        let Some(entry) = self.agent.proposal(id) else {
            return;
        };
        let Some(seat) = self.seat.as_mut() else {
            return;
        };
        let current = seat.input.editor.document();
        if entry.board_id != current.id
            || entry.project_path != current.project_path
            || self.project != current.project_path
        {
            return;
        }
        if entry.validate_for(current).is_err() {
            self.agent.finish(id, ProposalStatus::Stale);
            self.notice = "Stale — request a fresh proposal.".into();
            self.focus(cx);
            return;
        }
        seat.input.cancel();
        seat.drawing = None;
        match Review::new(seat, entry) {
            Ok(review) => {
                self.agent.review = Some(review);
                cx.focus("board-proposal-close");
            }
            Err(error) => {
                self.notice = error;
                self.focus(cx);
            }
        }
    }

    pub(super) fn decide(
        &mut self,
        binding: ButtonBinding,
        choice: Choice,
        cx: &mut Context<Action>,
    ) {
        let Some(review) = self.agent.review.as_ref() else {
            return;
        };
        if review.binding != binding || self.busy {
            return;
        }
        let id = review.id.clone();
        match choice {
            Choice::Close => {}
            Choice::Next => {
                let ids = self.proposals().map(|p| p.id.clone()).collect::<Vec<_>>();
                let Some(i) = ids.iter().position(|k| k == &id) else {
                    return;
                };
                self.agent.review.take();
                self.open_proposal(&ids[(i + 1) % ids.len()], cx);
                return;
            }
            Choice::Reject => {
                self.agent.finish(&id, ProposalStatus::Rejected);
                self.notice = "Proposal rejected.".into();
            }
            Choice::Accept => {
                if !self.can_accept(&id) {
                    return;
                }
                let Some(writer) = self.seat.as_ref().and_then(|s| s.writer.clone()) else {
                    return;
                };
                let Some(storage) = self.storage.clone() else {
                    return;
                };
                let candidate = review.candidate.clone();
                let Some(proposal) = self.agent.proposal(&id) else {
                    return;
                };
                if !self
                    .seat
                    .as_ref()
                    .is_some_and(|s| proposal.validate_for(s.input.editor.document()).is_ok())
                {
                    self.agent.finish(&id, ProposalStatus::Stale);
                    self.agent.review.take();
                    self.notice = "Stale — request a fresh proposal.".into();
                    self.focus(cx);
                    return;
                }
                let proposal = proposal.clone();
                let stamp = candidate.updated_at_ms;
                self.busy = cx.submit("board-agent-save", move || {
                    let result = commit(&proposal, candidate, &*storage, &*writer).map(|()| stamp);
                    change(Change::Saved(proposal.id, result))
                });
                if !self.busy {
                    return;
                }
                self.agent.committing = Some(id);
                self.notice = "Saving reviewed edit…".into();
            }
        }
        self.agent.review.take();
        self.focus(cx);
    }

    pub(super) fn proposal_saved(
        &mut self,
        id: String,
        result: Result<i64, String>,
        visible: bool,
        cx: &mut Context<Action>,
    ) {
        if self.agent.committing.as_deref() != Some(&id) {
            return;
        }
        self.agent.committing = None;
        self.busy = false;
        let Some(entry) = self.agent.proposal(&id) else {
            return;
        };
        let Some(seat) = self.seat.as_mut() else {
            return;
        };
        match result {
            Err(error) => self.notice = error,
            Ok(stamp) => match entry.accept(&mut seat.input.editor, stamp) {
                Ok(()) => {
                    seat.saved = seat.input.editor.document().revision;
                    seat.drawing = None;
                    self.agent.finish(
                        &id,
                        ProposalStatus::Accepted {
                            revision: seat.saved,
                        },
                    );
                    self.notice = "Reviewed edit saved.".into();
                }
                Err(error) => {
                    self.agent.finish(&id, ProposalStatus::Stale);
                    self.notice = error.to_string();
                }
            },
        }
        if visible {
            self.focus(cx);
        }
    }
}

fn commit(
    proposal: &BoardProposal,
    candidate: Arc<BoardDocument>,
    storage: &dyn BoardStorage,
    writer: &dyn BoardSave,
) -> Result<(), String> {
    let doc = storage.agent_board(&proposal.project_path, &proposal.board_id)?;
    let expected = proposal
        .preview(&doc, candidate.updated_at_ms)
        .map_err(|e| e.to_string())?;
    if expected != *candidate {
        return Err(board::BoardError::Conflict.to_string());
    }
    for op in &proposal.operations {
        if let BoardOperation::Source { source } = op {
            if storage.agent_source(&proposal.project_path, &source.path)? != source.sha256 {
                return Err("The proposed source changed. Request a fresh preview.".into());
            }
        }
    }
    writer.save(candidate)
}
