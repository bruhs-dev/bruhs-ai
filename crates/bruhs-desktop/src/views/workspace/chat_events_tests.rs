//! How the workspace reacts to a chat: what saves (typed events, never
//! spinner frames) and which failures reach the banner.

use super::Workspace;
use crate::{app_state::DesktopState, theme, views::chat::ChatView};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn fixture(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let captured = Rc::new(RefCell::new(None));
    let capture = captured.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *capture.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = captured.borrow().clone().expect("workspace");
    cx.run_until_parked();
    (workspace, cx)
}

fn active_chat(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<ChatView> {
    workspace.read_with(cx, |workspace, _| {
        workspace
            .active_thread()
            .map(|thread| thread.chat.clone())
            .expect("an active thread")
    })
}

fn persist_requests(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    workspace.read_with(cx, |workspace, _| workspace.persist_requests)
}

#[gpui::test]
fn native_working_clock_never_saves_or_drops_the_search_index(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let chat = active_chat(&workspace, cx);
    workspace.update(cx, |workspace, cx| {
        // Built lazily; a save throws it away.
        workspace.universal_search("", cx);
    });
    let before = persist_requests(&workspace, cx);

    chat.update(cx, |chat, cx| chat.start_clock_for_test(cx));
    cx.run_until_parked();
    let frames = 9;
    for _ in 0..frames {
        cx.executor().advance_clock(Duration::from_millis(80));
        cx.run_until_parked();
    }

    let frame = chat.read_with(cx, |chat, _| chat.working_ticks);
    assert_eq!(frame, 0, "no timer redraws before a second has elapsed");
    cx.executor().advance_clock(Duration::from_millis(280));
    cx.run_until_parked();
    assert_eq!(chat.read_with(cx, |chat, _| chat.working_ticks), 1);
    assert_eq!(persist_requests(&workspace, cx), before);
    workspace.read_with(cx, |workspace, _| {
        assert!(
            workspace.universal_search_index.borrow().is_some(),
            "clock ticks must not invalidate the search index"
        );
    });
    chat.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_slash_command_that_changes_messages_saves(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let chat = active_chat(&workspace, cx);
    let before = persist_requests(&workspace, cx);

    chat.update_in(cx, |chat, window, cx| {
        chat.run_slash_command_for_test("/help", window, cx);
    });
    cx.run_until_parked();

    assert!(persist_requests(&workspace, cx) > before);
}

fn notice(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.read_with(cx, |workspace, cx| {
        workspace
            .meetings_hub
            .read(cx)
            .notice
            .as_ref()
            .map(|notice| notice.message.clone())
    })
}

#[gpui::test]
fn a_failed_editor_launch_is_shown_not_just_logged(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.editor_id = Some("no-such-editor".into());
        workspace.open_path_in_editor("src/main.rs", Some(3), window, cx);
    });
    cx.run_until_parked();
    let shown = notice(&workspace, cx).expect("a notice");
    assert!(shown.starts_with("Open in editor failed"), "{shown}");
}

#[gpui::test]
fn a_chat_notice_reaches_the_banner(cx: &mut TestAppContext) {
    use crate::views::chat::ChatViewEvent;
    let (workspace, cx) = fixture(cx);
    let chat = active_chat(&workspace, cx);
    chat.update(cx, |_, cx| {
        cx.emit(ChatViewEvent::Notice(
            "The agent did not get your answer".into(),
        ))
    });
    cx.run_until_parked();
    assert_eq!(
        notice(&workspace, cx).as_deref(),
        Some("The agent did not get your answer")
    );
}

