//! The call a bruh writes and the rules it follows before it reaches an app:
//! method, path, query and account limits (D12), one normalized path for
//! every check (F4), and the one entry point, [`classify`], that refuses any
//! endpoint the app's allowlist doesn't name and returns the class of the
//! rest (D5, D6, ruling A).

use super::{
    AppAction, AppConnector, APP_ACCOUNT_SHAPE, APP_BODY_MAX_BYTES, APP_BODY_TOO_LARGE,
    APP_CREDENTIAL_REFUSED, APP_FIELD_REFUSED, APP_GET_BODY, APP_GRAPHQL_SHAPE, APP_METHOD,
    APP_PATH, APP_PATH_ESCAPE, APP_QUERY_METHOD, APP_QUERY_ONLY, APP_QUERY_TOO_LARGE,
    APP_QUERY_VALUES, MAX_ACCOUNT_CHARS, MAX_PATH_BYTES, MAX_QUERY_BYTES, MAX_QUERY_ITEM_BYTES,
    MAX_QUERY_PARAMS,
};
use crate::secrets::review_text;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The methods a call may use. A bruh writes them upper case; [`classify`]
/// compares them in any case, so a lower-case one can't slip past a rule.
pub const APP_METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

/// One `app_request` call as the bruh wrote it. There is no host and no
/// header: the connector fixes the host and Bruhs adds the token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppCall {
    pub app: String,
    /// Picks the account by its label or entry name when the bruh may use
    /// more than one for this app. At most [`MAX_ACCOUNT_CHARS`].
    #[serde(default)]
    pub account: Option<String>,
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: BTreeMap<String, Value>,
    #[serde(default)]
    pub body: Option<Value>,
}

/// Checks a call's method, path, query, body and account against D12's
/// limits. It doesn't look the app up; the gate does that next, then
/// [`classify`].
pub fn validate_call(call: &AppCall) -> Result<(), &'static str> {
    if !APP_METHODS.contains(&call.method.as_str()) {
        return Err(APP_METHOD);
    }
    normalize_path(&call.path)?;
    validate_query(&call.query)?;
    if let Some(body) = &call.body {
        if matches!(call.method.as_str(), "GET" | "DELETE") {
            return Err(APP_GET_BODY);
        }
        if compact_len(body) > APP_BODY_MAX_BYTES {
            return Err(APP_BODY_TOO_LARGE);
        }
        // Stripe reads form fields, never JSON: its calls go by query only.
        if call.app == "stripe" {
            return Err(APP_QUERY_ONLY);
        }
    }
    if let Some(account) = &call.account {
        let chars = account.chars().count();
        // `review_text` escapes control and bidi or other format characters,
        // so a name it changes would show differently on the card.
        if chars == 0 || chars > MAX_ACCOUNT_CHARS || review_text(account) != *account {
            return Err(APP_ACCOUNT_SHAPE);
        }
    }
    Ok(())
}

fn validate_query(query: &BTreeMap<String, Value>) -> Result<(), &'static str> {
    if query.len() > MAX_QUERY_PARAMS {
        return Err(APP_QUERY_TOO_LARGE);
    }
    for (key, value) in query {
        let lower = key.to_ascii_lowercase();
        if lower == "_method" || lower.contains("method-override") {
            return Err(APP_QUERY_METHOD);
        }
        let value_fits = match value {
            Value::String(text) => text.len() <= MAX_QUERY_ITEM_BYTES,
            Value::Number(_) | Value::Bool(_) => true,
            Value::Null | Value::Array(_) | Value::Object(_) => false,
        };
        if key.len() > MAX_QUERY_ITEM_BYTES || !value_fits {
            return Err(APP_QUERY_VALUES);
        }
    }
    let total = serde_json::to_string(query).map_or(usize::MAX, |text| text.len());
    if total > MAX_QUERY_BYTES {
        return Err(APP_QUERY_TOO_LARGE);
    }
    Ok(())
}

