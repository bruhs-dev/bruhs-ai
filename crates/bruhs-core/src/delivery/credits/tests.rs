use super::*;
#[test]
fn documented_agent_credits_go_and_everything_else_stays() {
    let claude = "Fix parser\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\nClaude-Session: https://claude.ai/code/session_1\n";
    assert_eq!(cleaned(claude).as_deref(), Some("Fix parser"));
    let codex = "Body\n\nGenerated with [Codex](https://openai.com/codex/).\n\nCo-authored-by: Codex <noreply@openai.com>";
    assert_eq!(cleaned(codex).as_deref(), Some("Body"));
    let squash_crediting_each_author_by_noreply_address = "* Add thing\n\nCo-authored-by: Copilot <198982749+Copilot@users.noreply.github.com>\nCo-authored-by: Dana <123+dana@users.noreply.github.com>";
    assert_eq!(
        cleaned(squash_crediting_each_author_by_noreply_address).as_deref(),
        Some("* Add thing\n\nCo-authored-by: Dana <123+dana@users.noreply.github.com>")
    );
    let others = "Co-authored-by: aider (gpt-5) <aider@aider.chat>\nAmp-Thread-ID: https://ampcode.com/threads/T-1\nCo-authored-by: Amp <amp@ampcode.com>\nMade with Cursor";
    assert_eq!(cleaned(others).as_deref(), Some(""));
    let look_alikes_code_and_crlf_kept_without_doubled_blank_lines = "A\r\n\r\nCo-authored-by: Codex <noreply@openai.com>\r\n\r\nB\r\nCo-authored-by: Copilot <999+copilot@users.noreply.github.com>\r\nGenerated with [Codex](https://evil.example/)\r\n~~~text\r\nCo-authored-by: Codex <noreply@openai.com>\r\n~~~\r\n    Made with Cursor\r\n";
    assert_eq!(
            cleaned(look_alikes_code_and_crlf_kept_without_doubled_blank_lines).as_deref(),
            Some("A\r\n\r\nB\r\nCo-authored-by: Copilot <999+copilot@users.noreply.github.com>\r\nGenerated with [Codex](https://evil.example/)\r\n~~~text\r\nCo-authored-by: Codex <noreply@openai.com>\r\n~~~\r\n    Made with Cursor")
        );
    assert_eq!(cleaned("Co-authored-by: Human <dev@example.org>"), None);
}
