//! CLI account setup shared by both desktop windows. Each caller chooses
//! the executable after checking the project's enabled providers.
use bruhs_models::logic::cli_login::{codex_login_status, CliLogin, CliSetupStep};
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// The account `claude auth status` reported.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClaudeAccount {
    pub user: Option<String>,
    pub subscription_type: Option<String>,
    pub auth_method: Option<String>,
}

/// Why the banner shows while signed out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignedOut {
    /// The status check itself failed (CLI missing, timed out, …).
    pub error: Option<String>,
    pub cli_missing: bool,
    /// Guidance under the banner title (waiting for login, what failed).
    pub message: Option<String>,
    /// `claude auth login` is running.
    pub login_in_flight: bool,
}

/// The Claude CLI login as last checked. Until the first check answers it
/// reads as signed out, so the banner shows like the web's.
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopAuthStatus {
    SignedIn(ClaudeAccount),
    SignedOut(SignedOut),
}

/// How a login waits: the login process runs while the auth status is
/// polled, and whichever shows success first ends the wait.
#[derive(Clone, Copy, Debug)]
pub struct LoginTiming {
    pub poll_interval: Duration,
    pub poll_attempts: usize,
    pub login_timeout: Duration,
}

pub const CLAUDE_LOGIN_WAITING_MESSAGE: &str = "Complete sign-in in the browser opened by the CLI.";
pub const CLAUDE_AUTH_STATUS_ARGS: &[&str] = &["auth", "status"];
pub const CLAUDE_AUTH_POLL_INTERVAL_MS: u64 = 2_000;
pub const CLAUDE_AUTH_POLL_ATTEMPTS: usize = 30;

impl Default for DesktopAuthStatus {
    fn default() -> Self {
        Self::SignedOut(SignedOut::default())
    }
}

impl DesktopAuthStatus {
    pub fn check_failed(error: String, cli_missing: bool) -> Self {
        Self::SignedOut(SignedOut {
            error: Some(error),
            cli_missing,
            ..SignedOut::default()
        })
    }

    pub fn is_authenticated(&self) -> bool {
        matches!(self, Self::SignedIn(_))
    }

    pub fn user(&self) -> Option<&str> {
        match self {
            Self::SignedIn(account) => account.user.as_deref(),
            Self::SignedOut(_) => None,
        }
    }

    pub fn message(&self) -> Option<&str> {
        match self {
            Self::SignedIn(_) => None,
            Self::SignedOut(signed_out) => signed_out.message.as_deref(),
        }
    }

    pub fn login_in_flight(&self) -> bool {
        matches!(
            self,
            Self::SignedOut(SignedOut {
                login_in_flight: true,
                ..
            })
        )
    }
}

impl SignedOut {
    pub fn step(&self) -> CliSetupStep {
        if self.login_in_flight {
            CliSetupStep::SigningIn
        } else {
            CliSetupStep::after_check(
                self.cli_missing,
                self.error.as_deref(),
                self.message.is_some(),
            )
        }
    }

    pub fn can_sign_in(&self) -> bool {
        matches!(
            self.step(),
            CliSetupStep::SignIn | CliSetupStep::SignInIncomplete
        )
    }
}

/// The `claude` program to run (tests point this at a fixture script).
pub const CLAUDE_PROGRAM: &str = "claude";
/// `claude auth status` normally answers at once; a hung one is abandoned.
pub const CLAUDE_AUTH_STATUS_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the interactive `claude auth login` may run.
pub const CLAUDE_LOGIN_TIMEOUT: Duration = Duration::from_secs(60);

impl Default for LoginTiming {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_millis(CLAUDE_AUTH_POLL_INTERVAL_MS),
            poll_attempts: CLAUDE_AUTH_POLL_ATTEMPTS,
            login_timeout: CLAUDE_LOGIN_TIMEOUT,
        }
    }
}

pub async fn fetch_auth_status_with(program: &str) -> DesktopAuthStatus {
    let output = bruhs_core::process::background_tokio_command(program)
        .args(CLAUDE_AUTH_STATUS_ARGS)
        .kill_on_drop(true)
        .output();
    match timeout(CLAUDE_AUTH_STATUS_TIMEOUT, output).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            parse_desktop_auth_status(&stdout, &stderr, None)
        }
        Ok(Err(error)) => DesktopAuthStatus::check_failed(
            normalize_claude_command_error(&error),
            error.kind() == std::io::ErrorKind::NotFound,
        ),
        Err(_) => parse_desktop_auth_status("", "", Some("`claude auth status` timed out.")),
    }
}

