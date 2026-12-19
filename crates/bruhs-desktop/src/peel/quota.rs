use bruhs_models::agent::AgentProvider;
use bruhs_peel::chat::{QuotaHost, QuotaPreferences};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tokio::runtime::Handle;

pub(super) struct Host {
    pub(super) runtime: Handle,
    pub(super) state: Option<PathBuf>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Saved {
    quota_prefs: Option<QuotaPreferences>,
    project_defaults: HashMap<String, Folder>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Folder {
    snooze_limited: Option<bool>,
    resume_limited: Option<bool>,
}

fn preferences(bytes: &[u8], project: &Path) -> QuotaPreferences {
    let saved: Saved = serde_json::from_slice(bytes).unwrap_or_default();
    let base = saved.quota_prefs.unwrap_or_default();
    let folder = project
        .to_str()
        .and_then(|path| saved.project_defaults.get(path));
    QuotaPreferences {
        snooze: folder.and_then(|f| f.snooze_limited).unwrap_or(base.snooze),
        resume: folder.and_then(|f| f.resume_limited).unwrap_or(base.resume),
    }
}

impl QuotaHost for Host {
    fn preferences(&self, project: &Path) -> QuotaPreferences {
        self.state
            .as_deref()
            .and_then(|path| std::fs::read(path).ok())
            .map(|bytes| preferences(&bytes, project))
            .unwrap_or_default()
    }

    fn reset(&self, provider: AgentProvider) -> Option<i64> {
        self.runtime
            .block_on(bruhs_core::coordination::provider_quota_reset(
                provider.as_str(),
            ))
            .ok()
            .flatten()
            .map(|at| at.as_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_preferences_follow_the_desktop_settings_and_folder_overrides() {
        let saved = br#"{"threads":[],"quota_prefs":{"snooze":true},
            "project_defaults":{"/work/a":{"resume_limited":true,"snooze_limited":false},
            "/work/b":{"model":"codex/x"}}}"#;
        let at = |path: &str| preferences(saved, Path::new(path));
        assert_eq!(
            at("/work/a"),
            QuotaPreferences {
                snooze: false,
                resume: true
            }
        );
        assert_eq!(
            at("/work/b"),
            QuotaPreferences {
                snooze: true,
                resume: false
            }
        );
        assert_eq!(
            preferences(br#"{"threads":[]}"#, Path::new("/work/a")),
            QuotaPreferences::default()
        );
        assert_eq!(
            preferences(b"not json", Path::new("/work/a")),
            QuotaPreferences::default()
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let missing = Host {
            runtime: runtime.handle().clone(),
            state: Some(PathBuf::from("/nonexistent/desktop-state.json")),
        };
        assert_eq!(
            missing.preferences(Path::new("/work/a")),
            QuotaPreferences::default()
        );
    }
}
