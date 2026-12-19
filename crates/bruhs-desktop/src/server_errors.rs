//! Plain wording for local server failures shown in Settings.

/// Convert raw HTTP transport errors into a concise offline notice for Settings rows.
pub fn friendly(error: &impl std::fmt::Display) -> String {
    let raw = error.to_string();
    let lower = raw.to_ascii_lowercase();
    if lower.contains("error sending request")
        || lower.contains("connection refused")
        || lower.contains("failed to connect")
        || lower.contains("could not connect")
    {
        "Local server unavailable.".to_owned()
    } else {
        raw
    }
}