fn compact_len(value: &Value) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.len())
}

/// Whether a path stays inside the app: see [`normalize_path`].
pub fn validate_path(path: &str) -> Result<(), &'static str> {
    normalize_path(path).map(drop)
}

/// The one path a call is classified, shown and sent on (F4). It starts with
/// `/`, is at most [`MAX_PATH_BYTES`] of printable ASCII with no space or
/// any of `?#\@;"{}<>|^` and backtick, and has no empty, `.` or `..`
/// segment. Escapes of unreserved characters (letters, digits, `-`, `.`,
/// `_`, `~`) are decoded, so `%6Derge` is `merge` and `%2e%2e` is `..`;
/// every other escape keeps its place with upper-case hex. An escape hiding
/// a separator, `;` (matrix parameters), `%` (a second decoding) or a control
/// character is refused.
pub fn normalize_path(path: &str) -> Result<String, &'static str> {
    if path.len() > MAX_PATH_BYTES || !path.starts_with('/') {
        return Err(APP_PATH);
    }
    let bytes = path.as_bytes();
    let mut out = String::with_capacity(path.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        if byte == b'%' {
            let (Some(high), Some(low)) = (
                bytes.get(at).copied().and_then(hex_value),
                bytes.get(at + 1).copied().and_then(hex_value),
            ) else {
                return Err(APP_PATH);
            };
            at += 2;
            let decoded = high * 16 + low;
            if is_unreserved(decoded) {
                out.push(char::from(decoded));
            } else if matches!(decoded, b'/' | b'\\' | b'?' | b'#' | b'@' | b';' | b'%')
                || decoded.is_ascii_control()
            {
                return Err(APP_PATH_ESCAPE);
            } else {
                out.push('%');
                out.push(char::from(HEX_UPPER[usize::from(high)]));
                out.push(char::from(HEX_UPPER[usize::from(low)]));
            }
        } else if byte.is_ascii_graphic() && !RAW_REFUSED.contains(&byte) {
            out.push(char::from(byte));
        } else {
            return Err(APP_PATH);
        }
    }
    let segments_ok = out
        .split('/')
        .skip(1)
        .all(|segment| !matches!(segment, "" | "." | ".."));
    if segments_ok {
        Ok(out)
    } else {
        Err(APP_PATH)
    }
}

/// Printable bytes a path may not hold raw: the URL's own delimiters, `;`
/// (servers strip matrix parameters before routing), and the characters a
/// URL builder would escape, so the path shown is the path sent.
const RAW_REFUSED: &[u8] = b"?#\\@;\"{}<>|^`";

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// Matches an endpoint's path pattern against a normalized path, segment by
/// segment: `*` matches any run of characters within one segment, a `**`
/// segment matches any number of segments, and literal characters compare
/// ASCII case-insensitively (F4).
pub fn path_glob(pattern: &str, path: &str) -> bool {
    let patterns: Vec<&str> = pattern.split('/').collect();
    let segments: Vec<&str> = path.split('/').collect();
    segments_match(&patterns, &segments)
}

/// Iterative two-pointer segment matching: linear in pattern + path length
/// even with repeated `**` wildcards (avoids exponential backtracking).
fn segments_match(patterns: &[&str], segments: &[&str]) -> bool {
    let (mut p, mut s) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while s < segments.len() {
        match patterns.get(p) {
            Some(&"**") => {
                star = Some((p, s));
                p += 1;
            }
            Some(pat) if segment_match(pat.as_bytes(), segments[s].as_bytes()) => {
                p += 1;
                s += 1;
            }
            _ => match star {
                Some((star_p, star_s)) => {
                    p = star_p + 1;
                    s = star_s + 1;
                    star = Some((star_p, star_s + 1));
                }
                None => return false,
            },
        }
    }
    patterns
        .get(p..)
        .is_some_and(|rest| rest.iter().all(|pat| *pat == "**"))
}

