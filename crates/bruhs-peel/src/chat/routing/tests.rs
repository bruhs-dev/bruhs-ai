use super::*;

fn owned(session: &str, owner: AgentProvider) -> Conversation {
    Conversation {
        session: Some(session.into()),
        session_provider: Some(owner),
        turn_provider: Some(owner),
        ..Default::default()
    }
}

#[test]
fn a_session_resumes_only_on_the_runtime_that_owns_it() {
    let same = owned("codex-1", AgentProvider::Codex).route("codex/other");
    assert_eq!(same.provider, AgentProvider::Codex);
    assert_eq!(same.session.as_deref(), Some("codex-1"));
    assert!(!same.fresh && !same.carry);

    let other = owned("codex-1", AgentProvider::Codex).route("cursor/default");
    assert_eq!(other.provider, AgentProvider::Cursor);
    assert!(other.session.is_none());
    assert!(!other.fresh && other.carry);

    let unowned = Conversation {
        session: Some("legacy".into()),
        ..Default::default()
    }
    .route("codex/fixture");
    assert!(unowned.session.is_none() && unowned.carry);

    let empty = owned("", AgentProvider::Grok).route("grok/default");
    assert!(empty.session.is_none() && !empty.carry);

    let none = Conversation::default().route("opencode/xai/foo");
    assert_eq!(none.provider, AgentProvider::OpenCode);
    assert!(none.session.is_none() && !none.fresh && !none.carry);
}

#[test]
fn imported_history_starts_over_without_carrying_twice() {
    let mut imported = owned("codex-1", AgentProvider::Codex);
    imported.import_history = true;
    let route = imported.route("cursor/default");
    assert!(route.fresh && !route.carry && route.session.is_none());
    let mut desktop = owned("codex-1", AgentProvider::Codex);
    desktop.desktop_history = true;
    let route = desktop.route("codex/fixture");
    assert!(route.fresh && !route.carry && route.session.is_none());
}

#[test]
fn an_acp_session_resumes_only_with_the_instance_that_started_it() {
    let session = "acp:local:native-7";
    let same = owned(session, AgentProvider::Acp).route("acp/local/model-a");
    assert_eq!(same.session.as_deref(), Some(session));
    assert!(!same.fresh && !same.carry);
    let other = owned(session, AgentProvider::Acp).route("acp/remote/model-a");
    assert!(other.session.is_none() && other.fresh && other.carry);
}

#[test]
fn a_reported_session_belongs_to_the_runtime_that_ran_the_turn() {
    let mut state = Conversation {
        import_history: true,
        inherited: Some("parent".into()),
        turn_provider: Some(AgentProvider::Cursor),
        ..Default::default()
    };
    state.record_session(Some("cursor-1".into()));
    assert_eq!(state.session.as_deref(), Some("cursor-1"));
    assert_eq!(state.session_provider, Some(AgentProvider::Cursor));
    assert!(!state.import_history && state.inherited.is_none());
    state.record_session(None);
    assert!(state.session.is_none() && state.session_provider.is_none());
}

#[test]
fn apple_palette_copy_resume_uses_the_recorded_session_and_quotes_the_checkout() {
    use peel::{Input, Session, Shortcut};
    use std::{cell::RefCell, rc::Rc};
    let mut app = crate::chat::build(
        "Orchard".into(),
        Some("/test/orchard notes".into()),
        "codex/fixture".into(),
        Box::new(|_| unreachable!()),
    );
    let key = app.threads[&app.current].key;
    app.live
        .as_mut()
        .unwrap()
        .conversations
        .insert(key, owned("test-42", AgentProvider::Codex));
    let mut ui = Session::new(app, 1280., 740.);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let sink = writes.clone();
    ui.set_clipboard_writer(move |text| {
        sink.borrow_mut().push(text.to_owned());
        true
    });
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Copy resume command".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing resume command action"
    );
    assert_eq!(
        *writes.borrow(),
        ["cd '/test/orchard notes' && codex resume test-42"]
    );
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_palette_copy_resume_rejects_invalid_or_unrelated_sessions() {
    let mut app = crate::chat::build(
        "Orchard".into(),
        Some("/test/orchard".into()),
        "codex/fixture".into(),
        Box::new(|_| unreachable!()),
    );
    let key = app.threads[&app.current].key;
    for state in [
        owned("--help", AgentProvider::Codex),
        owned("id\nother", AgentProvider::Codex),
        owned("other-model", AgentProvider::Claude),
        Conversation {
            import_history: true,
            ..owned("new", AgentProvider::Codex)
        },
        Conversation {
            desktop_history: true,
            ..owned("old", AgentProvider::Codex)
        },
    ] {
        app.live.as_mut().unwrap().conversations.insert(key, state);
        assert!(app.resume_command().is_none());
    }
}
