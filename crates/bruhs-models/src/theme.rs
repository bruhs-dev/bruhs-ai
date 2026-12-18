//! Bruhs custom themes: the roles a theme sets, its file format, how
//! missing roles are derived, how VS Code themes map onto it, and the
//! one-way migration from the earlier format.
//!
//! Pure and I/O-free so every client (the desktop, Peel) reads and writes
//! the same files. Color values stay CSS literals in files; [`resolve`]
//! turns a mode's tokens into the native palette, and each role's
//! [`Role::css_variable`] is what a theme's own stylesheet reads.
//!
//! - [`role`]: the vocabulary, grouped as the editor shows it.
//! - [`document`]: the file envelope, validation and reading.
//! - [`mod@derive`]: the design system rules that fill in missing roles.
//! - [`vscode`]: VS Code workbench colors, one documented pairing per role.
//! - [`legacy`]: reading files in the earlier format, and its CSS aliases.

pub mod color;
pub mod derive;
pub mod document;
pub mod legacy;
pub mod role;
pub mod vscode;

#[cfg(test)]
mod tests;

pub use derive::derive;
pub use document::{
    identifier, parse_tokens, reserved, resolve, Collection, Loaded, Theme, Tokens, FORMAT_KEY,
    FORMAT_VERSION,
};
pub use role::{Group, Role, Slot, CSS_PREFIX};

use serde::{Deserialize, Serialize};

/// A theme mode. Files key their token sets by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    pub const ALL: [Self; 2] = [Self::Light, Self::Dark];
}

/// A native palette: five tone steps, six ink levels and six accent steps,
/// as `0xRRGGBB`, in the order of the Bruhs design tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ramps {
    pub surface: [u32; 5],
    pub text: [u32; 6],
    pub accent: [u32; 6],
}
