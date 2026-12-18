//! The host executable's private MCP stdio mode. It cannot submit or read secrets.

use super::*;
#[cfg(test)]
use crate::agent::providers::{claude as claude_sdk_rs, codex as codex_sdk_rs};
use crate::agent::providers::{McpPolicy, McpServer, ProviderQueryOptions};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader};

pub fn is_mcp_helper() -> bool {
    std::env::args_os().any(|arg| arg == "--secret-mcp")
}

/// A bruh turn's helper finds its broker in this file, never in its
/// command line or environment, which the bruh's shell could read (F27).
const BRUH_BROKER_FILE_ENV: &str = "BRUHS_SECRET_BRUH_BROKER";

/// The Claude tool a bruh must never get: service connections are for
/// threads (F27).
pub(crate) const BRUH_CONNECTION_TOOL: &str = "mcp__bruhs_secrets__request_connection";

/// Which tools a helper offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Offer {
    /// A thread turn's: credentials and service connections.
    Thread,
    /// A bruh turn's: `request_secret` with a vault key's name, only.
    BruhKeys,
}

pub async fn run_mcp_helper() -> std::io::Result<()> {
    let unavailable = || std::io::Error::other("Credential broker is unavailable.");
    let (connection, offer) = match std::env::var_os(BRUH_BROKER_FILE_ENV) {
        Some(path) => (
            serde_json::from_slice(&std::fs::read(path)?).map_err(|_| unavailable())?,
            Offer::BruhKeys,
        ),
        None => (
            std::env::var(BROKER_ENV)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .ok_or_else(unavailable)?,
            Offer::Thread,
        ),
    };
    serve(
        tokio::io::stdin(),
        &mut tokio::io::stdout(),
        &connection,
        offer,
    )
    .await
}

async fn serve<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    input: R,
    output: &mut W,
    connection: &Connection,
    offer: Offer,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(input);
    let mut frame = Vec::new();
    let mut active: Option<ActiveCall> = None;
    loop {
        tokio::select! {
            length = read_stdio_line(&mut reader, &mut frame) => {
                if length? == 0 { return Ok(()); }
                if frame.len() > MAX_FRAME_BYTES { return Err(std::io::Error::other("MCP metadata frame is too large.")); }
                let frame = std::mem::take(&mut frame);
                let request: Value = serde_json::from_slice(&frame).unwrap_or(Value::Null);
                if request["jsonrpc"] == "2.0" && request["method"] == "notifications/cancelled" {
                    if active.as_ref().is_some_and(|call| call.id == request["params"]["requestId"]) {
                        active = None; // Drop aborts the broker call, withdrawing its private form.
                    }
                    continue;
                }
                if request["method"] == "tools/call" && request.get("id").is_some() {
                    if active.is_some() {
                        send_response(output, &error(request["id"].clone(), -32600, "Only one private operation may be pending at a time.")).await?;
                    } else {
                        let connection = connection.clone();
                        active = Some(ActiveCall { id: request["id"].clone(), task: tokio::spawn(async move { handle(&frame, &connection, offer).await }) });
                    }
                } else if let Some(response) = handle(&frame, connection, offer).await {
                    send_response(output, &response).await?;
                }
            }
            result = async {
                match active.as_mut() {
                    Some(call) => (&mut call.task).await,
                    None => std::future::pending().await,
                }
            } => {
                let call = active.take();
                match result {
                    Ok(Some(response)) => send_response(output, &response).await?,
                    Ok(None) => {},
                    Err(_) => send_response(output, &error(call.map_or(Value::Null, |call| call.id.clone()), -32603, "Credential operation was interrupted.")).await?,
                }
            }
        }
    }
}

struct ActiveCall {
    id: Value,
    task: JoinHandle<Option<Value>>,
}
impl Drop for ActiveCall {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_stdio_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    frame: &mut Vec<u8>,
) -> std::io::Result<usize> {
    let remaining = MAX_FRAME_BYTES.saturating_sub(frame.len()) + 1;
    reader
        .take(u64::try_from(remaining).map_err(std::io::Error::other)?)
        .read_until(b'\n', frame)
        .await
}

async fn send_response<W: AsyncWrite + Unpin>(
    output: &mut W,
    response: &Value,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(response).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    output.write_all(&bytes).await?;
    output.flush().await
}

/// The one tool a bruh's helper lists.
fn bruh_key_tool() -> Value {
    json!({
        "name": "request_secret",
        "description": "Run this exact command with one of your vault keys in an environment variable. The owner approves every use. No value or command output returns to you; only exit status. Command runs in your working folder. Shell expansion requires explicit shell argv.",
        "inputSchema": {
            "type": "object", "additionalProperties": false,
            "required": ["name", "reason", "env_var", "command"],
            "properties": {
                "name": {"type": "string", "description": "The vault key's exact name, from the list in your instructions."},
                "reason": {"type": "string", "description": "Explain what this command needs the key for."},
                "env_var": {"type": "string", "description": "Environment variable that receives the key, e.g. DEPLOY_TOKEN."},
                "command": {"type": "array", "minItems": 1, "items": {"type": "string"}, "description": "Executable followed by exact literal arguments. No credential values."}
            }
        }
    })
}

