use super::{cards, ProposedHost, ReactiveAutomations};
use crate::theme;
use bruhs_models::crew::CREW_PROTOCOL;
use bruhs_models::imports::{
    APPROVE_MEMORY, DECLINE, MEMORY_CHANGED, PROPOSED_HINT, PROPOSED_MEMORY,
};
use bruhs_models::reactive::{
    ProposalStatus, ReactiveAgent, ReactiveChange, ReactiveCommand, ReactiveProposal,
    ReactiveSnapshot,
};
use bruhs_models::EpochMs;
use gpui::{AppContext as _, Entity, FocusHandle, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn agent(id: &str, memory: &str) -> ReactiveAgent {
    ReactiveAgent {
        id: id.into(),
        name: format!("Bruh {id}"),
        instructions: String::new(),
        memory: memory.into(),
        model: String::new(),
        project_path: String::new(),
        enabled: true,
    }
}

fn proposal(id: &str, agent_id: &str, memory: &str, at: i64) -> ReactiveProposal {
    ReactiveProposal {
        id: id.into(),
        change: ReactiveChange::SetMemory {
            agent_id: agent_id.into(),
            memory: memory.into(),
        },
        status: ProposalStatus::Pending,
        created_at: EpochMs::saturating_from_i64(at),
    }
}

/// The web's fixture (Task 11).
const TEXT: &str = "## Claude.ai export\n\nLikes short answers.\nWorks on Bruhs & friends.";

fn snapshot() -> ReactiveSnapshot {
    ReactiveSnapshot {
        protocol: CREW_PROTOCOL,
        agents: vec![agent("a", ""), agent("b", "")],
        proposals: vec![
            proposal("p1", "a", TEXT, 10),
            proposal("p2", "b", "Another bruh's memory", 20),
        ],
        ..ReactiveSnapshot::default()
    }
}

fn open(
    cx: &mut gpui::TestAppContext,
    snapshot: ReactiveSnapshot,
) -> (Entity<ReactiveAutomations>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        let host = cx.new(|_| ProposedHost(panel, "a".into()));
        bruhs_ui::Root::new(host, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    panel.update(cx, |panel, cx| {
        panel.show_crew_for_test(Vec::new(), CREW_PROTOCOL, cx);
        panel.show_snapshot_for_test(snapshot, cx);
        panel.show_bruh(Some("a".into()), cx);
    });
    cx.run_until_parked();
    (panel, cx)
}

fn drawn(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
        .is_some()
}

#[test]
fn the_newest_proposal_comes_first_and_only_this_bruhs() {
    let mut snapshot = snapshot();
    snapshot
        .proposals
        .push(proposal("p3", "a", "Newer text", 30));
    let ids: Vec<String> = cards(&snapshot, "a").into_iter().map(|c| c.id).collect();
    assert_eq!(ids, ["p3", "p1"]);
    let card = cards(&snapshot, "a").pop().unwrap();
    assert_eq!(card.memory, TEXT, "the whole text");
    assert!(!card.stale);
}

#[gpui::test]
fn proposed_memory_shows_full_text_and_warns_when_stale(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, snapshot());
    for selector in [
        "desktop-proposed-memory".to_string(),
        "desktop-proposed-card-p1".to_string(),
        format!("desktop-proposed-text:{TEXT}"),
        "desktop-proposed-approve-p1".to_string(),
        "desktop-proposed-decline-p1".to_string(),
    ] {
        assert!(drawn(cx, selector.clone()), "{selector}");
    }
    assert!(
        !drawn(cx, "desktop-proposed-card-p2".into()),
        "another bruh's"
    );
    assert!(!drawn(cx, "desktop-proposed-stale-p1".into()));
    // The heading, the hint and both buttons draw the shared copy.
    for label in [PROPOSED_MEMORY, PROPOSED_HINT, APPROVE_MEMORY, DECLINE] {
        assert!(
            drawn(cx, format!("desktop-proposed-copy:{label}")),
            "{label}"
        );
    }
    assert!(!drawn(
        cx,
        format!("desktop-proposed-copy:{MEMORY_CHANGED}")
    ));

    // The memory changes while the card shows: it warns at once.
    panel.update(cx, |panel, cx| {
        let mut stale = snapshot();
        stale.agents[0].memory = "Written after the proposal.".into();
        panel.show_snapshot_for_test(stale, cx);
    });
    cx.run_until_parked();
    assert!(drawn(cx, "desktop-proposed-stale-p1".into()));
    assert!(drawn(cx, format!("desktop-proposed-copy:{MEMORY_CHANGED}")));

    // Trailing spaces on the current memory aren't a change (F31).
    panel.update(cx, |panel, cx| {
        let mut spaced = snapshot();
        spaced.agents[0].memory = "## Claude.ai export  \n".into();
        panel.show_snapshot_for_test(spaced, cx);
    });
    cx.run_until_parked();
    assert!(!drawn(cx, "desktop-proposed-stale-p1".into()));

    // Decided: no card.
    panel.update(cx, |panel, cx| {
        let mut decided = snapshot();
        decided.proposals[0].status = ProposalStatus::Approved;
        panel.show_snapshot_for_test(decided, cx);
    });
    cx.run_until_parked();
    assert!(!drawn(cx, "desktop-proposed-memory".into()));
}

#[gpui::test]
fn a_long_proposal_wraps_and_scrolls_inside_its_card(cx: &mut gpui::TestAppContext) {
    let long = "Likes short answers and long walks. ".repeat(400);
    let mut big = snapshot();
    big.proposals[0] = proposal("p1", "a", &long, 10);
    let (_panel, cx) = open(cx, big);
    let card = cx.debug_bounds("desktop-proposed-card-p1").expect("card");
    let text = cx
        .debug_bounds(Box::leak(
            format!("desktop-proposed-text:{long}").into_boxed_str(),
        ))
        .expect("text");
    assert!(text.size.width <= card.size.width, "{text:?} in {card:?}");
    // The text scrolls in a box no taller than the web's `max-h-64`:
    // the card holds it, its warning and its buttons in far less.
    assert!(card.size.height <= gpui::px(360.0), "{card:?}");
    let approve = cx
        .debug_bounds("desktop-proposed-approve-p1")
        .expect("approve");
    assert!(approve.bottom() <= card.bottom(), "{approve:?} in {card:?}");
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

fn decide(id: &str, approve: bool) -> ReactiveCommand {
    ReactiveCommand::DecideProposal {
        id: id.into(),
        approve,
    }
}

fn two_cards() -> ReactiveSnapshot {
    let mut two = snapshot();
    two.proposals.push(proposal("p3", "a", "Newer text", 30));
    two
}

/// The service's answer: the snapshot with `decided` no longer pending.
fn answered(panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext, decided: &[&str]) {
    panel.update(cx, |panel, cx| {
        let mut next = two_cards();
        for proposal in &mut next.proposals {
            if decided.contains(&proposal.id.as_str()) {
                proposal.status = ProposalStatus::Approved;
            }
        }
        panel.show_snapshot_for_test(next, cx);
    });
    cx.run_until_parked();
}

fn sent(panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext) -> Vec<ReactiveCommand> {
    panel.read_with(cx, |panel, _| panel.sent_for_test().to_vec())
}

#[gpui::test]
fn approve_and_decline_go_through_the_owner_path(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, two_cards());
    click(cx, "desktop-proposed-approve-p3");
    // Until the service answers, the other card waits too.
    click(cx, "desktop-proposed-decline-p1");
    assert_eq!(sent(&panel, cx), [decide("p3", true)]);
    answered(&panel, cx, &["p3"]);
    click(cx, "desktop-proposed-decline-p1");
    assert_eq!(sent(&panel, cx), [decide("p3", true), decide("p1", false)]);
    // A refusal frees the card; while another command is on its way, a
    // decision still waits.
    panel.update(cx, |panel, cx| panel.refuse_for_test("a", "No.", cx));
    cx.run_until_parked();
    panel.update(cx, |panel, _| panel.set_busy_for_test(true));
    click(cx, "desktop-proposed-approve-p1");
    assert_eq!(sent(&panel, cx).len(), 2);
}

fn press_enter(cx: &mut VisualTestContext) {
    let keystroke = gpui::Keystroke::parse("enter").unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn approve_handle(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
    id: &str,
) -> FocusHandle {
    panel.read_with(cx, |panel, _| {
        panel
            .crew
            .imports
            .approve
            .borrow()
            .get(id)
            .cloned()
            .expect("Approve")
    })
}

#[gpui::test]
fn focus_moves_once_the_decided_card_goes(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, two_cards());
    let p3 = approve_handle(&panel, cx, "p3");
    let p1 = approve_handle(&panel, cx, "p1");
    let root = panel.read_with(cx, |panel, _| {
        panel.crew.imports.root.get().cloned().expect("root")
    });
    cx.update(|window, cx| window.focus(&p3, cx));
    press_enter(cx);
    assert_eq!(sent(&panel, cx), [decide("p3", true)]);
    assert!(
        focused(cx).as_ref() == Some(&p3),
        "focus waits for the answer"
    );
    answered(&panel, cx, &["p3"]);
    assert!(
        focused(cx).as_ref() == Some(&p1),
        "then the next card's Approve"
    );
    press_enter(cx);
    answered(&panel, cx, &["p3", "p1"]);
    assert!(focused(cx).as_ref() == Some(&root), "the region, none left");
    assert!(drawn(cx, "desktop-proposed-root".into()));
}

#[gpui::test]
fn a_refused_decision_keeps_the_card_and_focus(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, two_cards());
    let p3 = approve_handle(&panel, cx, "p3");
    cx.update(|window, cx| window.focus(&p3, cx));
    press_enter(cx);
    panel.update(cx, |panel, cx| panel.refuse_for_test("a", "Too late.", cx));
    cx.run_until_parked();
    assert!(focused(cx).as_ref() == Some(&p3), "focus stays on the card");
    assert!(drawn(cx, "desktop-proposed-card-p3".into()));
    // It can be pressed again.
    press_enter(cx);
    assert_eq!(sent(&panel, cx), [decide("p3", true), decide("p3", true)]);
}
