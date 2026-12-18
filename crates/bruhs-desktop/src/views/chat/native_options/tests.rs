use super::{access_choices, AgentProvider};
#[test]
fn access_choices_explain_the_selected_provider_before_selection() {
    let claude = access_choices(AgentProvider::Claude);
    let codex = access_choices(AgentProvider::Codex);
    assert_eq!(
        claude[0].description.as_deref(),
        Some("Ask before edits and commands")
    );
    assert_eq!(
        codex[0].description.as_deref(),
        Some("Read only: Codex can't ask first")
    );
    for choices in [claude, codex] {
        assert!(choices
            .iter()
            .all(|row| row.description.is_some() && row.value != "plan"));
    }
}
