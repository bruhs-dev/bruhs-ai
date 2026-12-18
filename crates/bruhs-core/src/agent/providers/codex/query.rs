use super::super::process::{apply_env, CliProcess, Ending};
use super::error::{Error, Result};
use super::rollout;
use super::types::{
    hidden_profile, CodexAccess, QueryEvent, QueryOptions, Session, UsageInfo, HIDDEN_PROFILE,
};
use futures_core::Stream;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;
use std::task::{Context, Poll};
use tokio::io::AsyncWriteExt;
use tokio::process::{ChildStdin, Command};
use tokio::sync::mpsc;

/// Spawn the Codex CLI and return a stream of events.
///
/// The prompt is written to the CLI's stdin (the operand is `-`): `codex
/// exec` treats a `-` operand as "read stdin", so no prompt could otherwise
/// be passed through literally.
///
/// Dropping the stream kills and reaps the CLI. If the CLI fails, the last
/// event is [`QueryEvent::ProcessFailed`].
///
/// # Errors
///
/// [`Error::InvalidSessionId`] for a resume id starting with `-`,
/// [`Error::InvalidDenyReadPath`] for a [`QueryOptions::deny_read`] folder
/// that isn't UTF-8, [`Error::CliNotFound`] when `codex` is not on `PATH`,
/// and [`Error::Spawn`] for other spawn failures.
///
/// # Panics
///
/// Panics when called outside a Tokio runtime.
pub fn query(options: QueryOptions) -> Result<QueryStream> {
    if let Session::Resume(thread_id) = &options.session {
        if thread_id.starts_with('-') {
            return Err(Error::InvalidSessionId(thread_id.clone()));
        }
    }
    let mut cmd = command(&options).ok_or(Error::InvalidDenyReadPath)?;
    cmd.stdin(Stdio::piped());
    // Where this turn's rollout lines will start: before the CLI runs, the
    // resumed thread's rollout ends at its current length.
    let mut turn = TurnRecord {
        codex_home: (options.session != Session::Ephemeral)
            .then(|| rollout::codex_home(&options.env, &options.env_remove, options.inherit_env))
            .flatten(),
        ..TurnRecord::default()
    };
    if let (Some(home), Session::Resume(thread_id)) = (&turn.codex_home, &options.session) {
        turn.rollout = rollout::find_rollout(home, thread_id).map(|path| {
            let start = std::fs::metadata(&path).map_or(0, |meta| meta.len());
            (path, start)
        });
        if turn.rollout.is_none() {
            // Without the earlier total, the reported total is all there is.
            turn.codex_home = None;
        }
    }
    let mut process = CliProcess::spawn("codex", &mut cmd).map_err(Error::spawn)?;
    let stdin = process.take_stdin();
    let prompt = options.prompt;

    let (tx, rx) = mpsc::channel(256);
    let process_id = process.pid();
    tokio::spawn(async move {
        let ending = pump(&mut process, &tx, stdin, prompt, &mut turn).await;
        let failure = process.finish(ending).await;
        // Usage waits for the exit so the rollout is complete.
        if let Some(reported) = turn.usage.take() {
            let usage = turn.rollout_usage().await.unwrap_or(reported);
            let _ = tx.send(QueryEvent::Usage(usage)).await;
        }
        if let Some(failure) = failure {
            // If the consumer is already gone nobody needs the failure.
            let _ = tx.send(QueryEvent::ProcessFailed(failure)).await;
        }
    });

    Ok(QueryStream { process_id, rx })
}

/// The `codex` invocation for `options`, minus stdio setup.
///
/// Value-taking options use the single-argument `--flag=value` form so a
/// value that starts with `-` cannot be read as another flag. The operands
/// come last, after `--`: `[SESSION_ID] -`, where `-` makes codex read the
/// prompt from stdin. `None` when a [`QueryOptions::deny_read`] folder
/// can't be named.
fn command(options: &QueryOptions) -> Option<Command> {
    let mut cmd = crate::process::background_tokio_command("codex");

    for entry in &options.config {
        cmd.arg(format!("--config={}={}", entry.key(), entry.value()));
    }
    // A named profile, since `--sandbox` would override it (BNLE-83).
    let hidden = match options.access {
        CodexAccess::Sandboxed { sandbox, .. } if !options.deny_read.is_empty() => {
            let profile = hidden_profile(sandbox, &options.deny_read)?;
            cmd.arg(format!("--config=default_permissions=\"{HIDDEN_PROFILE}\""));
            cmd.arg(format!("--config=permissions.{HIDDEN_PROFILE}={profile}"));
            true
        }
        _ => false,
    };

    match options.access {
        CodexAccess::Sandboxed { approval, .. } => {
            cmd.arg(format!("--ask-for-approval={}", approval.as_str()));
        }
        CodexAccess::DangerouslyUnsandboxed => {
            cmd.arg("--dangerously-bypass-approvals-and-sandbox");
        }
    }

    if options.enable_web_search {
        cmd.arg("--search");
    }

    cmd.arg("exec").arg("--json");

    if let Some(ref model) = options.model {
        cmd.arg(format!("--model={model}"));
    }
    if options.standard_cyber_access {
        cmd.arg("--cyber-access-program=standard");
    }

    if let Some(ref profile) = options.profile {
        cmd.arg(format!("--profile={profile}"));
    }

    if let CodexAccess::Sandboxed { sandbox, .. } = options.access {
        if !hidden {
            cmd.arg(format!("--sandbox={}", sandbox.as_str()));
        }
    }

    let mut cd = OsString::from("--cd=");
    cd.push(&options.cwd);
    cmd.arg(cd);
    // Also run in that folder, so the process's working directory shows
    // which folder it uses (hosts check it before deleting a folder).
    if options.cwd.is_absolute() {
        cmd.current_dir(&options.cwd);
    }

    if options.session == Session::Ephemeral {
        cmd.arg("--ephemeral");
    }

    if options.skip_git_repo_check {
        cmd.arg("--skip-git-repo-check");
    }

    if options.ignore_user_config {
        cmd.arg("--ignore-user-config");
    }

    if options.ignore_rules {
        cmd.arg("--ignore-rules");
    }

    if matches!(options.session, Session::Resume(_)) {
        cmd.arg("resume");
    }
    for path in &options.images {
        let mut image = OsString::from("--image=");
        image.push(path);
        cmd.arg(image);
    }
    cmd.arg("--");
    if let Session::Resume(thread_id) = &options.session {
        cmd.arg(thread_id);
    }
    cmd.arg("-");

    apply_env(
        &mut cmd,
        options.inherit_env,
        &options.env_remove,
        &options.env,
    );
    Some(cmd)
}

