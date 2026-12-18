use super::ReactiveAutomations;
use crate::theme;
use bruhs_models::crew::{delete_agent_line, delete_bruh_confirm, ServiceNotice};
use bruhs_models::local_tools::{ComputerInput, ComputerRequest};
use bruhs_models::reactive::{ReactiveAgent, ReactiveChange, ReactiveCommand, ReactiveSnapshot};
use gpui::{AppContext as _, Entity, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn agent(id: &str, name: &str) -> ReactiveAgent {
    ReactiveAgent {
        id: id.into(),
        name: name.into(),
        instructions: String::new(),
        memory: String::new(),
        model: bruhs_models::agent::DEFAULT_AGENT_MODEL.into(),
        project_path: String::new(),
        enabled: true,
    }
}

fn snapshot(agents: Vec<ReactiveAgent>, protocol: u32) -> ReactiveSnapshot {
    ReactiveSnapshot {
        agents,
        protocol,
        ..ReactiveSnapshot::default()
    }
}

/// A standalone panel window (F13) with Advanced settings open.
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
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update(cx, |panel, cx| {
        panel.loaded = true;
        panel.advanced_open = true;
        panel.set_snapshot(snapshot, cx);
    });
    cx.run_until_parked();
    (panel, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn delete_agent_asks_first_and_names_what_goes(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, snapshot(vec![agent("a", "Ada")], 3));
    assert!(cx.debug_bounds("desktop-delete-agent-confirm").is_none());
    click(cx, "reactive-Delete agent");
    assert!(cx.debug_bounds("desktop-delete-agent-confirm").is_some());
    assert!(
        cx.debug_bounds("reactive-Delete agent").is_none(),
        "the question takes the button's place"
    );
    panel.read_with(cx, |panel, _| {
        assert_eq!(
            panel.agent_delete_question(),
            Some(delete_bruh_confirm("Ada"))
        );
        assert!(panel.sent_for_test().is_empty(), "nothing yet");
    });
    let focus = |panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext| {
        panel.update_in(cx, |panel, window, _| {
            let asking = &panel.agent_delete;
            (
                asking.delete_focus.is_focused(window),
                asking.keep_focus.is_focused(window),
                asking.new_agent_focus.is_focused(window),
            )
        })
    };
    assert_eq!(focus(&panel, cx), (false, true, false), "focus is on Keep");
    click(cx, "desktop-delete-agent-keep");
    assert!(cx.debug_bounds("desktop-delete-agent-confirm").is_none());
    assert_eq!(
        focus(&panel, cx),
        (true, false, false),
        "back on Delete agent"
    );
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
    click(cx, "reactive-Delete agent");
    click(cx, "desktop-delete-agent-yes");
    panel.read_with(cx, |panel, _| {
        assert_eq!(
            panel.sent_for_test(),
            [ReactiveCommand::Apply {
                change: ReactiveChange::DeleteAgent { id: "a".into() }
            }]
        );
    });
    panel.update(cx, |panel, cx| {
        panel.answer_last_for_test(snapshot(Vec::new(), 3), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-delete-agent-confirm").is_none());
    assert_eq!(
        focus(&panel, cx),
        (false, false, true),
        "focus moves to New agent"
    );
}

#[test]
fn a_delete_agent_proposal_names_the_agent_and_what_goes_with_it() {
    use bruhs_models::crew::delete_agent_line_for;
    let snapshot = snapshot(vec![agent("a1", "Ada")], 3);
    assert_eq!(
        delete_agent_line_for(Some(&snapshot), "a1"),
        delete_agent_line("Ada")
    );
    // An agent the app hasn't loaded is named by its id.
    assert_eq!(delete_agent_line_for(None, "zz"), delete_agent_line("zz"));
}

/// Computer requests and live view input reach only a service that
/// runs Computers; an older one says why.
#[gpui::test]
fn computer_requests_wait_for_a_service_with_computers(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, snapshot(vec![agent("a", "Ada")], 2));
    panel.update(cx, |panel, cx| {
        assert!(!panel.computer_ready());
        assert_eq!(
            panel.computer_gate("a").reason,
            Some(ServiceNotice::ServingOld.message())
        );
        assert!(panel
            .computer_request("a", ComputerRequest::Open, cx)
            .is_none());
        assert!(panel.computer_requests_for_test().is_empty());
        panel.set_snapshot(snapshot(vec![agent("a", "Ada")], 3), cx);
        assert!(panel.computer_ready());
        assert_eq!(panel.computer_gate("a").reason, None);
        assert!(panel
            .computer_request("a", ComputerRequest::Open, cx)
            .is_some());
        assert_eq!(
            panel.computer_requests_for_test(),
            [("a".to_string(), ComputerRequest::Open)]
        );
        panel.screencast_input(None, ComputerInput::Reload);
        assert_eq!(panel.screencast_inputs_for_test(), [ComputerInput::Reload]);
    });
}
