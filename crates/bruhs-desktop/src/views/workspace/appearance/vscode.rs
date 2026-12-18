//! VS Code color themes, read through `bruhs_models::theme::vscode`.
use super::library::{reference, ThemeFile};
use bruhs_models::theme::vscode;
use serde_json::Value;

pub(super) use vscode::{display_name, recognizes};

pub(super) fn convert(value: &Value) -> Result<ThemeFile, String> {
    vscode::convert(value, reference)
}

pub(super) fn from_workbench<'a>(
    name: String,
    kind: &str,
    color: impl Fn(&str) -> Option<&'a str>,
) -> Result<ThemeFile, String> {
    vscode::from_workbench(name, kind, color, reference)
}

#[cfg(test)]
mod tests;
