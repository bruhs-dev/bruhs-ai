//! Project folder layout for the native thread sidebar.
use super::*;

fn default_true() -> bool {
    true
}

/// Experimental feature switches shown in Settings → Labs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LabsFlags {
    #[serde(default = "default_true")]
    pub guest_links: bool,
    pub simlock_hosts: bool,
}

impl Default for LabsFlags {
    fn default() -> Self {
        Self {
            guest_links: true,
            simlock_hosts: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Folders {
    pub enabled: bool,
    pub two_lines: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub collapsed: std::collections::BTreeSet<String>,
}

pub(super) fn folder<'a>(thread: &'a DesktopThread, cx: &'a App) -> &'a str {
    let chat = thread.chat.read(cx);
    if let Some(root) = chat
        .scratch_folder()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::to_str)
    {
        root
    } else if chat.project_scoped || !thread.project_name.is_empty() {
        chat.settings_project_path()
    } else {
        ""
    }
}

#[cfg(target_os = "macos")]
const WORKTREE_REUSE: &str = "Reuse worktree files";

#[cfg(target_os = "macos")]
#[derive(Default)]
pub(super) struct WorktreeReuse {
    enabled: bool,
    saving: bool,
    error: Option<String>,
}

#[cfg(target_os = "macos")]
impl WorktreeReuse {
    pub(super) fn refresh(&mut self) {
        if !self.saving {
            self.enabled = bruhs_core::git::checkout_cache::enabled();
            self.error = None;
        }
    }
}

impl Workspace {
    #[cfg(target_os = "macos")]
    fn toggle_worktree_reuse(&mut self, cx: &mut Context<'_, Self>) {
        if self.worktree_reuse.saving {
            return;
        }
        let enabled = !self.worktree_reuse.enabled;
        self.worktree_reuse.saving = true;
        self.worktree_reuse.error = None;
        let save = crate::app_state::spawn_tokio(
            cx,
            bruhs_core::git::checkout_cache::set_enabled(enabled),
        );
        cx.spawn(async move |this, cx| {
            let result = save.await;
            let _ = this.update(cx, |this, cx| {
                let reuse = &mut this.worktree_reuse;
                reuse.saving = false;
                match result {
                    Ok(()) => reuse.enabled = enabled,
                    Err(error) => {
                        reuse.enabled = bruhs_core::git::checkout_cache::enabled();
                        reuse.error =
                            Some(format!("Could not change worktree file reuse. {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn labs_rows(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut rows = vec![self.settings_row(
            "labs-guest-links",
            "Guest links",
            "Guests can follow a thread in their browser. You approve their messages.",
            settings_ui::switch(
                "labs-enable-guest-links",
                self.labs_flags.guest_links,
                false,
                "Guest links",
                cx,
                |this, _, cx| {
                    this.labs_flags.guest_links = !this.labs_flags.guest_links;
                    this.sync_linked_labs_flags(cx);
                    this.persist_and_notify(cx);
                },
            ),
        )];
        rows.push(self.settings_row(
            "labs-suggest-next",
            "Suggest next prompt",
            "Press Tab to accept a suggested follow-up.",
            settings_ui::switch(
                "labs-enable-suggestions",
                self.task_models.prompt_suggestions,
                false,
                "Suggest next prompt",
                cx,
                |this, _, cx| {
                    this.set_task_models(cx, |models| {
                        models.prompt_suggestions = !models.prompt_suggestions
                    });
                },
            ),
        ));
        rows.push(
            self.settings_row(
                "labs-simlock-hosts",
                "Simlock device hosts",
                "Lease simulators and emulators from your Simlock pool.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.labs_flags.simlock_hosts, |row| {
                        let label = if self.device_preferences.simlock_hosts.is_empty() {
                            "Set up hosts"
                        } else {
                            "Manage hosts"
                        };
                        row.child(on_press_view(
                            web_button(
                                "labs-set-up-simlock-hosts",
                                WebButtonVariant::Ghost,
                                WebButtonSize::Default,
                                ButtonState::Enabled,
                            )
                            .debug_selector(|| "labs-set-up-simlock-hosts".into())
                            .aria_label(format!("{label} in Devices"))
                            .child(label)
                            .child(
                                svg()
                                    .path(bruhs_ui::icons::CHEVRON_RIGHT)
                                    .size(px(theme::ICON_XS_PX)),
                            ),
                            cx,
                            |this, _, cx| {
                                this.set_settings_section(SettingsSection::Devices, cx);
                                this.reveal_settings_row("settings-simlock-hosts".into(), cx);
                            },
                        ))
                    })
                    .child(settings_ui::switch(
                        "labs-enable-simlock-hosts",
                        self.labs_flags.simlock_hosts,
                        false,
                        "Simlock device hosts",
                        cx,
                        |this, _, cx| {
                            this.labs_flags.simlock_hosts = !this.labs_flags.simlock_hosts;
                            this.persist_and_notify(cx);
                        },
                    ))
                    .into_any_element(),
            ),
        );
        #[cfg(target_os = "macos")]
        rows.push(self.settings_row(
            "labs-worktree-reuse",
            WORKTREE_REUSE,
            self.worktree_reuse.error.clone().unwrap_or_else(|| {
                "New worktrees start as copies of files Bruhs already checked out. \
                     Turning this off deletes the copies."
                    .to_owned()
            }),
            settings_ui::switch(
                "labs-toggle-worktree-reuse",
                self.worktree_reuse.enabled,
                self.worktree_reuse.saving,
                WORKTREE_REUSE,
                cx,
                |this, _, cx| this.toggle_worktree_reuse(cx),
            ),
        ));
        rows
    }
}

#[cfg(test)]
mod tests;