/// What one turn learned along the way that its usage depends on.
#[derive(Default)]
struct TurnRecord {
    codex_home: Option<PathBuf>,
    /// The thread's rollout and its length before this turn, if resumed.
    rollout: Option<(PathBuf, u64)>,
    /// A new thread's id, from `thread.started`.
    thread_id: Option<String>,
    /// `turn.completed` usage (the thread's running total), held back.
    usage: Option<UsageInfo>,
}

impl TurnRecord {
    /// This turn's own usage from the rollout, or `None` when it cannot be
    /// read.
    async fn rollout_usage(&self) -> Option<UsageInfo> {
        let (path, start) = match (&self.rollout, &self.codex_home, &self.thread_id) {
            (Some((path, start)), _, _) => (path.clone(), *start),
            (None, Some(home), Some(thread_id)) => {
                let (home, thread_id) = (home.clone(), thread_id.clone());
                let path =
                    tokio::task::spawn_blocking(move || rollout::find_rollout(&home, &thread_id))
                        .await
                        .ok()??;
                (path, 0)
            }
            _ => return None,
        };
        tokio::task::spawn_blocking(move || {
            let contents = std::fs::read_to_string(path).ok()?;
            let start = usize::try_from(start).unwrap_or(usize::MAX);
            rollout::turn_usage(&contents, start)
        })
        .await
        .ok()?
    }
}

/// Send the prompt, then forward parsed stdout lines until the CLI or the
/// consumer is done. Usage is kept in `turn`, not forwarded.
async fn pump(
    process: &mut CliProcess,
    tx: &mpsc::Sender<QueryEvent>,
    stdin: Option<ChildStdin>,
    prompt: String,
    turn: &mut TurnRecord,
) -> Ending {
    let written = tokio::select! {
        () = tx.closed() => return Ending::ConsumerGone,
        written = write_prompt(stdin, &prompt) => written,
    };
    if let Err(e) = written {
        return Ending::Failed(format!("sending the prompt to codex failed: {e}"));
    }
    let mut pending_changes = std::collections::HashSet::new();
    loop {
        let line = match process.next_line(tx).await {
            Ok(line) => line,
            Err(ending) => return ending,
        };
        if line.trim().is_empty() {
            continue;
        }
        let event = match parse_cli_line(&line) {
            QueryEvent::Usage(usage) => {
                turn.usage = Some(usage);
                continue;
            }
            event => event,
        };
        if let QueryEvent::Init { thread_id } = &event {
            turn.thread_id = Some(thread_id.clone());
        }
        if let QueryEvent::Raw(json) = &event {
            if let Some(events) = file_change_events(json, &mut pending_changes) {
                for event in events {
                    if tx.send(event).await.is_err() {
                        return Ending::ConsumerGone;
                    }
                }
                continue;
            }
        }
        if tx.send(event).await.is_err() {
            return Ending::ConsumerGone;
        }
    }
}

