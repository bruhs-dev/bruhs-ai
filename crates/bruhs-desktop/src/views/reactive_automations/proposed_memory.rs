//! The **Proposed memory** card on a bruh's Memory tab (D12), the desktop
//! half of the web's `crew/proposed_memory.rs`: every pending `SetMemory`
//! for the bruh, newest first, with its full text, a warning when
//! approving would undo a later change, and Approve or Decline through the
//! owner-approval path, never around it.
//!
//! It also holds what imported memory needs from the crew while it waits:
//! the proposal a bruh made from a persona sends once it exists (D11), and
//! Move in's By prompt proposals (D13).

use super::*;
use bruhs_models::imports::{
    memory_proposal_drops, pending_memory_proposals, propose_memory, ImportPrefill, APPROVE_MEMORY,
    DECLINE, MEMORY_CHANGED, PROPOSED_HINT, PROPOSED_MEMORY,
};
use bruhs_ui::scroll::ScrollableElement as _;
use std::cell::{OnceCell, RefCell};

/// Web `max-h-64`: a long proposal scrolls inside its card.
const TEXT_MAX_HEIGHT_PX: f32 = 256.0;
/// Web `bg-longan-950/60` behind the text and `inset-ring-longan-700/50`
/// around the card.
const TEXT_FILL_OPACITY: f32 = 0.6;
const CARD_RING_OPACITY: f32 = 0.5;
/// Web `aria-disabled:opacity-50`: a decision waits, keeping its focus.
const WAITING_OPACITY: f32 = 0.5;

/// Imported memory's state on the crew.
#[derive(Default)]
pub(super) struct ImportCrew {
    /// The bruh a persona's Create asked for, and its prefill: its memory
    /// is proposed once the bruh exists, even after the dialog closed.
    pub(super) follow_up: Option<(String, ImportPrefill)>,
    /// The card's region: focus lands here when no card is left.
    root: OnceCell<FocusHandle>,
    /// Each card's Approve, by proposal id: focus moves to the next one
    /// after a decision.
    approve: RefCell<HashMap<String, FocusHandle>>,
    /// The proposal just decided, with its bruh, until the service answers.
    deciding: Option<(String, String)>,
}

/// A test selector for one line of the card's shared copy.
fn copy(text: &str) -> String {
    format!("desktop-proposed-copy:{text}")
}

/// One pending proposal as the card shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Card {
    pub(super) id: String,
    pub(super) memory: String,
    /// Approving would replace a change made after it was proposed.
    pub(super) stale: bool,
}

/// The bruh's pending memory proposals, newest first. Staleness is read
/// from the memory as it is now, on every draw, so a card already on
/// screen warns as soon as the memory changes under it.
pub(super) fn cards(snapshot: &ReactiveSnapshot, agent_id: &str) -> Vec<Card> {
    let current = snapshot
        .agents
        .iter()
        .find(|agent| agent.id == agent_id)
        .map_or("", |agent| agent.memory.as_str());
    pending_memory_proposals(snapshot, agent_id)
        .into_iter()
        .map(|pending| Card {
            id: pending.proposal_id.to_string(),
            memory: pending.memory.to_string(),
            stale: memory_proposal_drops(current, pending.memory),
        })
        .collect()
}

