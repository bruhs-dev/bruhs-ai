//! JSON-RPC 2.0 framing types for the MCP stdio transport.
//!
//! Error rule, applied uniformly by [`crate::serve`]:
//!
//! * A frame that is not JSON is a parse error (-32700); JSON that is not a
//!   JSON-RPC 2.0 request object (wrong or missing `jsonrpc`, no `method`,
//!   batch arrays) is an invalid request (-32600); an unknown method is
//!   -32601.
//! * `tools/call` whose `params` are malformed (no `name`) or that names an
//!   unknown tool is invalid params (-32602): the request itself is wrong.
//! * Everything about the *arguments* of a known tool -- missing, malformed,
//!   oversized, unknown fields -- and every execution failure is a tool result
//!   with `isError: true`, so the model that made the call can read the reason
//!   and retry.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const JSONRPC_VERSION: &str = "2.0";

/// The JSON-RPC 2.0 error codes this server emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ErrorCode {
    UnsupportedProtocolVersion = -32022,
    ParseError = -32700,
    InvalidRequest = -32600,
    MethodNotFound = -32601,
    InvalidParams = -32602,
    InternalError = -32603,
}

impl ErrorCode {
    pub const fn code(self) -> i32 {
        self as i32
    }
}

#[derive(Debug, Deserialize)]
pub struct JsonRpcRequest {
    jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// Why a frame is not a request this server can dispatch.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("Parse error: {0}")]
    Parse(#[source] serde_json::Error),
    #[error("Invalid request: {0}")]
    Shape(#[source] serde_json::Error),
    #[error("Invalid request: expected a request object")]
    NotObject,
    #[error("Invalid request: id must be a string or integer")]
    InvalidId,
    #[error("Invalid request: jsonrpc must be \"2.0\", not {0:?}")]
    Version(String),
}

impl JsonRpcRequest {
    /// Parses one frame. On failure the error response (with the request's
    /// `id` when it could be read) is [`RequestError::into_response`].
    pub fn parse(frame: &[u8]) -> Result<Self, (Option<Value>, RequestError)> {
        let value: Value =
            serde_json::from_slice(frame).map_err(|error| (None, RequestError::Parse(error)))?;
        // Serde also accepts positional arrays for structs. Check the wire
        // shape first, including explicit null before Option erases it.
        let Some(object) = value.as_object() else {
            return Err((None, RequestError::NotObject));
        };
        let id = object.get("id");
        if id.is_some_and(|id| !id.is_string() && !id.is_i64() && !id.is_u64()) {
            return Err((None, RequestError::InvalidId));
        }
        let id = id.cloned();
        let request: Self = serde_json::from_value(value)
            .map_err(|error| (id.clone(), RequestError::Shape(error)))?;
        if request.jsonrpc != JSONRPC_VERSION {
            return Err((id, RequestError::Version(request.jsonrpc)));
        }
        Ok(request)
    }
}

impl RequestError {
    pub fn into_response(self, id: Option<Value>) -> JsonRpcResponse {
        let code = match self {
            Self::Parse(_) => ErrorCode::ParseError,
            Self::Shape(_) | Self::NotObject | Self::InvalidId | Self::Version(_) => {
                ErrorCode::InvalidRequest
            }
        };
        JsonRpcResponse::error(id, code, self.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn success(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION,
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: Option<Value>, code: ErrorCode, message: String) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION,
            id,
            result: None,
            error: Some(JsonRpcError {
                code: code.code(),
                data: None,
                message,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    pub annotations: Value,
}

#[derive(Debug, Serialize)]
pub struct ToolResult {
    pub content: Vec<ToolContent>,
    #[serde(rename = "isError", skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

/// The only content kind this server returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentType {
    Text,
}

#[derive(Debug, Serialize)]
pub struct ToolContent {
    #[serde(rename = "type")]
    pub content_type: ContentType,
    pub text: String,
}

impl ToolResult {
    /// Move owned text into the response instead of serializing it into a copy.
    pub fn into_value(self) -> Value {
        let content = self
            .content
            .into_iter()
            .map(|block| {
                let kind = match block.content_type {
                    ContentType::Text => "text",
                };
                Value::Object(serde_json::Map::from_iter([
                    ("type".into(), Value::String(kind.into())),
                    ("text".into(), Value::String(block.text)),
                ]))
            })
            .collect();
        let mut result = serde_json::Map::new();
        result.insert("content".into(), Value::Array(content));
        if let Some(error) = self.is_error {
            result.insert("isError".into(), Value::Bool(error));
        }
        Value::Object(result)
    }

    pub fn ok(text: impl Into<String>) -> Self {
        Self::text(text, None)
    }

    pub fn err(text: impl Into<String>) -> Self {
        Self::text(text, Some(true))
    }

    fn text(text: impl Into<String>, is_error: Option<bool>) -> Self {
        Self {
            content: vec![ToolContent {
                content_type: ContentType::Text,
                text: text.into(),
            }],
            is_error,
        }
    }
}

#[cfg(test)]
mod tests;