#[gpui::test]
fn native_snapshot_shares_transcript_text_until_edit(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let chat = active_chat(&workspace, cx);
    chat.update(cx, |chat, _| {
        let mut message = crate::views::chat::Message::user("body".repeat(16_384));
        message.thinking = "private".repeat(4096).into();
        chat.messages = vec![message];
    });
    let saved = workspace.read_with(cx, |w, cx| w.active_thread().unwrap().snapshot(cx));
    chat.update(cx, |chat, _| {
        let message = &mut chat.messages[0];
        assert_eq!(saved.messages[0].content.as_ptr(), message.content.as_ptr());
        assert_eq!(
            saved.messages[0].thinking.as_ptr(),
            message.thinking.as_ptr()
        );
        message.content.push_str("edited");
        message.thinking.clear();
    });
    assert_eq!(saved.messages[0].content.as_str(), "body".repeat(16_384));
    assert_eq!(saved.messages[0].thinking.as_str(), "private".repeat(4096));
    let value = serde_json::to_value(&saved).unwrap();
    assert_eq!(
        value["messages"][0]["content"],
        saved.messages[0].content.as_str()
    );
}

#[gpui::test]
fn native_search_reuses_navigation_and_refreshes_same_size_edits(cx: &mut TestAppContext) {
    use super::{AppView, InboxConversation, InboxMessage, InboxSource};
    let (workspace, cx) = fixture(cx);
    workspace.update_in(cx, |w, window, cx| {
        let mut row = InboxConversation::new(InboxSource::Email, "subject", vec![], 1);
        row.receive(InboxMessage::incoming("Pat", "oldneedle", 2));
        let id = row.id.clone();
        w.inbox_conversations = vec![row];
        w.persist(cx);
        let original = w.universal_search("oldneedle", cx).1.pop().unwrap();
        w.select_inbox_conversation(&id, window, cx);
        w.open_inbox_view(window, cx);
        w.activate_sidebar_view(AppView::Search, window, cx);
        let again = w.universal_search("oldneedle", cx).1.pop().unwrap();
        assert!(std::sync::Arc::ptr_eq(&original.document, &again.document));
        let chat = w.active_thread().unwrap().chat.clone();
        assert!(w.universal_search("renamedneedle", cx).1.is_empty());
        chat.update(cx, |chat, _| chat.thread_title = "renamedneedle".into());
        w.persist_chat_change(&chat, cx);
        assert_eq!(w.universal_search("renamedneedle", cx).1.len(), 1);
        let unchanged = w.universal_search("oldneedle", cx).1.pop().unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &original.document,
            &unchanged.document
        ));
        w.inbox_conversations[0].messages[0].body = "newneedle".into();
        w.persist(cx);
        assert!(w.universal_search("oldneedle", cx).1.is_empty());
        assert_eq!(w.universal_search("newneedle", cx).1[0].document.id, id);
    });
}

#[gpui::test]
fn native_registry_burst_refreshes_only_the_busy_chat(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let idle = active_chat(&workspace, cx);
    let (busy, registry, task) = workspace.update_in(cx, |w, window, cx| {
        let thread = Workspace::create_thread(
            String::new(),
            String::new(),
            w.current_model.clone(),
            w.permission_mode,
            window,
            cx,
        );
        let busy = thread.chat.clone();
        let registry = cx.global::<DesktopState>().app.registry().clone();
        let task = registry.register(
            &thread.id,
            bruhs_core::TaskKind::Shell,
            "initial",
            serde_json::Value::Null,
        );
        w.threads.push(thread);
        for _ in 0..32 {
            registry.append_log(&task.id, "chunk");
        }
        registry.update_label(&task.id, "latest");
        (busy, registry, task)
    });
    cx.run_until_parked();
    assert_eq!(busy.read_with(cx, |c, _| c.running_tasks_count), 1);
    assert_eq!(idle.read_with(cx, |c, _| c.task_scans), 0);
    assert_eq!(busy.read_with(cx, |c, _| c.task_scans), 1);
    registry.stop_task(&task.id).unwrap();
    cx.run_until_parked();
    assert_eq!(busy.read_with(cx, |c, _| c.running_tasks_count), 0);
}