/// Some CLI versions report a patch only once it finishes. In that case
/// emit the call immediately before its result so the timeline can pair them.
fn file_change_events(
    json: &serde_json::Value,
    pending: &mut std::collections::HashSet<String>,
) -> Option<Vec<QueryEvent>> {
    let item = &json["item"];
    if item["type"] != "file_change" {
        return None;
    }
    let id = item["id"].as_str()?;
    let finished = match json["type"].as_str()? {
        "item.started" => false,
        "item.completed" => true,
        _ => return None,
    };
    let needs_call = if finished {
        !pending.remove(id)
    } else {
        pending.insert(id.to_owned())
    };
    let mut events = Vec::new();
    if needs_call {
        events.push(QueryEvent::ToolCall {
            id: id.to_string(),
            tool: "File changes".to_owned(),
            input: serde_json::json!({ "changes": item["changes"] }),
        });
    }
    if finished {
        let lines = item["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|change| {
                Some(format!(
                    "{} {}",
                    change["kind"].as_str().unwrap_or("change"),
                    change["path"].as_str()?
                ))
            })
            .collect::<Vec<_>>();
        events.push(QueryEvent::ToolResult {
            tool_use_id: id.to_owned(),
            content: lines.join("\n"),
            is_error: item["status"] == "failed",
        });
    }
    Some(events)
}

/// Write the whole prompt and close stdin so codex sees EOF.
async fn write_prompt(stdin: Option<ChildStdin>, prompt: &str) -> io::Result<()> {
    let mut stdin = stdin.ok_or_else(|| io::Error::other("stdin was not piped"))?;
    stdin.write_all(prompt.as_bytes()).await?;
    stdin.shutdown().await
}

fn parse_cli_line(line: &str) -> QueryEvent {
    let json: serde_json::Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(e) => return QueryEvent::Error(format!("JSON parse error: {e}")),
    };

    let event_type = json
        .get("type")
        .and_then(|value| value.as_str())
        .unwrap_or("");

    match event_type {
        "thread.started" => QueryEvent::Init {
            thread_id: json
                .get("thread_id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
        },
        "item.started" => parse_item_started(json),
        "item.completed" => parse_item_completed(json),
        "turn.completed" => {
            let usage = json
                .get("usage")
                .and_then(|value| serde_json::from_value::<UsageInfo>(value.clone()).ok())
                .unwrap_or_default();
            QueryEvent::Usage(usage)
        }
        "turn.failed" => QueryEvent::Error(turn_failure_message(&json)),
        "error" => QueryEvent::StreamError(
            json.get("message")
                .and_then(|value| value.as_str())
                .unwrap_or("Codex reported an error")
                .to_string(),
        ),
        _ => QueryEvent::Raw(json),
    }
}

/// The plain-text reason of a `turn.failed` event: `error.message`, with
/// fallbacks for a bare `error` string or a top-level `message`.
fn turn_failure_message(json: &serde_json::Value) -> String {
    let error = json.get("error");
    error
        .and_then(|error| error.get("message"))
        .or(error)
        .or_else(|| json.get("message"))
        .and_then(|value| value.as_str())
        .unwrap_or("Codex turn failed")
        .to_string()
}

fn parse_item_started(json: serde_json::Value) -> QueryEvent {
    let Some(item) = json.get("item") else {
        return QueryEvent::Raw(json);
    };

    match item.get("type").and_then(|value| value.as_str()) {
        Some("mcp_tool_call") => QueryEvent::ToolCall {
            id: item["id"].as_str().unwrap_or_default().to_string(),
            tool: format!(
                "mcp__{}__{}",
                item["server"].as_str().unwrap_or_default(),
                item["tool"].as_str().unwrap_or_default()
            ),
            input: item["arguments"].clone(),
        },
        Some("command_execution") => {
            let id = item
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let command = item
                .get("command")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            QueryEvent::ToolCall {
                id,
                tool: "Bash".to_string(),
                input: serde_json::json!({ "command": command }),
            }
        }
        _ => QueryEvent::Raw(json),
    }
}

fn parse_item_completed(json: serde_json::Value) -> QueryEvent {
    let Some(item) = json.get("item") else {
        return QueryEvent::Raw(json);
    };

    match item.get("type").and_then(|value| value.as_str()) {
        Some("mcp_tool_call") => {
            let result = &item["result"];
            let content = result["content"].as_array().map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|block| block["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            QueryEvent::ToolResult {
                tool_use_id: item["id"].as_str().unwrap_or_default().to_string(),
                content: content.filter(|text| !text.is_empty()).unwrap_or_else(|| {
                    item["error"]["message"]
                        .as_str()
                        .map_or_else(|| result.to_string(), String::from)
                }),
                is_error: item["status"] == "failed"
                    || !item["error"].is_null()
                    || result["isError"] == true,
            }
        }
        Some("agent_message") => {
            let text = item
                .get("text")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            QueryEvent::Text(text)
        }
        Some("command_execution") => {
            let tool_use_id = item
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let content = item
                .get("aggregated_output")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let exit_code = item.get("exit_code").and_then(|value| value.as_i64());
            let status = item.get("status").and_then(|value| value.as_str());
            let is_error = exit_code.unwrap_or(0) != 0 || status == Some("failed");
            QueryEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
            }
        }
        _ => QueryEvent::Raw(json),
    }
}

/// The events of one [`query()`]. Dropping it kills and reaps the CLI.
#[derive(Debug)]
pub struct QueryStream {
    /// Host PID of the CLI spawned for this query.
    pub process_id: Option<u32>,
    rx: mpsc::Receiver<QueryEvent>,
}

impl Stream for QueryStream {
    type Item = QueryEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

#[cfg(test)]
mod tests;
