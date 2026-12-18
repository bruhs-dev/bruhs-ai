use super::{theme, AgentUiEvent, ChatView, DesktopState, SecretRequest, ThreadId};
use bruhs_models::vault::SavedSource;
use gpui::{AppContext as _, TestAppContext};
use std::{cell::RefCell, rc::Rc};

#[gpui::test]
fn the_saved_source_shows_and_forget_is_project_only(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let captured = Rc::new(RefCell::new(None));
    let output = captured.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let chat = cx.new(|cx| ChatView::new(window, cx));
        *output.borrow_mut() = Some(chat.clone());
        bruhs_ui::Root::new(chat, window, cx)
    });
    let chat = captured.borrow().clone().unwrap();
    let thread = ThreadId::new_v4();
    chat.update(cx, |chat, cx| {
        chat.start_thread(thread.as_str(), "Credential fixture", cx)
    });
    for (source, label, selector, forget) in [
        (
            SavedSource::Global,
            "Saved for all projects",
            "secret-source-Saved for all projects",
            false,
        ),
        (
            SavedSource::OnePassword,
            "From 1Password",
            "secret-source-From 1Password",
            false,
        ),
        (
            SavedSource::Project,
            "Saved for this project",
            "secret-source-Saved for this project",
            true,
        ),
    ] {
        chat.update(cx, |chat, cx| {
            chat.pending_secret = Some(SecretRequest {
                id: format!("saved-{label}"),
                thread_id: thread.clone(),
                operation: bruhs_models::secrets::SecretOperation {
                    name: "DEPLOY_KEY".into(),
                    reason: "Deploy".into(),
                    env_var: "DEPLOY_KEY".into(),
                    command: vec!["deploy".into()],
                },
                cwd: "/tmp/x".into(),
                saved_available: true,
                storage_unavailable: false,
                connection: None,
                saved_source: Some(source),
            });
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("secret-saved").is_some(), "{label}");
        assert!(cx.debug_bounds(selector).is_some(), "{label}");
        assert_eq!(
            cx.debug_bounds("secret-forget").is_some(),
            forget,
            "{label}"
        );
    }
}

#[gpui::test]
fn the_smoke_scene_presses_use_saved_only_on_an_open_form(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let captured = Rc::new(RefCell::new(None));
    let output = captured.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let chat = cx.new(|cx| ChatView::new(window, cx));
        *output.borrow_mut() = Some(chat.clone());
        bruhs_ui::Root::new(chat, window, cx)
    });
    let chat = captured.borrow().clone().unwrap();
    let thread = ThreadId::new_v4();
    chat.update(cx, |chat, cx| {
        chat.start_thread(thread.as_str(), "Credential fixture", cx)
    });
    let pressed =
        cx.update(|window, cx| chat.update(cx, |chat, cx| chat.smoke_use_saved(window, cx)));
    assert!(!pressed, "no form is open");
    chat.update(cx, |chat, cx| {
        chat.pending_secret = Some(SecretRequest {
            id: "smoke-saved".into(),
            thread_id: thread.clone(),
            operation: bruhs_models::secrets::SecretOperation {
                name: "DEPLOY_KEY".into(),
                reason: "Deploy".into(),
                env_var: "DEPLOY_KEY".into(),
                command: vec!["deploy".into()],
            },
            cwd: "/tmp/x".into(),
            saved_available: true,
            storage_unavailable: false,
            connection: None,
            saved_source: Some(SavedSource::Global),
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-saved").is_some());
    let pressed =
        cx.update(|window, cx| chat.update(cx, |chat, cx| chat.smoke_use_saved(window, cx)));
    assert!(pressed, "the open form's Use saved is pressed");
}

#[gpui::test]
fn private_input_is_disposable_and_never_enters_the_composer_or_messages(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let captured = Rc::new(RefCell::new(None));
    let output = captured.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let chat = cx.new(|cx| ChatView::new(window, cx));
        *output.borrow_mut() = Some(chat.clone());
        bruhs_ui::Root::new(chat, window, cx)
    });
    let chat = captured.borrow().clone().unwrap();
    chat.update_in(cx, |chat, window, cx| {
        let thread = ThreadId::new_v4();
        chat.start_thread(thread.as_str(), "Credential fixture", cx);
        chat.pending_secret = Some(SecretRequest {
            id: "private-input".into(),
            thread_id: thread,
            operation: bruhs_models::secrets::SecretOperation {
                name: "Key".into(),
                reason: "Deploy".into(),
                env_var: "API_KEY".into(),
                command: vec!["deploy".into()],
            },
            cwd: "/tmp".into(),
            saved_available: false,
            storage_unavailable: false,
            connection: None,
            saved_source: None,
        });
        drop(chat.render_secret_prompt(window, cx));
        let prompt = chat.secret_prompt.clone().unwrap();
        prompt.update(cx, |prompt, cx| {
            prompt.input.update(cx, |input, cx| {
                input.set_value("synthetic-private-canary", window, cx)
            })
        });
        assert!(chat.input_state.read(cx).value().is_empty());
        assert!(chat.messages.is_empty());
        chat.clear_private_input();
        assert!(!chat.has_private_input());
        drop(chat.render_secret_prompt(window, cx));
        assert!(chat
            .secret_prompt
            .as_ref()
            .unwrap()
            .read(cx)
            .input
            .read(cx)
            .value()
            .is_empty());
        chat.apply_agent_event(AgentUiEvent::SecretResolved("private-input".into()));
        assert!(chat.pending_secret.is_none());
        assert!(!chat.has_private_input());
    });
}
