use super::*;
#[test]
fn host_rejects_disabled_turn_before_launch() {
    use crate::agent::{AgentOrchestrator, AgentTurn, SendMessageError};
    use bruhs_models::{agent::PermissionMode, ids::ThreadId};
    if std::env::var_os("BRUHS_TEST_DISABLED_TURN").is_some() {
        let host = AgentOrchestrator::new(Default::default());
        let turn = AgentTurn::new(
            ThreadId::new_v4(),
            "fixture",
            ".",
            "grok/test",
            AgentProvider::Grok,
            PermissionMode::Plan,
        );
        assert!(
            matches!(host.send_message(turn, None), Err(SendMessageError::ProviderUnavailable(message)) if message.contains("Grok is disabled"))
        );
        return;
    }
    let root = bruhs_os::temp::tempdir().unwrap();
    ProviderAvailability::set_at(root.path(), AgentProvider::Grok, false).unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "agent_extensions::availability::tests::host_rejects_disabled_turn_before_launch",
        ])
        .env("BRUHS_WORKBENCH_DIR", root.path())
        .env("BRUHS_TEST_DISABLED_TURN", "1")
        .status()
        .unwrap();
    assert!(result.success());
}

#[test]
fn switches_survive_reload_and_independent_updates() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let root = root.path();
    let (a, b) = (AgentProvider::Claude, AgentProvider::Codex);
    assert!(ProviderAvailability::load_at(root).unwrap().enabled(a));
    std::thread::scope(|threads| {
        for provider in [a, b, a] {
            threads.spawn(move || ProviderAvailability::set_at(root, provider, false).unwrap());
        }
    });
    let prefs = ProviderAvailability::load_at(root).unwrap();
    assert!(!prefs.enabled(a) && !prefs.enabled(b));
    ProviderAvailability::set_at(root, a, true).unwrap();
    ProviderAvailability::set_at(root, a, true).unwrap();
    let prefs = ProviderAvailability::load_at(root).unwrap();
    assert!(prefs.enabled(a) && !prefs.enabled(b) && prefs.enabled(AgentProvider::Acp));
}