/// `*` within one segment, iteratively: on a mismatch, the last `*` takes
/// one more character.
fn segment_match(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(literal) if text.get(t).is_some_and(|c| c.eq_ignore_ascii_case(literal)) => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((star_p, star_t)) => {
                    p = star_p + 1;
                    t = star_t + 1;
                    star = Some((star_p, star_t + 1));
                }
                None => return false,
            },
        }
    }
    pattern
        .get(p..)
        .is_some_and(|rest| rest.iter().all(|c| *c == b'*'))
}

/// The one entry point for what a call may do (ruling A). On the call's
/// normalized path and its method in any case:
///
/// - The connector's GraphQL path takes only a POST with no URL query and a
///   body of [`GRAPHQL_BODY_KEYS`] whose document can be read
///   (`APP_GRAPHQL_SHAPE` otherwise). A word the rule refuses is
///   `APP_CREDENTIAL_REFUSED`. A query operation is a read; a mutation,
///   subscription or anything else is the rule's `mutation`.
/// - Otherwise the first allowlisted endpoint that matches gives the class.
/// - Anything else is refused with the connector's `unlisted` copy, so an
///   alias, a credential endpoint or a new money action is never sent until
///   the catalog names it.
pub fn classify(connector: &AppConnector, call: &AppCall) -> Result<AppAction, &'static str> {
    let method = call.method.to_ascii_uppercase();
    let path = normalize_path(&call.path)?;
    if let Some(graphql) = connector
        .graphql
        .as_ref()
        .filter(|graphql| path_glob(graphql.path, &path))
    {
        if method != "POST" || !call.query.is_empty() {
            return Err(APP_GRAPHQL_SHAPE);
        }
        let tokens = graphql_document(call.body.as_ref())
            .and_then(tokens)
            .ok_or(APP_GRAPHQL_SHAPE)?;
        let refused = tokens.iter().any(|token| match token {
            Token::Word(word) => graphql
                .refused_names
                .iter()
                .any(|name| segment_match(name.as_bytes(), word.as_bytes())),
            Token::Open(_) | Token::Close(_) => false,
        });
        if refused {
            return Err(APP_CREDENTIAL_REFUSED);
        }
        return if only_queries(&tokens) {
            Ok(AppAction::Read)
        } else {
            graphql.mutation
        };
    }
    connector
        .endpoints
        .iter()
        .find(|endpoint| {
            endpoint.methods.contains(&method.as_str()) && path_glob(endpoint.path, &path)
        })
        .ok_or(connector.unlisted)
        .and_then(|endpoint| {
            if sends_refused_key(call, endpoint.refused_keys) {
                Err(APP_FIELD_REFUSED)
            } else {
                Ok(endpoint.action)
            }
        })
}

/// Whether the query or the body's top-level object names one of `keys`,
/// in any case, alone or as `key[…]` (form-style nesting).
fn sends_refused_key(call: &AppCall, keys: &[&str]) -> bool {
    let body_keys = call
        .body
        .as_ref()
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|object| object.keys());
    call.query.keys().chain(body_keys).any(|sent| {
        let sent = sent.to_ascii_lowercase();
        keys.iter().any(|key| {
            sent == *key
                || sent
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('['))
        })
    })
}

/// The only keys a GraphQL body may hold. Anything else (`doc_id`,
/// `extensions.persistedQuery`, …) could make the app run a stored document
/// the classifier never read (final review A1 M2).
pub const GRAPHQL_BODY_KEYS: [&str; 3] = ["query", "variables", "operationName"];

/// The document of a GraphQL body that holds only [`GRAPHQL_BODY_KEYS`] and
/// a string `query`.
fn graphql_document(body: Option<&Value>) -> Option<&str> {
    let object = body?.as_object()?;
    if !object
        .keys()
        .all(|key| GRAPHQL_BODY_KEYS.contains(&key.as_str()))
    {
        return None;
    }
    object.get("query")?.as_str()
}

