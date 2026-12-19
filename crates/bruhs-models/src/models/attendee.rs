use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EventSource {
    #[default]
    Local,
    Google,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AttendeeResponse {
    #[default]
    NeedsAction,
    Declined,
    Tentative,
    Accepted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventAttendee {
    pub email: String,
    pub display_name: Option<String>,
    #[serde(default)]
    pub response_status: AttendeeResponse,
    #[serde(default)]
    pub organizer: bool,
    /// True when this attendee is the connected user. Renamed on the wire
    /// to avoid the Rust `self` keyword on the field.
    #[serde(default, rename = "is_self")]
    pub self_: bool,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConferencingLink {
    /// Lowercase snake_case provider tag: `"google_meet"`, `"zoom"`,
    /// `"teams"`, `"other"`.
    pub provider: String,
    pub url: String,
}

#[cfg(test)]
mod tests;
