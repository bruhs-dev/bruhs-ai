use super::{automations, logging, paths};
use bruhs_desktop::capture_preferences::Preferences;
use bruhs_peel::chat::MaintenanceHost;
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
use std::time::SystemTime;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

impl MaintenanceHost for Host {
    fn prevent_idle_sleep(&self) -> Box<dyn FnOnce()> {
        let process = NSProcessInfo::processInfo();
        let token = process.beginActivityWithOptions_reason(
            NSActivityOptions::IdleSystemSleepDisabled,
            &NSString::from_str("bruhs agent turn"),
        );
        Box::new(move || {
            // SAFETY: This single-use closure consumes the matching process activity token.
            unsafe { process.endActivity(&token) };
        })
    }

    fn worktree_reuse(&self, enabled: Option<bool>) -> Result<bool, String> {
        use bruhs_core::git::checkout_cache;
        if let Some(on) = enabled {
            self.0
                .block_on(checkout_cache::set_enabled(on))
                .map_err(|_| {
                    "Couldn’t change worktree file reuse. Check the cache folder and retry."
                })?;
        }
        Ok(checkout_cache::enabled())
    }

    fn capture_retention(&self, days: Option<u16>) -> Result<u16, String> {
        self.0
            .block_on(automations::owner()?.browser_capture_retention(days))
            .map_err(|_| {
                "Couldn’t update browser capture settings. Check the local service and retry."
                    .into()
            })
    }

    fn cleanup(&self, logs: u16, captures: u16) -> Result<String, String> {
        let mut result = Vec::new();
        if logs > 0 {
            let saved = Preferences::load().maintenance.map(|p| p.retention_days);
            result.push(if saved != Some(logs) {
                "The saved retention period differs. Logs were left unchanged.".to_string()
            } else {
                match paths::log_dir()
                    .map(|dir| logging::prune_rotated_log(&dir, logs, SystemTime::now()))
                {
                    Some(Ok(true)) => "Deleted one expired desktop log.",
                    Some(Ok(false)) => "No expired logs.",
                    Some(Err(_)) | None => "Couldn’t check the rotated log.",
                }
                .to_string()
            });
        }
        if captures > 0 {
            let count = automations::owner().ok().and_then(|client| {
                self.0.block_on(async {
                    if client.browser_capture_retention(None).await.ok()? != captures {
                        return None;
                    }
                    client.prune_browser_captures().await.ok()
                })
            });
            result.push(match count {
                Some(0) => "No expired browser captures.".to_string(),
                Some(1) => "Deleted one expired browser capture.".to_string(),
                Some(n) => format!("Deleted {n} expired browser captures."),
                None => "Couldn’t confirm capture cleanup. Check the service and retention period."
                    .to_string(),
            });
        }
        Ok(result.join(" "))
    }
}
