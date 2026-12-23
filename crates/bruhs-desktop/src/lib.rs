//! Desktop services shared between the shipping and Peel renderers.
pub mod acp_models;
pub mod auth;
pub mod background_tasks;
#[cfg(any(feature = "gpui", feature = "peel-client"))]
pub mod capture_preferences;
#[cfg(any(feature = "gpui", feature = "peel-client"))]
pub mod notices;
#[cfg(any(feature = "gpui", feature = "peel-client"))]
pub mod phone_access;
#[cfg(any(feature = "gpui", feature = "peel-client"))]
pub mod power;
#[cfg(any(feature = "gpui", feature = "peel-client"))]
pub mod resources;
pub mod server_errors;
pub mod snapshots;
pub mod turn;
#[cfg(any(feature = "gpui", feature = "peel-client"))]
pub mod voice_capture;
