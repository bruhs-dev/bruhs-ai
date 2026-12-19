use super::super::{decode_desktop_state, restored_owned_session, MessageRole, PermissionMode};
use bruhs_models::agent::AgentProvider;

const PEEL_STORE_2026_12_19: &[u8] =
    include_bytes!("../../../../tests/fixtures/peel-store-2026-12-19.json");

#[test]
fn a_store_peel_wrote_loads_with_its_threads_sessions_and_messages() {
    let state = decode_desktop_state(PEEL_STORE_2026_12_19).expect("Peel's store loads");
    assert_eq!(state.active_thread_id.as_deref(), Some("thread-a"));
    assert_eq!(state.permission_mode, Some(PermissionMode::AcceptEdits));
    assert_eq!(state.threads.len(), 2);
    let thread = &state.threads[0];
    assert_eq!(thread.id, "thread-a");
    assert_eq!(thread.model_id, "claude-sonnet-4-6");
    assert_eq!(thread.permission_mode, PermissionMode::Default);
    assert_eq!(thread.branch.as_deref(), Some("main"));
    assert_eq!(
        restored_owned_session(
            thread.session_id.clone(),
            thread.session_provider.as_deref()
        ),
        (
            Some("codex-session".to_owned()),
            Some(AgentProvider::Claude)
        )
    );
    assert_eq!(thread.messages.len(), 5);
    assert_eq!(thread.messages[3].role, MessageRole::User);
    assert_eq!(thread.messages[3].content, "fixture question");
    assert_eq!(thread.messages[4].role, MessageRole::Assistant);
    assert_eq!(thread.messages[4].content, "answer to fixture question");
    assert_eq!(thread.messages[1].tool_calls.len(), 1);
    let session = &state.threads[1];
    assert_eq!(session.id, "thread-b");
    assert_eq!(session.permission_mode, PermissionMode::Plan);
    assert_eq!(state.projects.len(), 1);
    assert_eq!(state.work_items.len(), 2);
}

const PEEL_STORE_2026_12_19_PLACED: &[u8] =
    include_bytes!("../../../../tests/fixtures/peel-store-2026-12-19-placed.json");

#[test]
fn a_store_peel_wrote_after_a_first_send_loads_with_the_thread_locked() {
    let state = decode_desktop_state(PEEL_STORE_2026_12_19_PLACED).expect("Peel's store loads");
    assert_eq!(state.threads.len(), 2);
    assert_eq!(state.threads[0].id, "thread-a");
    assert!(state.threads[0].run_locked);
    assert!(!state.threads[1].run_locked);
    assert_eq!(state.threads[0].worktree_path, None);
}
