use std::time::Duration;

use axum::Json;
use bruhs_models::agent::AgentProvider;
use bruhs_models::logic::cli_login::{
    codex_login_status, says_logged_out, unrecognized_status, AuthStatus, CliLogin,
};
use serde_json::Value;

use crate::routes::cli;

/// `claude auth status` / `codex login status` answer at once; a CLI that
/// takes longer is stuck and is killed.
const STATUS_TIMEOUT: Duration = Duration::from_secs(15);

/// GET /api/agent/auth — Claude status (kept for backward compatibility).
pub async fn get_auth() -> Json<AuthStatus> {
    Json(auth_status(AgentProvider::Claude).await)
}

async fn auth_status(provider: AgentProvider) -> AuthStatus {
    if let Some(hint) = cli::setup_hint(provider) {
        return AuthStatus::unknown(format!(
            "{} login status is managed by its CLI. {hint}",
            provider.label()
        ));
    }
    let (program, args): (&str, &[&str]) = match provider {
        AgentProvider::Claude => ("claude", &["auth", "status"]),
        AgentProvider::Codex => ("codex", &["login", "status"]),
        AgentProvider::Cursor
        | AgentProvider::Antigravity
        | AgentProvider::Grok
        | AgentProvider::OpenCode
        | AgentProvider::Acp => {
            return AuthStatus::unknown("This runtime manages login in its CLI.")
        }
    };
    let output = match cli::run(cli::cli_name(provider), program, args, STATUS_TIMEOUT).await {
        Ok(output) => output,
        Err(error) => {
            return AuthStatus {
                cli_missing: matches!(error, cli::CliError::NotFound(..)),
                ..AuthStatus::unknown(error.to_string())
            };
        }
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let exit_ok = output.status.success();
    match provider {
        AgentProvider::Claude => parse_claude_status(exit_ok, &stdout, &stderr),
        AgentProvider::Codex => parse_codex_status(exit_ok, &stdout, &stderr),
        AgentProvider::Cursor
        | AgentProvider::Antigravity
        | AgentProvider::Grok
        | AgentProvider::OpenCode
        | AgentProvider::Acp => AuthStatus::unknown("This runtime manages login in its CLI."),
    }
}

// ---------------------------------------------------------------------------
// Claude
// ---------------------------------------------------------------------------

/// Why the status is unknown, from whatever the CLI printed.
fn unrecognized(name: &str, exit_ok: bool, stdout: &str, stderr: &str) -> AuthStatus {
    AuthStatus::unknown(unrecognized_status(name, exit_ok, stdout, stderr))
}

/// Parse `claude auth status` output (JSON preferred, text fallback). Only
/// a successful run that says it is logged in counts as authenticated; a
/// failed run, empty or unrecognized output is "unknown" (with `error`).
/// Pure.
fn parse_claude_status(exit_ok: bool, stdout: &str, stderr: &str) -> AuthStatus {
    if let Ok(value) = serde_json::from_str::<Value>(stdout.trim()) {
        if value.is_object() {
            return parse_claude_json(exit_ok, &value, stderr);
        }
    }
    let lower = format!("{stdout}\n{stderr}").to_lowercase();
    if says_logged_out(&lower) {
        return AuthStatus::default();
    }
    if exit_ok && lower.contains("logged in") {
        return AuthStatus {
            authenticated: true,
            ..Default::default()
        };
    }
    unrecognized("Claude Code", exit_ok, stdout, stderr)
}

fn parse_claude_json(exit_ok: bool, value: &Value, stderr: &str) -> AuthStatus {
    let flag = |key: &str| value.get(key).and_then(Value::as_bool);
    let text = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| value.get(*key).and_then(Value::as_str))
            .map(String::from)
    };
    // An explicit flag wins over the presence of account fields.
    let logged_in = flag("loggedIn")
        .or_else(|| flag("authenticated"))
        .unwrap_or_else(|| {
            matches!(
                value.get("status").and_then(Value::as_str),
                Some("authenticated" | "active")
            ) || value.get("account").is_some()
                || value.get("email").is_some()
                || value.get("user").is_some()
        });
    if !exit_ok && logged_in {
        // Contradictory: the CLI failed but printed a logged-in record.
        return unrecognized("Claude Code", exit_ok, "", stderr);
    }
    AuthStatus {
        authenticated: logged_in,
        user: text(&["user", "email", "account"]),
        subscription_type: text(&["subscription_type", "subscriptionType", "plan"]),
        auth_method: text(&["auth_method", "authMethod"]),
        ..AuthStatus::default()
    }
}

// ---------------------------------------------------------------------------
// Codex
// ---------------------------------------------------------------------------

/// Parse `codex login status` output with the parser the desktop app also
/// uses (`bruhs_models::logic::cli_login`).
fn parse_codex_status(exit_ok: bool, stdout: &str, stderr: &str) -> AuthStatus {
    match codex_login_status(exit_ok, stdout, stderr) {
        CliLogin::SignedIn { method } => AuthStatus {
            authenticated: true,
            auth_method: method,
            ..Default::default()
        },
        CliLogin::SignedOut => AuthStatus::default(),
        CliLogin::Unknown(error) => AuthStatus::unknown(error),
    }
}

#[cfg(test)]
mod tests;