/// A fresh check keeps the login guidance still on screen while it says
/// signed out.
pub fn desktop_auth_status_after_check(
    mut status: DesktopAuthStatus,
    previous_message: Option<String>,
) -> DesktopAuthStatus {
    if let DesktopAuthStatus::SignedOut(signed_out) = &mut status {
        if signed_out.error.is_none() && signed_out.message.is_none() {
            signed_out.message = previous_message;
        }
    }
    status
}

pub async fn poll_auth_until_authenticated(
    program: &str,
    timing: LoginTiming,
) -> Option<DesktopAuthStatus> {
    for _ in 0..timing.poll_attempts {
        sleep(timing.poll_interval).await;
        let status = fetch_auth_status_with(program).await;
        if status.is_authenticated() {
            return Some(status);
        }
    }
    None
}

pub async fn run_claude_login_and_fetch_status() -> DesktopAuthStatus {
    run_login_and_fetch_status_with(CLAUDE_PROGRAM, LoginTiming::default()).await
}

/// Run `<program> auth login` while polling the auth status. A successful
/// poll ends the wait at once and kills the login process (it is
/// `kill_on_drop`), so a login finished in the browser does not leave the
/// CLI waiting.
pub async fn run_login_and_fetch_status_with(
    program: &str,
    timing: LoginTiming,
) -> DesktopAuthStatus {
    let login = timeout(
        timing.login_timeout,
        bruhs_core::process::background_tokio_command(program)
            .args(["auth", "login"])
            .kill_on_drop(true)
            .output(),
    );
    tokio::pin!(login);
    let login_result = tokio::select! {
        result = &mut login => result,
        authed = poll_auth_until_authenticated(program, timing) => {
            if let Some(status) = authed {
                return status;
            }
            login.await
        }
    };

    let status = fetch_auth_status_with(program).await;
    let DesktopAuthStatus::SignedOut(mut signed_out) = status else {
        return status;
    };
    signed_out.message = Some(match login_result {
        Ok(Ok(output)) if output.status.success() => {
            "Still not authenticated. Run `claude auth login` in a terminal, then click Check again."
                .to_string()
        }
        Ok(Ok(output)) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.is_empty() {
                "Claude login failed. Run `claude auth login` in a terminal, then click Check again."
                    .to_string()
            } else {
                format!("Login failed: {stderr}")
            }
        }
        Ok(Err(error)) => format!("Login failed: {}", normalize_claude_command_error(&error)),
        Err(_) => {
            "Claude login timed out. Run `claude auth login` in a terminal, then click Check again."
                .to_string()
        }
    });
    DesktopAuthStatus::SignedOut(signed_out)
}