async fn handle(frame: &[u8], connection: &Connection, offer: Offer) -> Option<Value> {
    let request = match serde_json::from_slice::<Value>(frame) {
        Ok(value) => value,
        Err(_) => return Some(error(Value::Null, -32700, "Invalid JSON.")),
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str);
    if request["jsonrpc"] != "2.0"
        || method.is_none()
        || !(id.is_null() || id.is_number() || id.is_string())
    {
        return Some(error(id, -32600, "Invalid JSON-RPC request."));
    }
    if id.is_null() {
        return None;
    }
    let result = match method {
        // A bruh's run preamble says which keys it has (SECRET_PREAMBLE).
        Some("initialize") if offer == Offer::BruhKeys => json!({
            "protocolVersion": "2024-11-05", "capabilities": {"tools": {}},
            "serverInfo": {"name": "bruhs-secrets", "version": env!("CARGO_PKG_VERSION")},
        }),
        Some("initialize") => json!({
            "protocolVersion": "2024-11-05", "capabilities": {"tools": {}},
            "serverInfo": {"name": "bruhs-secrets", "version": env!("CARGO_PKG_VERSION")},
            "instructions": INSTRUCTIONS,
        }),
        Some("ping") => json!({}),
        Some("tools/list") if offer == Offer::BruhKeys => json!({"tools": [bruh_key_tool()]}),
        Some("tools/list") => json!({"tools": [{
            "name": "request_secret",
            "description": "Request private credential input and approval to run this exact command. The user can supply once or save in the OS keychain. No credential values or command output return to the model; only exit status. Never ask for credentials in chat. Command runs in this turn's working directory. Shell expansion requires explicit shell argv. Every invocation requires user approval.",
            "inputSchema": {
                "type": "object", "additionalProperties": false,
                "required": ["name", "reason", "env_var", "command"],
                "properties": {
                    "name": {"type": "string", "description": "Stable project-scoped credential name, e.g. GitHub token."},
                    "reason": {"type": "string", "description": "Explain what this command needs the credential for."},
                    "env_var": {"type": "string", "description": "Credential environment variable, e.g. GH_TOKEN."},
                    "command": {"type": "array", "minItems": 1, "items": {"type": "string"}, "description": "Executable followed by exact literal arguments. No credential values."}
                }
            }
        }, {
            "name": "request_connection",
            "description": "Request approval for a command using the user's Google Workspace, Microsoft 365, or GitHub account. Bruhs offers browser SSO connection if needed. Only a short-lived access token reaches the approved command; no credentials or command output return to the model. Every operation needs user approval. Google grants calendar-events read access, Microsoft grants basic calendar read access, and GitHub grants profile and organization read access, not private repository access.",
            "inputSchema": {
                "type": "object", "additionalProperties": false,
                "required": ["provider", "reason", "env_var", "command"],
                "properties": {
                    "provider": {"type": "string", "enum": ["google", "microsoft", "github"]},
                    "reason": {"type": "string"},
                    "env_var": {"type": "string", "description": "Variable that receives this service's access token."},
                    "command": {"type": "array", "minItems": 1, "items": {"type": "string"}}
                }
            }
        }]}),
        Some("tools/call") => {
            let (operation, provider) = if request["params"]["name"] == "request_secret" {
                (
                    serde_json::from_value::<SecretOperation>(
                        request["params"]["arguments"].clone(),
                    ),
                    None,
                )
            } else if request["params"]["name"] == "request_connection" && offer == Offer::Thread {
                match serde_json::from_value::<bruhs_models::connections::ServiceOperation>(
                    request["params"]["arguments"].clone(),
                ) {
                    Ok(operation) => (Ok(operation.secret_operation()), Some(operation.provider)),
                    Err(error) => (Err(error), None),
                }
            } else {
                return Some(error(id, -32602, "Unknown credential tool."));
            };
            let result = match operation {
                Ok(operation) if operation.validate().is_ok() => {
                    call_from(connection, operation, provider)
                        .await
                        .unwrap_or_else(|_| OperationResult::status("broker_disconnected"))
                }
                _ => OperationResult::status("invalid_operation"),
            };
            json!({"content": [{"type": "text", "text": json!(&result).to_string()}], "isError": result.status != "completed" || result.exit_code != Some(0)})
        }
        _ => return Some(error(id, -32601, "Method not found.")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
pub(super) async fn call(
    connection: &Connection,
    operation: SecretOperation,
) -> std::io::Result<OperationResult> {
    call_from(connection, operation, None).await
}

pub(super) async fn call_from(
    connection: &Connection,
    operation: SecretOperation,
    provider: Option<bruhs_models::connections::ServiceProvider>,
) -> std::io::Result<OperationResult> {
    let mut stream = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, connection.port)).await?;
    write_frame(
        &mut stream,
        &BrokerRequest {
            token: connection.token.clone(),
            operation,
            connection: provider,
        },
    )
    .await?;
    serde_json::from_slice(&read_frame(&mut stream).await?).map_err(std::io::Error::other)
}

/// Add the credential instructions to a Claude turn's system prompt.
/// Claude records a thread's system prompt on its first request and reuses
/// it on every resume, so a Plan turn (which gets no credential tool) adds
/// them too; otherwise a thread that starts in Plan would never learn them.
pub(crate) fn append_claude_instructions(options: &mut ProviderQueryOptions) {
    options.append_claude_instructions(INSTRUCTIONS, "\n");
}

/// A bruh broker's connection, in a file only its helper reads. Removed
/// when dropped, with its broker.
pub(crate) struct BrokerFile(std::path::PathBuf);

impl Drop for BrokerFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A broker file's name: the process that wrote it, then a fresh id.
fn broker_file_name(pid: u32) -> String {
    format!(
        "broker-{pid}-{}.json",
        bruhs_models::Uuid::new_v4().simple()
    )
}

/// The process that wrote broker file `name`, if it is one.
fn broker_file_pid(name: &str) -> Option<u32> {
    name.strip_prefix("broker-")?
        .strip_suffix(".json")?
        .split_once('-')?
        .0
        .parse()
        .ok()
}

/// Whether process `pid` still runs.
#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that `pid` exists and may be signalled;
    // nothing is sent and no memory is shared.
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    alive || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Only this process's own files can be told apart where liveness can't
/// be checked: others are kept.
#[cfg(not(unix))]
fn process_alive(pid: u32) -> bool {
    pid != std::process::id()
}

/// Remove the broker files in `folder` whose process has ended (a crash
/// leaves them behind). Each names only a dead port and token.
fn sweep_stale(folder: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let stale = name
            .to_str()
            .and_then(broker_file_pid)
            .is_some_and(|pid| pid != std::process::id() && !process_alive(pid));
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl BrokerFile {
    /// Write `connection` to a new file in `folder` that only this account
    /// can read, tightening a folder made earlier with a looser mode, and
    /// sweep the files crashed processes left.
    fn write(folder: &std::path::Path, connection: &Connection) -> std::io::Result<Self> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(folder)?;
        #[cfg(unix)]
        std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        sweep_stale(folder);
        let path = folder.join(broker_file_name(std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = Self(path);
        std::io::Write::write_all(
            &mut options.open(&file.0)?,
            &serde_json::to_vec(connection).map_err(std::io::Error::other)?,
        )?;
        Ok(file)
    }
}

impl SecretBroker {
    /// Give a bruh's Claude turn this broker for its vault keys (D18,
    /// ruling F27): `bruhs_secrets` joins the turn's other servers (its
    /// browser), only `request_secret` is pre-approved, and no thread
    /// instructions are added. The token stays off every command line: the
    /// helper reads it from a file in `folder`, which the bruh can't read.
    pub(crate) fn configure_bruh(
        &mut self,
        options: &mut ProviderQueryOptions,
        folder: &std::path::Path,
    ) -> std::io::Result<()> {
        if !options.is_claude() {
            return Err(std::io::Error::other(bruhs_models::crew::NEEDS_CLAUDE));
        }
        let executable = std::env::current_exe()?.to_string_lossy().into_owned();
        let file = BrokerFile::write(folder, &self.connection)?;
        options.register_mcp(
            McpServer {
                name: "bruhs_secrets",
                command: &executable,
                args: &["--secret-mcp".into()],
                env: std::collections::HashMap::from([(
                    BRUH_BROKER_FILE_ENV.into(),
                    file.0.to_string_lossy().into_owned(),
                )]),
            },
            McpPolicy {
                claude_approvals: &["request_secret"],
                strict_claude_config: true,
                ..McpPolicy::default()
            },
        )?;
        self.file = Some(file);
        Ok(())
    }

    pub(crate) fn configure(&self, options: &mut ProviderQueryOptions) -> std::io::Result<()> {
        let executable = std::env::current_exe()?.to_string_lossy().into_owned();
        let connection = serde_json::to_string(&self.connection).map_err(std::io::Error::other)?;
        let approvals = ["request_secret", "request_connection"];
        // Opening the form is pre-approved. The harness still gates tool execution.
        // The tool can wait for owner input until turn teardown revokes the broker.
        options.register_mcp(
            McpServer {
                name: "bruhs_secrets",
                command: &executable,
                args: &["--secret-mcp".into()],
                env: std::collections::HashMap::from([(BROKER_ENV.into(), connection)]),
            },
            McpPolicy {
                claude_approvals: &approvals,
                codex_approvals: &approvals,
                codex_timeout_sec: Some(86400),
                required: true,
                replace_claude_servers: true,
                ..McpPolicy::default()
            },
        )?;
        append_claude_instructions(options);
        // Prefix the prompt while preserving the user's Codex developer instructions.
        options.prefix_codex_prompt("bruhs_harness", INSTRUCTIONS);
        options.append_headless_instructions(INSTRUCTIONS);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
