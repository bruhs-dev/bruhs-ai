use super::*;

#[test]
fn reports_only_observed_authentication() {
    assert_eq!(sign_in_status(true, "unauthenticated"), Status::SignedOut);
    assert_eq!(sign_in_status(true, "Not logged in"), Status::SignedOut);
    assert_eq!(sign_in_status(true, "You are logged in"), Status::SignedIn);
    assert_eq!(sign_in_status(true, "CLI running"), Status::Installed);
    assert_eq!(sign_in_status(false, "Service unavailable"), Status::Failed);
}

#[tokio::test(start_paused = true)]
async fn distinguishes_missing_executable_and_timeout() {
    let missing = async { Err(io::Error::from(io::ErrorKind::NotFound)) };
    assert_eq!(bounded(missing).await, Status::NotInstalled);
    assert_eq!(bounded(std::future::pending()).await, Status::TimedOut);
}

#[cfg(unix)]
#[tokio::test]
async fn agent_must_answer_initialize_with_a_supported_protocol() {
    let mut row = ProviderHealth::new(AgentProvider::Acp, Status::Failed);
    for (protocol, expected) in [(2, Status::Failed), (1, Status::Ready)] {
        let frame = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":protocol,"agentInfo":{"version":"v3.7.1"}}});
        let script = format!("read -r request || exit 1\nprintf '%s\\n' '{frame}'");
        let args = ["-c".to_owned(), script];
        assert_eq!(
            bounded(probe_acp(Path::new("/bin/sh"), &args, None, &mut row)).await,
            expected
        );
    }
    assert_eq!(row.version.as_deref(), Some("3.7.1"));
}

#[test]
fn provider_health_classifies_ready_and_needs_sign_in() {
    let mut antigravity_unauthed = ProviderHealth::new(AgentProvider::Antigravity, Status::Ready);
    assert!(!antigravity_unauthed.is_ready());
    assert!(antigravity_unauthed.needs_sign_in());
    antigravity_unauthed.model_count = Some(3);
    assert!(antigravity_unauthed.is_ready());
    assert!(!antigravity_unauthed.needs_sign_in());

    let mut grok_installed = ProviderHealth::new(AgentProvider::Grok, Status::Installed);
    assert!(!grok_installed.is_ready());
    assert!(grok_installed.needs_sign_in());
    grok_installed.model_count = Some(2);
    assert!(grok_installed.is_ready());
    assert!(!grok_installed.needs_sign_in());

    let opencode_installed = ProviderHealth::new(AgentProvider::OpenCode, Status::Installed);
    assert!(!opencode_installed.is_ready());
    assert!(opencode_installed.needs_sign_in());
    assert!(ProviderHealth::new(AgentProvider::OpenCode, Status::Configured).is_ready());

    assert!(ProviderHealth::new(AgentProvider::Claude, Status::SignedIn).is_ready());
    assert!(ProviderHealth::new(AgentProvider::Codex, Status::SignedOut).needs_sign_in());
    assert!(!ProviderHealth::new(AgentProvider::Codex, Status::NotInstalled).needs_sign_in());
    assert!(!ProviderHealth::new(AgentProvider::Acp, Status::SignedOut).needs_sign_in());

    assert_eq!(
        setup_terminal_command(AgentProvider::Claude, true).as_deref(),
        Some("claude auth login")
    );
    assert_eq!(
        setup_terminal_command(AgentProvider::Codex, true).as_deref(),
        Some("codex login")
    );
    assert_eq!(setup_terminal_command(AgentProvider::Acp, true), None);
}
