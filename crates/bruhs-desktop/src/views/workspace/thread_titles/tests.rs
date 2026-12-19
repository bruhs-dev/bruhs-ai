fn manual(serial: u64, expected: &str) -> super::PendingTitle {
    super::PendingTitle::new(serial, expected.to_owned(), None)
}

#[gpui::test]
fn initial_title_failures_preserve_the_retry_budget_across_restore(cx: &mut gpui::TestAppContext) {
    use super::{message_key, Message, PendingTitle, SuggestionError};
    let (workspace, cx, _, id) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, _, cx| {
        let chat = ws.threads.iter().find(|t| t.id == id).unwrap().chat.clone();
        let first = Message::user("Look at this");
        let key = message_key(&first);
        let expected = chat.read(cx).thread_title.clone();
        chat.update(cx, |chat, _| chat.messages = vec![first]);
        let request = PendingTitle::new(1, expected.clone(), Some(key));
        assert!(request
            .retry_after(&SuggestionError::UsageReserved)
            .is_none());
        ws.title_requests.insert(id.clone(), request);
        for (serial, delay) in [(1, 2), (0, 4)] {
            assert_eq!(
                ws.title_requests[&id]
                    .retry_after(&SuggestionError::TimedOut)
                    .unwrap()
                    .as_secs(),
                delay
            );
            ws.finish_thread_title(&id, serial, Err(SuggestionError::TimedOut), cx);
            let saved = serde_json::to_vec(&ws.snapshot(cx)).unwrap();
            let restored: super::PersistedWorkspaceState = serde_json::from_slice(&saved).unwrap();
            ws.title_requests = restored.title_requests;
            assert!(ws.title_requests[&id].retry_at_ms > 0);
        }
        ws.finish_thread_title(&id, 0, Err(SuggestionError::InvalidReply), cx);
        assert!(ws.title_requests.is_empty());
        assert_eq!(chat.read(cx).thread_title, expected);
    });
}

#[gpui::test]
fn a_project_can_generate_local_titles_and_a_late_model_reply_preserves_manual_renames(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, id) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |this, _, cx| {
        let chat = this
            .threads
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .chat
            .clone();
        this.settings_project_scope = chat.read(cx).settings_project_path().to_owned();
        this.choose_title_model("local", cx);
        let saved = this.snapshot(cx);
        assert_eq!(
            saved.project_defaults[&this.settings_project_scope]
                .text_generation_model
                .as_deref(),
            Some("local")
        );
        assert!(saved.text_generation_model.is_none());
        chat.update(cx, |view, _| {
            view.messages = vec![crate::views::chat::Message::user("Fix the project picker")]
        });
        this.regenerate_title_by_id(&id, cx);
        assert_eq!(chat.read(cx).thread_title, "Fix the project picker");
        this.title_requests
            .insert(id.clone(), manual(2, "Fix the project picker"));
        this.finish_thread_title(&id, 1, Ok("Stale".into()), cx);
        assert_eq!(this.title_requests[&id].serial, 2);
        chat.update(cx, |view, _| view.thread_title = "My title".into());
        this.finish_thread_title(&id, 2, Ok("Late".into()), cx);
        assert_eq!(chat.read(cx).thread_title, "My title");
        this.choose_title_model("inherit", cx);
        assert!(this.snapshot(cx).project_defaults.is_empty());
    });
}
#[gpui::test]
fn a_manual_title_request_reports_a_failure_and_an_unchanged_result(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, id) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |this, _, cx| {
        let chat = this
            .threads
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .chat
            .clone();
        let title = chat.read(cx).thread_title.clone();
        for (serial, result, warning) in [
            (
                1,
                Err(bruhs_core::prompt_suggestion::SuggestionError::InvalidReply),
                true,
            ),
            (2, Ok(title.clone()), false),
        ] {
            this.title_requests
                .insert(id.clone(), manual(serial, &title));
            this.finish_thread_title(&id, serial, result, cx);
            assert_eq!(chat.read(cx).thread_title, title);
            assert!(!this.title_requests.contains_key(&id));
            let notice = this.meetings_hub.read(cx).notice.as_ref().unwrap();
            assert_eq!(notice.warning, warning);
            assert!(notice.message.contains(if warning {
                "unreadable title"
            } else {
                "nothing changed"
            }));
        }
    });
}