/// What a GraphQL document does (D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphqlOperation {
    Query,
    /// A mutation or subscription, or a document that can't be read.
    Mutation,
}

/// Reads the body's `query` string: comments and string literals are
/// dropped, then each top-level definition's first word decides. `{` or
/// `query` is a query, `fragment` is skipped, and `mutation`, `subscription`
/// or anything else (unbalanced braces, a batch array, a missing query)
/// makes the whole call a [`GraphqlOperation::Mutation`].
pub fn graphql_operation(body: Option<&Value>) -> GraphqlOperation {
    let document = body
        .and_then(Value::as_object)
        .and_then(|object| object.get("query"))
        .and_then(Value::as_str);
    match document
        .and_then(tokens)
        .map(|tokens| only_queries(&tokens))
    {
        Some(true) => GraphqlOperation::Query,
        _ => GraphqlOperation::Mutation,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Word(&'a str),
    Open(u8),
    Close(u8),
}

/// Splits a document into words and brackets, dropping whitespace, commas,
/// comments, string literals and other punctuation. `None` for a string
/// that never ends.
fn tokens(document: &str) -> Option<Vec<Token<'_>>> {
    let bytes = document.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'#' => {
                while bytes.get(at).is_some_and(|c| !matches!(c, b'\n' | b'\r')) {
                    at += 1;
                }
            }
            b'"' if bytes.get(at..at + 3) == Some(b"\"\"\"") => {
                at += 3;
                loop {
                    match bytes.get(at..at + 3)? {
                        b"\"\"\"" => break,
                        [b'\\', b'"', b'"'] if bytes.get(at + 3) == Some(&b'"') => at += 4,
                        _ => at += 1,
                    }
                }
                at += 3;
            }
            b'"' => {
                at += 1;
                loop {
                    match bytes.get(at)? {
                        b'"' => break,
                        b'\\' => at += 2,
                        b'\n' | b'\r' => return None,
                        _ => at += 1,
                    }
                }
                at += 1;
            }
            b'{' | b'(' | b'[' => {
                out.push(Token::Open(byte));
                at += 1;
            }
            b'}' | b')' | b']' => {
                out.push(Token::Close(byte));
                at += 1;
            }
            _ if byte.is_ascii_alphanumeric() || byte == b'_' => {
                let start = at;
                while bytes
                    .get(at)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    at += 1;
                }
                out.push(Token::Word(document.get(start..at)?));
            }
            _ => at += 1,
        }
    }
    Some(out)
}

/// Whether every top-level definition is a query or a fragment.
fn only_queries(tokens: &[Token<'_>]) -> bool {
    let mut at = 0;
    let mut definitions = 0;
    while let Some(token) = tokens.get(at) {
        let next = match token {
            Token::Open(b'{') => skip_selection(tokens, at),
            Token::Word("query" | "fragment") => skip_definition(tokens, at + 1),
            _ => None,
        };
        let Some(next) = next else {
            return false;
        };
        at = next;
        definitions += 1;
    }
    definitions > 0
}

/// Skips a definition's name, variables and directives to its selection
/// set, then the set. Brackets inside parentheses (default values) nest
/// and must balance; only a `{` outside them starts the set.
fn skip_definition(tokens: &[Token<'_>], mut at: usize) -> Option<usize> {
    let mut depth = 0usize;
    loop {
        match tokens.get(at)? {
            Token::Open(b'{') if depth == 0 => return skip_selection(tokens, at),
            Token::Open(_) => depth += 1,
            Token::Close(_) => depth = depth.checked_sub(1)?,
            Token::Word(_) => {}
        }
        at += 1;
    }
}

/// From a `{`, the index after its matching `}`.
fn skip_selection(tokens: &[Token<'_>], mut at: usize) -> Option<usize> {
    let mut depth = 0usize;
    loop {
        match tokens.get(at)? {
            Token::Open(b'{') => depth += 1,
            Token::Close(b'}') => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
        at += 1;
    }
}

#[cfg(test)]
mod tests;
