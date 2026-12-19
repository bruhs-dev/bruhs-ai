//! Read only the live launcher's capture settings. Never treat an imported
//! workspace or a Peel recovery file as authorization to use a service.
use crate::{
    snapshots,
    voice_capture::{Destination, DictationPreferences},
};
use bruhs_models::{agent::AgentProvider, logic::prompt_suggestion::default_suggestion_model};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub current_model: Option<String>,
    pub appearance: Option<serde_json::Value>,
    pub custom_themes: Option<serde_json::Value>,
    pub thread_notifications: Option<serde_json::Value>,
    pub maintenance: Option<Maintenance>,
    pub keybindings: Vec<bruhs_models::logic::keybindings::Keybinding>,
    pub keybinding_schema: u8,
    pub snapshots: Option<snapshots::Preferences>,
    pub dictation_prefs: Option<DictationPreferences>,
    pub project_start_folder: Option<String>,
    text_generation_model: Option<String>,
    project_defaults: BTreeMap<String, Project>,
}

#[derive(Deserialize)]
pub struct Maintenance {
    #[serde(default)]
    pub retention_days: u16,
    #[serde(default)]
    pub auto_pull: bool,
}

#[derive(Deserialize)]
struct Project {
    text_generation_model: Option<String>,
}

impl Preferences {
    /// Read the desktop profile without writing it or importing its threads.
    pub fn load() -> Self {
        let Some(path) = bruhs_core::delivery::writer::desktop_state_file() else {
            return Self::unavailable();
        };
        Self::read(&path).unwrap_or_else(|_| Self::unavailable())
    }

    fn read(path: &Path) -> io::Result<Self> {
        bruhs_os::state_file::reject_non_file(path)?;
        let contents = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        Ok(serde_json::from_slice(&contents)?)
    }

    fn unavailable() -> Self {
        eprintln!("Could not read desktop settings. Dictation is off for this window.");
        Self {
            dictation_prefs: Some(DictationPreferences {
                destination: Destination::Off,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    pub fn text_model(&self, project: Option<&str>, active: &str) -> String {
        match project
            .and_then(|path| self.project_defaults.get(path))
            .and_then(|project| project.text_generation_model.as_deref())
            .or(self.text_generation_model.as_deref())
        {
            None | Some("automatic") => {
                default_suggestion_model(AgentProvider::for_model(active)).to_owned()
            }
            Some(model) => model.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_preferences_match_project_overrides_and_desktop_defaults() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let path = root.path().join("desktop-state.json");
        let empty = Preferences::read(&path).unwrap();
        assert!(empty.appearance.is_none());
        assert!(empty.dictation_prefs.is_none());
        let model = "claude-sonnet-4-6";
        let automatic = default_suggestion_model(AgentProvider::for_model(model));
        assert_eq!(empty.text_model(None, model), automatic);
        let mut snapshot: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/workspace-state-2026-10-03.json"
        ))
        .unwrap();
        snapshot["text_generation_model"] = "local".into();
        snapshot["project_defaults"] = serde_json::json!({
            "current": {"text_generation_model": "automatic"},
            "second": {"text_generation_model": "other"},
            "inherited": {"model": "codex/fixture"}
        });
        let bytes = serde_json::to_vec(&snapshot).unwrap();
        fs::write(&path, &bytes).unwrap();
        let prefs = Preferences::read(&path).unwrap();
        assert_eq!(prefs.text_model(Some("current"), model), automatic);
        assert_eq!(prefs.text_model(Some("second"), model), "other");
        assert_eq!(prefs.text_model(Some("inherited"), model), "local");
        assert_eq!(prefs.text_model(None, model), "local");
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn capture_preferences_read_the_code_settings_peel_imports() {
        let prefs: Preferences = serde_json::from_value(serde_json::json!({
            "project_start_folder": "~/src",
            "maintenance": {"retention_days": 30, "auto_pull": true, "fetch_seconds": 600}
        }))
        .unwrap();
        assert_eq!(prefs.project_start_folder.as_deref(), Some("~/src"));
        let maintenance = prefs.maintenance.unwrap();
        assert!(maintenance.auto_pull);
        assert_eq!(maintenance.retention_days, 30);
        let prefs: Preferences =
            serde_json::from_value(serde_json::json!({"maintenance": {}})).unwrap();
        assert!(prefs.project_start_folder.is_none());
        assert!(!prefs.maintenance.unwrap().auto_pull);
    }

    #[test]
    fn capture_preferences_keep_model_and_dictation_with_valid_or_malformed_appearance() {
        for appearance in [
            serde_json::json!({"scheme": "light", "light_theme": "grove", "dark_theme": "ocean"}),
            serde_json::json!({"scheme": 42, "dark_theme": false}),
            serde_json::json!("invalid"),
        ] {
            let prefs: Preferences = serde_json::from_value(serde_json::json!({
                "appearance": appearance,
                "custom_themes": {"dark":"night","themes":[]},
                "thread_notifications": {"mode": "sound", "in_app": false},
                "current_model": "claude-sonnet-4-6",
                "dictation_prefs": {"destination": "compatible"}
            }))
            .unwrap();
            assert_eq!(prefs.appearance, Some(appearance));
            assert_eq!(prefs.custom_themes.unwrap()["dark"], "night");
            assert_eq!(
                prefs.thread_notifications,
                Some(serde_json::json!({"mode": "sound", "in_app": false}))
            );
            assert_eq!(prefs.current_model.as_deref(), Some("claude-sonnet-4-6"));
            assert_eq!(
                prefs.dictation_prefs.unwrap().destination,
                Destination::Compatible
            );
        }
    }

    #[test]
    fn capture_preferences_reject_malformed_or_non_file_profiles() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let path = root.path().join("desktop-state.json");
        assert!(Preferences::read(root.path()).is_err());
        fs::write(&path, b"{").unwrap();
        assert!(Preferences::read(&path).is_err());
        #[cfg(unix)]
        {
            let link = root.path().join("link.json");
            fs::write(&path, b"{}").unwrap();
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(Preferences::read(&link).is_err());
        }
    }
}
