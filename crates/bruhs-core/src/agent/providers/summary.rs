//! Tool-free provider execution for transcript summaries.
use super::{claude, options};
use crate::summarize::{SummarizeError, MAX_RESULT_BYTES};
use claude::{QueryEvent, Tools};
use futures_core::Stream;
use futures_util::StreamExt;
use std::path::Path;

/// How long one summary may take.
const SUMMARY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

pub(crate) async fn summarize(
    prompt: &str,
    model: &str,
    cwd: &Path,
) -> Result<String, SummarizeError> {
    let stream = claude::query(summary_options(prompt, model, cwd))?;
    // The CLI is dropped before the caller removes its scratch directory.
    read_reply(stream, tokio::time::Instant::now() + SUMMARY_TIMEOUT).await
}

/// Claude options for one summary run in `cwd`. Tool-free: no tools and no
/// inherited MCP servers, so the reply is a single turn without a
/// `--max-turns` cap. No partial deltas either: only the final result is
/// read.
fn summary_options(prompt: &str, model: &str, cwd: &std::path::Path) -> claude::QueryOptions {
    options::claude_query_options_from_env(prompt)
        .cwd(cwd)
        .tools(Tools::None)
        .model(model)
        .include_partial_messages(false)
}

/// The final reply text from the CLI's events. Only the `result` is read,
/// never `Text`: with partial messages off no deltas arrive today, and
/// reading both would double the reply if that ever changed.
async fn read_reply<S>(
    mut stream: S,
    deadline: tokio::time::Instant,
) -> Result<String, SummarizeError>
where
    S: Stream<Item = QueryEvent> + Unpin,
{
    while let Some(event) = tokio::time::timeout_at(deadline, stream.next())
        .await
        .map_err(|_| SummarizeError::TimedOut)?
    {
        match event {
            QueryEvent::Error(message) => return Err(SummarizeError::Provider(message)),
            QueryEvent::ProcessFailed(failure) => return Err(SummarizeError::CliFailed(failure)),
            QueryEvent::Result {
                result,
                is_error: true,
                errors,
                ..
            } => {
                // Error results carry their reason in `errors`.
                let message = if result.is_empty() {
                    errors.join("\n")
                } else {
                    result
                };
                return Err(SummarizeError::Provider(message));
            }
            QueryEvent::Result { result, .. } if result.len() > MAX_RESULT_BYTES => {
                return Err(SummarizeError::ResultTooLarge);
            }
            QueryEvent::Result { result, .. } if result.trim().is_empty() => {
                return Err(SummarizeError::NoResponse);
            }
            QueryEvent::Result { result, .. } => return Ok(result),
            _ => {}
        }
    }
    Err(SummarizeError::NoResponse)
}

#[cfg(test)]
mod tests;
