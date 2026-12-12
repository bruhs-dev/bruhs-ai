//! The stdio request loop. A read or write failure on the transport ends the
//! loop with an error (and a non-zero exit), never a silent drop.
mod version;
use crate::protocol::{ErrorCode, JsonRpcRequest, JsonRpcResponse, ToolInfo};
use crate::stdio_input::{Frame, StdioInput};
use crate::tools::{self, Mode};
use bruhs_core::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io;
use std::sync::Arc;
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt};

/// Where `tools/call` is answered.
pub enum Backend {
    Standalone(Arc<AppState>),
    #[cfg(unix)]
    Bridge(bruhs_core::workspace_bridge::BridgeClient),
}

impl Backend {
    fn mode(&self) -> Mode {
        match self {
            Self::Standalone(_) => Mode::Standalone,
            #[cfg(unix)]
            Self::Bridge(_) => Mode::Bridge,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("cannot read stdin: {0}")]
    Read(#[source] io::Error),
    #[error("cannot write to stdout: {0}")]
    Write(#[source] io::Error),
}

/// Serves requests until the input ends (`Ok`) or the transport fails.
pub async fn serve<R, W>(
    mut input: StdioInput<R>,
    output: &mut W,
    backend: &Backend,
) -> Result<(), ServeError>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buffer = Vec::new();
    let mut text_buffer = Vec::new();
    let mut queued = std::collections::VecDeque::new();
    let mut eof = false;
    loop {
        let message = if let Some(next) = queued.pop_front() {
            next
        } else if eof {
            break;
        } else if let Some(frame) = input.next().await.map_err(ServeError::Read)? {
            decode(frame)
        } else {
            break;
        };
        let response = match message {
            Incoming::Error(response) => response,
            Incoming::Ignore | Incoming::Cancel(_) => continue,
            Incoming::Request(request) => {
                let id = request.id.clone();
                let response = version::dispatch(request, backend, &mut text_buffer);
                tokio::pin!(response);
                // Preserve request order and backpressure. Bound lookahead by
                // the same byte budget as one full workspace response.
                const LOOKAHEAD: usize = bruhs_models::workspace_bridge::MAX_RESPONSE_BYTES
                    / crate::stdio_input::MAX_REQUEST_BYTES;
                let result = loop {
                    tokio::select! {
                        biased;
                        response=&mut response=>break Some(response),
                        frame=input.next(), if !eof && queued.len()<LOOKAHEAD=>{
                            let Some(frame)=frame.map_err(ServeError::Read)? else{eof=true;continue;};
                            match decode(frame){
                                Incoming::Ignore=>{},
                                Incoming::Cancel(target)=>{
                                    if id.as_ref()==Some(&target){break None;}
                                    queued.retain(|item|!matches!(item,Incoming::Request(r) if r.id.as_ref()==Some(&target)));
                                }
                                other=>queued.push_back(other)
                            }
                        }
                    }
                };
                let Some(response) = result else {
                    continue;
                };
                response
            }
        };
        write_frame(output, &response, &mut buffer)
            .await
            .map_err(ServeError::Write)?;
        recycle_text(response, &mut text_buffer);
    }
    Ok(())
}

enum Incoming {
    Request(JsonRpcRequest),
    Error(JsonRpcResponse),
    Cancel(Value),
    Ignore,
}

fn decode(frame: Frame<'_>) -> Incoming {
    let line = match frame {
        Frame::Message(line) => line,
        Frame::Oversized => {
            return Incoming::Error(JsonRpcResponse::error(
                None,
                ErrorCode::InvalidRequest,
                "Request exceeds the 64 KiB stdio frame limit. Nothing was executed.".into(),
            ))
        }
    };
    if line.iter().all(u8::is_ascii_whitespace) {
        return Incoming::Ignore;
    }
    match JsonRpcRequest::parse(line) {
        Err((id, error)) => Incoming::Error(error.into_response(id)),
        Ok(r) if r.id.is_some() => Incoming::Request(r),
        Ok(r) if r.method == "notifications/cancelled" => {
            Incoming::Cancel(r.params["requestId"].clone())
        }
        Ok(_) => Incoming::Ignore,
    }
}

/// Retain one consumed tool text allocation after its frame has been flushed.
/// The next audit serializes current state into it; no response data is cached.
fn recycle_text(response: JsonRpcResponse, buffer: &mut Vec<u8>) {
    let Some(Value::Object(mut result)) = response.result else {
        return;
    };
    let Some(Value::Array(content)) = result.remove("content") else {
        return;
    };
    for block in content {
        let Value::Object(mut block) = block else {
            continue;
        };
        if let Some(Value::String(text)) = block.remove("text") {
            if text.capacity() > buffer.capacity() {
                *buffer = text.into_bytes();
                buffer.clear();
            }
        }
    }
}

/// Writes one response as a single newline-terminated frame and flushes it.
pub async fn write_frame<W: AsyncWrite + Unpin>(
    output: &mut W,
    response: &JsonRpcResponse,
    buffer: &mut Vec<u8>,
) -> io::Result<()> {
    encode_frame(response, &response.id, buffer);
    output.write_all(buffer).await?;
    output.flush().await
}

/// A response that cannot be serialized becomes a JSON-RPC internal error for
/// the same request, never an empty frame.
fn encode_frame<T: Serialize>(response: &T, id: &Option<Value>, buffer: &mut Vec<u8>) {
    /// Used only if even the error response cannot be encoded.
    const LAST_RESORT: &[u8] =
        br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Internal error"}}"#;
    buffer.clear();
    if let Err(error) = serde_json::to_writer(&mut *buffer, response) {
        buffer.clear();
        let fallback = JsonRpcResponse::error(
            id.clone(),
            ErrorCode::InternalError,
            format!("Internal error: cannot encode the response: {error}"),
        );
        if serde_json::to_writer(&mut *buffer, &fallback).is_err() {
            buffer.clear();
            buffer.extend_from_slice(LAST_RESORT);
        }
    }
    buffer.push(b'\n');
}

#[derive(Serialize)]
struct ToolsList {
    tools: Vec<&'static ToolInfo>,
}

async fn handle_request(
    request: JsonRpcRequest,
    backend: &Backend,
    text_buffer: &mut Vec<u8>,
) -> JsonRpcResponse {
    let id = request.id;
    match request.method.as_str() {
        "initialize" => version::initialize(id, &request.params, backend.mode()),
        "server/discover" => JsonRpcResponse::success(id, version::discover(backend.mode())),
        "tools/list" => encoded(
            id,
            &ToolsList {
                tools: tools::list_tools(backend.mode()),
            },
        ),
        "tools/call" => call_tool(id, request.params, backend, text_buffer).await,
        "ping" => JsonRpcResponse::success(id, json!({})),
        method => JsonRpcResponse::error(
            id,
            ErrorCode::MethodNotFound,
            format!("Method not found: {method}"),
        ),
    }
}

fn encoded(id: Option<Value>, result: &impl Serialize) -> JsonRpcResponse {
    match serde_json::to_value(result) {
        Ok(value) => JsonRpcResponse::success(id, value),
        Err(error) => JsonRpcResponse::error(
            id,
            ErrorCode::InternalError,
            format!("Internal error: {error}"),
        ),
    }
}

#[derive(Deserialize)]
struct CallParams {
    name: String,
    #[serde(default)]
    arguments: Value,
}

async fn call_tool(
    id: Option<Value>,
    params: Value,
    backend: &Backend,
    text_buffer: &mut Vec<u8>,
) -> JsonRpcResponse {
    if !params.is_object() {
        return JsonRpcResponse::error(
            id,
            ErrorCode::InvalidParams,
            "Invalid params: tools/call requires an object".into(),
        );
    }
    let params: CallParams = match serde_json::from_value(params) {
        Ok(params) => params,
        Err(error) => {
            return JsonRpcResponse::error(
                id,
                ErrorCode::InvalidParams,
                format!("Invalid params: {error}"),
            )
        }
    };
    let Some(tool) = tools::lookup(backend.mode(), &params.name) else {
        return JsonRpcResponse::error(
            id,
            ErrorCode::InvalidParams,
            format!("Unknown tool: {}", params.name),
        );
    };
    // Omitted and null arguments retain their documented empty-object default.
    if !params.arguments.is_null() && !params.arguments.is_object() {
        let error = crate::protocol::ToolResult::err("Tool arguments must be an object.");
        return JsonRpcResponse::success(id, error.into_value());
    }
    let result = match backend {
        Backend::Standalone(state) => {
            tools::call_standalone(tool, &params.arguments, state, text_buffer).await
        }
        #[cfg(unix)]
        Backend::Bridge(client) => {
            crate::workspace_bridge::call(tool, &params.arguments, client).await
        }
    };
    JsonRpcResponse::success(id, result.into_value())
}

#[cfg(test)]
mod tests;