pub fn parse_desktop_auth_status(
    stdout: &str,
    stderr: &str,
    command_error: Option<&str>,
) -> DesktopAuthStatus {
    if let Some(error) = command_error {
        return DesktopAuthStatus::SignedOut(SignedOut {
            error: Some(error.to_string()),
            ..SignedOut::default()
        });
    }

    if let Ok(value) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
        let explicit = ["authenticated", "loggedIn"]
            .iter()
            .find_map(|key| value[key].as_bool());
        let authenticated = explicit.unwrap_or_else(|| match value["status"].as_str() {
            Some("authenticated" | "active") => true,
            Some("unauthenticated" | "signed_out" | "inactive") => false,
            _ => ["account", "email", "user"].iter().any(|key| {
                let field = &value[key];
                field.as_str().is_some_and(|text| !text.trim().is_empty())
                    || field.as_object().is_some_and(|account| !account.is_empty())
            }),
        });

        if !authenticated {
            return DesktopAuthStatus::default();
        }
        return DesktopAuthStatus::SignedIn(ClaudeAccount {
            user: value
                .get("user")
                .or_else(|| value.get("email"))
                .or_else(|| value.get("account"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            subscription_type: value
                .get("subscription_type")
                .or_else(|| value.get("subscriptionType"))
                .or_else(|| value.get("plan"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            auth_method: value
                .get("auth_method")
                .or_else(|| value.get("authMethod"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
        });
    }

    let combined = format!("{stdout}\n{stderr}");
    let lower = combined.to_lowercase();
    let is_unauth = lower.contains("not logged in")
        || lower.contains("unauthenticated")
        || lower.contains("login required");
    if !is_unauth {
        return DesktopAuthStatus::SignedIn(ClaudeAccount::default());
    }
    DesktopAuthStatus::SignedOut(SignedOut {
        error: (!stderr.trim().is_empty()).then(|| stderr.trim().to_string()),
        ..SignedOut::default()
    })
}

pub fn normalize_claude_command_error(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "Claude Code CLI not found. Install it first.".to_string()
    } else {
        error.to_string()
    }
}

const CODEX_STATUS_ARGS: &[&str] = &["login", "status"];
const CODEX_LOGIN_ARGS: &[&str] = &["login"];

/// The desktop's status for what `codex login status` said.
pub fn desktop_codex_status(login: CliLogin) -> DesktopAuthStatus {
    match login {
        CliLogin::SignedIn { method } => DesktopAuthStatus::SignedIn(ClaudeAccount {
            auth_method: method,
            ..ClaudeAccount::default()
        }),
        CliLogin::SignedOut => DesktopAuthStatus::SignedOut(SignedOut::default()),
        CliLogin::Unknown(error) => DesktopAuthStatus::check_failed(error, false),
    }
}

fn codex_command_error(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "Codex CLI not found. Install it first.".to_string()
    } else {
        error.to_string()
    }
}

pub async fn fetch_codex_status_with(program: &str) -> DesktopAuthStatus {
    let output = bruhs_core::process::background_tokio_command(program)
        .args(CODEX_STATUS_ARGS)
        .kill_on_drop(true)
        .output();
    match timeout(CLAUDE_AUTH_STATUS_TIMEOUT, output).await {
        Ok(Ok(output)) => desktop_codex_status(codex_login_status(
            output.status.success(),
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
        )),
        Ok(Err(error)) => DesktopAuthStatus::check_failed(
            codex_command_error(&error),
            error.kind() == std::io::ErrorKind::NotFound,
        ),
        Err(_) => DesktopAuthStatus::check_failed("`codex login status` timed out.".into(), false),
    }
}

async fn poll_codex_until_signed_in(
    program: &str,
    timing: LoginTiming,
) -> Option<DesktopAuthStatus> {
    for _ in 0..timing.poll_attempts {
        sleep(timing.poll_interval).await;
        let status = fetch_codex_status_with(program).await;
        if status.is_authenticated() {
            return Some(status);
        }
    }
    None
}

/// Run `codex login` while polling its status. A poll that finds the login
/// done ends the wait and kills the login process (`kill_on_drop`).
pub async fn run_codex_login_with(program: &str, timing: LoginTiming) -> DesktopAuthStatus {
    let login = timeout(
        timing.login_timeout,
        bruhs_core::process::background_tokio_command(program)
            .args(CODEX_LOGIN_ARGS)
            .kill_on_drop(true)
            .output(),
    );
    tokio::pin!(login);
    let login_result = tokio::select! {
        result = &mut login => result,
        signed_in = poll_codex_until_signed_in(program, timing) => {
            if let Some(status) = signed_in {
                return status;
            }
            login.await
        }
    };
    let status = fetch_codex_status_with(program).await;
    let DesktopAuthStatus::SignedOut(mut signed_out) = status else {
        return status;
    };
    signed_out.message = Some(match login_result {
        Ok(Ok(output)) if output.status.success() => {
            "Still not authenticated. Run `codex login` in a terminal, then click Check again."
                .to_string()
        }
        Ok(Ok(output)) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.is_empty() {
                "Codex login failed. Run `codex login` in a terminal, then click Check again."
                    .to_string()
            } else {
                format!("Login failed: {stderr}")
            }
        }
        Ok(Err(error)) => format!("Login failed: {}", codex_command_error(&error)),
        Err(_) => "Codex login timed out. Run `codex login` in a terminal, then click Check again."
            .to_string(),
    });
    DesktopAuthStatus::SignedOut(signed_out)
}
