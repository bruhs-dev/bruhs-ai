use super::{create_window, EpochMs, MeetingDock, MeetingsHub};
use crate::server_client::ServerClient;
use crate::views::meetings_hub::MeetingPrefs;
use gpui::{px, size, AppContext, Empty, Entity, TestAppContext, WindowHandle};
use std::sync::Arc;

fn fixture(cx: &mut TestAppContext) -> (Entity<MeetingsHub>, WindowHandle<MeetingDock>) {
    let parent = cx.add_window(|_, _| Empty);
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let hub = cx.new(|cx| {
        // No hub.start(): no SSE, polling, HTTP, permission probes or capture.
        let mut hub = MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            MeetingPrefs::default(),
            cx,
        );
        let meeting =
            bruhs_models::Meeting::new("Synthetic dock only", EpochMs::now().as_f64() - 65_000.0);
        hub.live_meeting_id = Some(meeting.id.clone());
        hub.meetings.push(meeting);
        hub
    });
    let dock = parent
        .update(cx, |_, window, cx| {
            create_window(hub.clone(), window, cx).unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    (hub, dock)
}

#[gpui::test]
fn dock_should_share_one_hub_and_restore_workspace_on_expand(cx: &mut TestAppContext) {
    let (hub, dock) = fixture(cx);
    assert_eq!(cx.windows().len(), 2);
    dock.update(cx, |dock, window, cx| {
        assert_eq!(dock.hub.entity_id(), hub.entity_id());
        assert_eq!(
            window.bounds().size,
            size(px(super::DOCK_WIDTH), px(super::DOCK_HEIGHT))
        );
        dock.expand(window, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert!(hub.read_with(cx, |hub, _| hub.live_meeting().is_some()));
}

#[gpui::test]
fn dock_should_close_when_its_shared_session_ends(cx: &mut TestAppContext) {
    let (hub, _dock) = fixture(cx);
    hub.update(cx, |hub, cx| {
        hub.live_meeting_id = None;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn compact_dock_preserves_targets_with_long_elapsed_time_and_warning(cx: &mut TestAppContext) {
    let (hub, dock) = fixture(cx);
    let mut visual = gpui::VisualTestContext::from_window(dock.into(), cx);
    hub.update(&mut visual, |hub, cx| {
        hub.meetings[0].started_at_ms = EpochMs::now().as_f64() - 100.0 * 60.0 * 60.0 * 1000.0;
        hub.notice = Some(crate::views::meetings_hub::HubNotice {
            show_in_settings: false,
            message: "Synthetic warning".into(),
            warning: true,
            action: None,
        });
        cx.notify();
    });
    visual.run_until_parked();
    for id in ["dock-move", "dock-expand", "dock-stop"] {
        let bounds = visual.debug_bounds(id).expect("dock control");
        assert!(
            bounds.size.width >= px(44.0) && bounds.size.height >= px(44.0),
            "small target {id}: {bounds:?}"
        );
        assert!(
            bounds.origin.x >= px(0.0) && bounds.right() <= px(super::DOCK_WIDTH),
            "horizontal overflow {id}: {bounds:?}"
        );
        assert!(
            bounds.origin.y >= px(0.0) && bounds.bottom() <= px(super::DOCK_HEIGHT),
            "vertical overflow {id}: {bounds:?}"
        );
    }
    let elapsed = visual.debug_bounds("dock-elapsed").unwrap();
    assert!(elapsed.size.height <= px(20.0), "elapsed time wrapped");
    let status = visual.debug_bounds("dock-state").unwrap();
    let expand = visual.debug_bounds("dock-expand").unwrap();
    assert!(elapsed.right() <= expand.left(), "elapsed overlaps Open");
    assert!(status.right() <= expand.left(), "status overlaps Open");
    assert!(status.bottom() <= px(super::DOCK_HEIGHT), "status clips");
}

#[gpui::test]
fn keyboard_move_is_routed_and_platform_failure_is_visible(cx: &mut TestAppContext) {
    let (_, dock) = fixture(cx);
    let mut visual = gpui::VisualTestContext::from_window(dock.into(), cx);
    visual.simulate_keystrokes("tab right");
    visual.run_until_parked();
    dock.update(&mut visual, |dock, _, _| {
        assert_eq!(
            dock.move_error.as_deref(),
            Some("Keyboard dock movement requires macOS")
        );
    })
    .unwrap();
}

#[gpui::test]
fn stopping_keeps_layout_stable_and_open_keyboard_accessible(cx: &mut TestAppContext) {
    let (hub, dock) = fixture(cx);
    let mut visual = gpui::VisualTestContext::from_window(dock.into(), cx);
    let controls = ["dock-move", "dock-expand", "dock-stop"];
    let before = controls.map(|id| visual.debug_bounds(id).unwrap());
    hub.update(&mut visual, |hub, cx| {
        *hub = MeetingsHub::synthetic_dock_fixture(
            Arc::new(tokio::runtime::Runtime::new().unwrap()),
            cx,
        );
        cx.notify();
    });
    visual.run_until_parked();
    assert_eq!(before, controls.map(|id| visual.debug_bounds(id).unwrap()));
    // Move → Open → Move (disabled Stop skipped) → Open in reverse.
    visual.simulate_keystrokes("tab tab tab shift-tab enter");
    visual.run_until_parked();
    assert_eq!(
        visual.windows().len(),
        1,
        "Open remains usable while stopping"
    );
}