impl ReactiveAutomations {
    /// The card, above the bruh's agent memory. `None` until the crew has
    /// loaded; an empty region while nothing waits, so focus has somewhere
    /// to go after the last decision.
    pub(crate) fn render_proposed_memory(
        &self,
        agent_id: &str,
        cx: &Context<'_, Self>,
    ) -> Option<Div> {
        let snapshot = self.snapshot.as_ref()?;
        let list = cards(snapshot, agent_id);
        let imports = &self.crew.imports;
        let root = imports.root.get_or_init(|| cx.focus_handle()).clone();
        let approve: Vec<FocusHandle> = {
            let mut handles = imports.approve.borrow_mut();
            handles.retain(|id, _| list.iter().any(|card| card.id == *id));
            list.iter()
                .map(|card| {
                    handles
                        .entry(card.id.clone())
                        .or_insert_with(|| cx.focus_handle().tab_stop(true))
                        .clone()
                })
                .collect()
        };
        let locked = self.busy || imports.deciding.is_some();
        let section = (!list.is_empty()).then(|| {
            div()
                .debug_selector(|| "desktop-proposed-memory".to_string())
                .mb_4()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading(PROPOSED_MEMORY).debug_selector(|| copy(PROPOSED_MEMORY)))
                .child(muted(PROPOSED_HINT).debug_selector(|| copy(PROPOSED_HINT)))
                .children(list.into_iter().zip(approve).enumerate().map(
                    |(index, (card, approve))| {
                        self.render_proposal_card(agent_id, index, card, &approve, locked, cx)
                    },
                ))
        });
        Some(
            div()
                .id("desktop-proposed-root")
                .debug_selector(|| "desktop-proposed-root".to_string())
                .track_focus(&root)
                .role(Role::Region)
                .aria_label(PROPOSED_MEMORY)
                .min_w_0()
                .w_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(gpui::transparent_black())
                .focus_visible(|el| el.border_color(theme::persimmon_400()))
                .children(section),
        )
        .map(|root| div().w_full().min_w_0().child(root))
    }

    fn render_proposal_card(
        &self,
        agent_id: &str,
        index: usize,
        card: Card,
        approve: &FocusHandle,
        locked: bool,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let key = card.id.clone();
        let button = |name: &'static str, label: &'static str, yes: bool| {
            let (agent, id) = (agent_id.to_string(), card.id.clone());
            let el = web_button(
                SharedString::from(format!("desktop-proposed-{name}-{}", card.id)),
                WebButtonVariant::Outline,
                WebButtonSize::Small,
                ButtonState::Enabled,
            )
            .debug_selector({
                let key = key.clone();
                move || format!("desktop-proposed-{name}-{key}")
            })
            .aria_label(label)
            .min_h(px(theme::CONTROL_PX))
            .px_3()
            .border_color(theme::longan_700())
            .text_color(theme::rambutan_200())
            .focus_visible(|el| el.border_color(theme::persimmon_400()))
            .when(locked, |el| {
                el.opacity(WAITING_OPACITY).cursor_not_allowed()
            })
            .child(div().debug_selector(move || copy(label)).child(label));
            bruhs_ui::press::on_press_view(el, cx, move |this, _window, cx| {
                this.decide_memory(&agent, &id, yes, cx);
            })
        };
        let text_id = SharedString::from(format!("desktop-proposed-text-{}", card.id));
        div()
            .id(("desktop-proposed-card", index))
            .debug_selector({
                let key = key.clone();
                move || format!("desktop-proposed-card-{key}")
            })
            .role(Role::Article)
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(8.0))
            .bg(theme::longan_900())
            .border_1()
            .border_color(theme::longan_700().opacity(CARD_RING_OPACITY))
            .when(card.stale, |el| {
                el.child(
                    div()
                        .debug_selector({
                            let key = key.clone();
                            move || format!("desktop-proposed-stale-{key}")
                        })
                        .text_size(px(12.0))
                        .line_height(relative(1.5))
                        .text_color(theme::durian_300())
                        .child(
                            div()
                                .debug_selector(|| copy(MEMORY_CHANGED))
                                .child(MEMORY_CHANGED),
                        ),
                )
            })
            .child(
                div()
                    .id(text_id.clone())
                    .debug_selector({
                        let memory = card.memory.clone();
                        move || format!("desktop-proposed-text:{memory}")
                    })
                    .role(Role::Region)
                    .aria_label(PROPOSED_MEMORY)
                    .tab_index(0)
                    .w_full()
                    .min_w_0()
                    .max_h(px(TEXT_MAX_HEIGHT_PX))
                    .p_2()
                    .rounded(px(6.0))
                    .bg(theme::longan_950().opacity(TEXT_FILL_OPACITY))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(|el| el.border_color(theme::persimmon_400()))
                    .child(updates::selectable_text(
                        SharedString::from(format!("{text_id}-body")),
                        &card.memory,
                    ))
                    .overflow_y_scrollbar(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button("approve", APPROVE_MEMORY, true).track_focus(approve))
                    .child(button("decline", DECLINE, false)),
            )
    }

    /// Approve or Decline proposal `id`, through the owner-approval path.
    /// Focus moves to the next card's Approve, or to the region when none
    /// is left, so it never stays on a card that is going.
    fn decide_memory(
        &mut self,
        agent_id: &str,
        id: &str,
        approve: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if self.busy || self.crew.imports.deciding.is_some() {
            return;
        }
        self.crew.imports.deciding = Some((agent_id.to_string(), id.to_string()));
        self.send_in(
            ReactiveCommand::DecideProposal {
                id: id.to_string(),
                approve,
            },
            Scope::Agent(agent_id.to_string()),
            cx,
        );
        cx.notify();
    }

    /// Once the service has answered a decision: the card it decided has
    /// gone, so focus moves to the next card's Approve, or to the region
    /// when none is left; a refusal leaves the card, and focus, where they
    /// are, ready to be pressed again (M3). Runs before each draw.
    pub(super) fn settle_memory_decision(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((agent_id, id)) = self.crew.imports.deciding.clone() else {
            return;
        };
        if self.crew_waiting() {
            return;
        }
        let left = self
            .snapshot
            .as_ref()
            .map(|snapshot| cards(snapshot, &agent_id))
            .unwrap_or_default();
        let still_here = left.iter().any(|card| card.id == id);
        if still_here && self.bruh_refusal(&agent_id).is_none() {
            // Accepted, and the snapshot without the card is on its way.
            return;
        }
        self.crew.imports.deciding = None;
        // A refusal, or the owner has moved to another page meanwhile.
        if still_here || self.bruh_page_agent() != Some(agent_id.as_str()) {
            return;
        }
        let next = {
            let handles = self.crew.imports.approve.borrow();
            left.iter().find_map(|card| handles.get(&card.id).cloned())
        };
        if let Some(target) = next.or_else(|| self.crew.imports.root.get().cloned()) {
            cx.defer_in(window, move |_this, window, cx| target.focus(window, cx));
        }
    }

    /// Every bruh, by id and name, for By prompt's **For bruh**; `None`
    /// until the crew has loaded, so "Make a bruh first." never flashes.
    pub(crate) fn move_in_bruhs(&self) -> Option<Vec<(String, String)>> {
        self.crew.protocol.map(|_| {
            self.crew
                .bruhs
                .iter()
                .map(|bruh| (bruh.agent_id.clone(), bruh.name.clone()))
                .collect()
        })
    }

    /// The bruh's memory as the service last reported it.
    pub(crate) fn bruh_memory(&self, agent_id: &str) -> String {
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.agents.iter().find(|agent| agent.id == agent_id))
            .map(|agent| agent.memory.clone())
            .unwrap_or_default()
    }

    /// Propose `memory` as the bruh's memory. It waits behind any command
    /// already on its way; a refusal shows on the bruh's own error line.
    pub(crate) fn propose_bruh_memory(
        &mut self,
        agent_id: &str,
        memory: String,
        cx: &mut Context<'_, Self>,
    ) {
        self.send_all(
            vec![propose_memory(agent_id.to_string(), memory)],
            Scope::Agent(agent_id.to_string()),
            cx,
        );
        cx.notify();
    }

    /// A command is on its way or waiting: a proposal hasn't answered yet.
    pub(crate) fn crew_waiting(&self) -> bool {
        self.busy || !self.queued.is_empty()
    }

    /// Why the service last refused a command for this bruh, if it did.
    pub(crate) fn bruh_refusal(&self, agent_id: &str) -> Option<String> {
        self.scoped_error
            .as_ref()
            .filter(|(scope, _)| *scope == Scope::Agent(agent_id.to_string()))
            .map(|(_, message)| message.clone())
    }

    /// Remember that the bruh asked for as `agent_id` came from `prefill`.
    pub(super) fn expect_import_follow_up(&mut self, agent_id: String, prefill: ImportPrefill) {
        self.crew.imports.follow_up = Some((agent_id, prefill));
    }

    /// Bruh `agent_id` exists: send its imported memory as a proposal,
    /// once, when one waits for it. `send_all` waits behind a busy queue
    /// instead of dropping the proposal (F28).
    pub(super) fn send_import_follow_up(&mut self, agent_id: &str, cx: &mut Context<'_, Self>) {
        let waited = self
            .crew
            .imports
            .follow_up
            .as_ref()
            .is_some_and(|(id, _)| id == agent_id);
        if !waited {
            return;
        }
        let Some((_, prefill)) = self.crew.imports.follow_up.take() else {
            return;
        };
        if let Some(command) = bruhs_models::imports::after_created(&prefill, agent_id) {
            self.send_all(vec![command], Scope::Agent(agent_id.to_string()), cx);
        }
    }

    /// The create the follow-up waited for was refused: nothing follows.
    pub(super) fn drop_import_follow_up(&mut self) {
        self.crew.imports.follow_up = None;
    }

    /// `BRUHS_DESKTOP_SMOKE_SCENE`: a crew of one bruh, Pinch, whose
    /// memory has a pending proposal (with `stale`, written over since),
    /// and no server reads over it. Returns its id.
    #[cfg(debug_assertions)]
    pub(crate) fn smoke_memory_fixture(
        &mut self,
        stale: bool,
        cx: &mut Context<'_, Self>,
    ) -> String {
        use bruhs_models::crew::{BruhAccess, BruhLook, BruhState, BruhStatus, CREW_PROTOCOL};
        let id = "smoke-pinch".to_string();
        let proposed = "## OpenClaw: USER.md\n\nLikes short answers.\nWorks on Bruhs & friends.\n\n## Claude.ai export\n\nPrefers mornings for deep work.";
        let snapshot = ReactiveSnapshot {
            protocol: CREW_PROTOCOL,
            agents: vec![ReactiveAgent {
                id: id.clone(),
                name: "Pinch".into(),
                instructions: "## SOUL.md\n\nBe kind and brief.".into(),
                memory: if stale {
                    "Written after the proposal.".into()
                } else {
                    String::new()
                },
                model: bruhs_models::agent::DEFAULT_AGENT_MODEL.into(),
                project_path: String::new(),
                enabled: true,
            }],
            bruhs: vec![BruhState {
                agent_id: id.clone(),
                name: "Pinch".into(),
                look: BruhLook::default(),
                access: BruhAccess::default(),
                effort: None,
                status: BruhStatus::Asleep,
                next_wake_ms: None,
                unread: 0,
                computer: false,
                vault: Vec::new(),
                apps: Vec::new(),
                mail: Vec::new(),
            }],
            proposals: vec![ReactiveProposal {
                id: "smoke-proposal".into(),
                change: ReactiveChange::SetMemory {
                    agent_id: id.clone(),
                    memory: proposed.into(),
                },
                status: ProposalStatus::Pending,
                created_at: bruhs_models::EpochMs::saturating_from_i64(1_700_000_000_000),
            }],
            ..ReactiveSnapshot::default()
        };
        self.loaded = true;
        self.set_snapshot(snapshot, cx);
        cx.notify();
        id
    }

    /// `BRUHS_DESKTOP_SMOKE_SCENE=bruh-memory-proposed`: the bruh's Memory tab.
    #[cfg(debug_assertions)]
    pub(crate) fn smoke_show_bruh_memory(&mut self, agent_id: &str, cx: &mut Context<'_, Self>) {
        self.show_bruh(Some(agent_id.to_string()), cx);
        self.set_bruh_tab(super::bruh_page::BruhTab::Memory, cx);
    }

    /// The service's answer to the queue's last command: drop the busy
    /// hold and send what waits, as a real answer would.
    #[cfg(test)]
    pub(crate) fn answer_queue_for_test(&mut self, cx: &mut Context<'_, Self>) {
        self.busy = false;
        if let Some((next, scope)) = self.queued.pop_front() {
            self.send_in(next, scope, cx);
        }
        cx.notify();
    }

    /// Refuse the command waiting for bruh `agent_id`, as the service would.
    #[cfg(test)]
    pub(crate) fn refuse_for_test(
        &mut self,
        agent_id: &str,
        error: &str,
        cx: &mut Context<'_, Self>,
    ) {
        self.busy = false;
        self.command_failed(Scope::Agent(agent_id.to_string()), error.to_string());
        cx.notify();
    }
}

/// Draws the bruh page's Memory tab card by itself.
#[cfg(test)]
pub(super) struct ProposedHost(pub(super) Entity<ReactiveAutomations>, pub(super) String);

#[cfg(test)]
impl Render for ProposedHost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let agent = self.1.clone();
        let body = self.0.update(cx, |panel, cx| {
            panel.settle_memory_decision(_window, cx);
            panel.render_proposed_memory(&agent, cx)
        });
        div().w(px(640.0)).children(body)
    }
}

#[cfg(test)]
mod tests;
