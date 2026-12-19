use super::super::{DiskVersion, PersistedWorkspaceState, RestoredRecords, Workspace};
use crate::{app_state::DesktopState, theme};
use bruhs_models::{AppView, InboxConversation, InboxMessage, InboxSource};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn restarted(
    cx: &mut TestAppContext,
    state: PersistedWorkspaceState,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let entity = Rc::new(RefCell::new(None));
    let captured = entity.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| {
            Workspace::from_loaded_state(
                (Some(state), None, DiskVersion::Missing),
                window,
                cx,
                RestoredRecords::take_from_persisted,
                Workspace::restore_threads,
            )
        });
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = entity.borrow().clone().expect("workspace");
    cx.run_until_parked();
    (workspace, cx)
}

#[gpui::test]
fn a_restart_reopens_the_last_conversation_with_its_draft(cx: &mut TestAppContext) {
    let mut conversation = InboxConversation::new(InboxSource::Email, "Plans", Vec::new(), 1);
    conversation.receive(InboxMessage::incoming("Ada", "Lunch?", 1));
    conversation.upsert_draft("Friday works", 2);
    let view = AppView::ConversationDetail {
        conversation_id: conversation.id.clone(),
    };
    let state: PersistedWorkspaceState = serde_json::from_value(serde_json::json!({
        "active_view": view.route(),
        "inbox_conversations": [conversation],
    }))
    .expect("state");
    let (workspace, cx) = restarted(cx, state);
    workspace.read_with(cx, |workspace, cx| {
        assert_eq!(workspace.active_view, view);
        assert_eq!(
            workspace.inbox_reply_input.read(cx).value().as_ref(),
            "Friday works"
        );
    });
}

#[gpui::test]
fn a_missing_conversation_opens_inbox_with_an_explanation(cx: &mut TestAppContext) {
    let view = AppView::ConversationDetail {
        conversation_id: "gone".into(),
    };
    let state = serde_json::from_value(serde_json::json!({"active_view": view.route()})).unwrap();
    let (workspace, cx) = restarted(cx, state);
    assert!(cx.debug_bounds("desktop-hub-notice").is_some());
    workspace.read_with(cx, |w, cx| {
        assert_eq!(w.active_view, AppView::Inbox);
        let notice = w
            .meetings_hub
            .read(cx)
            .notice
            .as_ref()
            .expect("missing conversation notice");
        assert!(notice.message.contains("Conversation not found"));
        assert!(!notice.message.contains("gone"));
    });
}

#[gpui::test]
fn a_restart_falls_back_to_the_list_when_the_record_is_gone(cx: &mut TestAppContext) {
    let state: PersistedWorkspaceState = serde_json::from_value(serde_json::json!({
        "active_view": "/knowledge/documents/gone",
    }))
    .expect("state");
    let (workspace, cx) = restarted(cx, state);
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.active_view, AppView::Knowledge);
    });
}

#[gpui::test]
fn a_restart_reopens_workbench_and_a_name_saved_by_an_earlier_build(cx: &mut TestAppContext) {
    let state: PersistedWorkspaceState =
        serde_json::from_value(serde_json::json!({ "active_view": "/workbench" })).expect("state");
    let (workspace, cx) = restarted(cx, state);
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.active_view, AppView::Workbench);
    });
    let legacy: PersistedWorkspaceState =
        serde_json::from_value(serde_json::json!({ "active_view": "calendar" })).expect("state");
    assert_eq!(legacy.active_view, Some(AppView::Calendar));
}
