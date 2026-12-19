use super::*;

#[test]
fn codex_logged_in_chatgpt() {
    let s = parse_codex_status(true, "Logged in using ChatGPT\n", "");
    assert!(s.authenticated);
    assert_eq!(s.auth_method.as_deref(), Some("ChatGPT"));
}

#[test]
fn codex_logged_in_api_key() {
    let s = parse_codex_status(true, "Logged in using an API key\n", "");
    assert!(s.authenticated);
    assert_eq!(s.auth_method.as_deref(), Some("an API key"));
}

#[test]
fn codex_not_logged_in() {
    let s = parse_codex_status(false, "Not logged in\n", "");
    assert!(!s.authenticated);
    assert!(s.auth_method.is_none());
}

#[test]
fn codex_not_logged_in_even_if_exit_ok() {
    // Defensive: a "not logged in" body must win even on a 0 exit.
    let s = parse_codex_status(true, "Not logged in. Run `codex login`.\n", "");
    assert!(!s.authenticated);
}

#[test]
fn claude_json_logged_in() {
    let s = parse_claude_status(
        true,
        r#"{"loggedIn":true,"subscriptionType":"max","email":"a@b.c"}"#,
        "",
    );
    assert!(s.authenticated);
    assert_eq!(s.subscription_type.as_deref(), Some("max"));
    assert_eq!(s.user.as_deref(), Some("a@b.c"));
    assert!(s.error.is_none());
}

/// A failed run or output the parser does not recognize used to read
/// as authenticated. It is now "unknown": not authenticated, with why.
#[test]
fn claude_failure_or_unrecognized_output_is_never_authenticated() {
    for (exit_ok, stdout, stderr) in [
        (false, "", ""),
        (true, "", ""),
        (false, "", "error: something broke"),
        (true, "Some new output format", ""),
        (false, r#"{"loggedIn":true,"email":"a@b.c"}"#, "crashed"),
    ] {
        let s = parse_claude_status(exit_ok, stdout, stderr);
        assert!(!s.authenticated, "{exit_ok} {stdout:?} {stderr:?}");
        assert!(s.error.is_some(), "{exit_ok} {stdout:?} {stderr:?}");
    }
    // A clear "logged out" is not an error.
    for (exit_ok, stdout) in [
        (false, "Not logged in. Run claude auth login."),
        (false, r#"{"loggedIn":false}"#),
        (true, r#"{"loggedIn":false,"email":"a@b.c"}"#),
    ] {
        let s = parse_claude_status(exit_ok, stdout, "");
        assert!(!s.authenticated, "{stdout}");
        assert!(s.error.is_none(), "{stdout}");
    }
    assert!(parse_claude_status(true, "Logged in as a@b.c", "").authenticated);
}

#[test]
fn codex_unrecognized_output_is_unknown() {
    let s = parse_codex_status(false, "", "panic: boom");
    assert!(!s.authenticated);
    assert_eq!(s.error.as_deref(), Some("Codex reported: panic: boom"));
    assert!(parse_codex_status(true, "", "").error.is_some());
    assert!(parse_codex_status(false, "Not logged in\n", "")
        .error
        .is_none());
}

#[tokio::test]
async fn external_runtime_login_status_is_unknown_with_setup_guidance() {
    for provider in [
        AgentProvider::Cursor,
        AgentProvider::Antigravity,
        AgentProvider::Grok,
        AgentProvider::OpenCode,
    ] {
        let status = auth_status(provider).await;
        assert!(!status.authenticated);
        let message = status.error.unwrap();
        assert!(message.contains(provider.label()));
        assert!(message.contains("terminal"));
    }
}
