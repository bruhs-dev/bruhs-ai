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
