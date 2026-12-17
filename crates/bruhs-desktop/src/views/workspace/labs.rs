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

/// The "Reuse worktree files" switch. The setting lives in bruhs-core so the
/// task host reads the same choice.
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
mod tests {
    use super::Workspace;
    #[gpui::test]
    fn collapsing_a_checkout_keeps_other_folders_visible_and_search_reveals_matches(
        cx: &mut gpui::TestAppContext,
    ) {
        let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
        assert!(cx.debug_bounds("desktop-sidebar-view").is_none());
        workspace.update_in(cx, |w, window, cx| {
            w.open_settings(&super::super::OpenSettings, window, cx);
        });
        cx.run_until_parked();
        assert!(cx
            .debug_bounds("desktop-settings-row-sidebar-view")
            .is_none());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        workspace.update_in(cx, |w, window, cx| {
            w.labs_sidebar.enabled = true;
            w.labs_sidebar.two_lines = true;
            let t = Workspace::create_thread_with_title(
                "Alpha".into(),
                "/other/alpha".into(),
                w.current_model.clone(),
                w.permission_mode,
                "Second alpha",
                window,
                cx,
            );
            w.threads.push(t);
            cx.notify();
        });
        cx.run_until_parked();
        for selector in [
            "desktop-sidebar-folder-/tmp/alpha",
            "desktop-sidebar-folder-/other/alpha",
        ] {
            assert!(cx.debug_bounds(selector).is_some());
        }
        let button = cx
            .debug_bounds("desktop-sidebar-folder-/tmp/alpha")
            .unwrap();
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        workspace.update_in(cx, |w, window, cx| {
            assert!(w.snapshot(cx).labs_sidebar.collapsed.contains("/tmp/alpha"));
            assert!(!w.labs_sidebar.collapsed.contains("/other/alpha"));
            w.sidebar_search
                .update(cx, |input, cx| input.set_value("Alpha session", window, cx));
            cx.notify();
        });
        cx.run_until_parked();
        workspace.update_in(cx, |w, _, cx| {
            let (_, id) = w
                .threads
                .iter()
                .enumerate()
                .find(|(_, t)| t.project_path == "/tmp/alpha")
                .unwrap();
            assert!(w
                .sidebar_viewport
                .borrow()
                .row_targets(id.chat.entity_id())
                .is_some());
            assert!(w.labs_sidebar.collapsed.contains("/tmp/alpha"));
            assert!(w.sidebar_search.read(cx).value().contains("Alpha"));
        });
    }

    #[gpui::test]
    fn set_up_shows_while_a_lab_is_on_and_opens_its_page(cx: &mut gpui::TestAppContext) {
        use super::super::SettingsSection;
        let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
        workspace.update_in(cx, |w, window, cx| {
            w.labs_flags.simlock_hosts = false;
            w.open_settings(&super::super::OpenSettings, window, cx);
            w.set_settings_section(SettingsSection::Labs, cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("labs-set-up-simlock-hosts").is_none());
        workspace.update(cx, |w, cx| {
            w.labs_flags.simlock_hosts = true;
            cx.notify();
        });
        cx.run_until_parked();
        let set_up = cx
            .debug_bounds("labs-set-up-simlock-hosts")
            .expect("Set up beside the switch that is on");
        cx.simulate_click(set_up.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        workspace.update(cx, |w, _| {
            assert_eq!(w.settings_section, SettingsSection::Devices);
            assert!(w.settings_search_anchor.is_some());
        });
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn labs_search_finds_the_worktree_file_reuse_switch(cx: &mut gpui::TestAppContext) {
        use super::super::SettingsSection;
        let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
        workspace.update_in(cx, |w, window, cx| {
            w.open_settings(&super::super::OpenSettings, window, cx);
            w.settings_search.update(cx, |input, cx| {
                input.set_value("reuse worktree files", window, cx)
            });
            w.refresh_settings_search(cx);
            assert!(!w.settings_search_results.is_empty());
            w.open_settings_hit(0, window, cx);
            assert_eq!(w.settings_section, SettingsSection::Labs);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("labs-toggle-worktree-reuse").is_some());
    }
}
