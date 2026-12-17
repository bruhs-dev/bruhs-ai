//! Edit the host's managed worktree folder from the native workspace.
use super::*;
use bruhs_core::worktrees::locations;
pub(super) use bruhs_core::worktrees::retention::DeletedCheckout;
use bruhs_models::coordination::worktree::KeepWhen;

pub(super) use bruhs_models::coordination::worktree::{
    CleanupMode, ScratchCleanup, WorktreeRetention,
};
pub(super) mod retention;
mod scoped;
use scoped::WorktreeSetting;

pub(super) struct CleanupTarget {
    pub path: String,
    pub branch: Option<String>,
    pub thread_id: String,
    project: PathBuf,
    pub keep: KeepWhen,
}

impl CleanupTarget {
    pub(super) fn new(
        thread_id: &str,
        project: &str,
        path: Option<String>,
        branch: Option<String>,
        keep: KeepWhen,
    ) -> Option<Self> {
        let path = path?;
        if branch.is_none()
            && !bruhs_core::worktrees::scratch::is_managed_path(std::path::Path::new(&path))
        {
            return None;
        }
        Some(Self {
            path,
            branch,
            keep,
            thread_id: thread_id.to_owned(),
            project: project.into(),
        })
    }
}

impl Workspace {
    pub(super) fn worktree_location_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        const BROWSE: &str = "settings-browse-worktree-location";
        const COPY: &str = "settings-copy-worktree-location";
        let path = self
            .worktree_location
            .as_ref()
            .map(|p| p.display().to_string());
        let label = path.clone().unwrap_or_else(|| {
            if self.location_busy {
                "Loading…"
            } else {
                "Choose folder"
            }
            .to_owned()
        });
        let browse = web_button(
            BROWSE,
            WebButtonVariant::Outline,
            WebButtonSize::Small,
            ButtonState::disabled_if(self.location_busy),
        )
        .debug_selector(|| BROWSE.into())
        .aria_label(format!("Choose worktree folder, {label}"))
        .min_w_0()
        .flex_1()
        .gap_2()
        .child(
            div()
                .min_w_0()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .child(label),
        )
        .child(
            svg()
                .path(bruhs_ui::icons::FOLDER)
                .flex_none()
                .size(px(theme::ICON_PX))
                .text_color(theme::rambutan_400()),
        )
        .when_some(path.clone(), |button, path| {
            button.tooltip(move |window, cx| {
                bruhs_ui::tooltip::Tooltip::new(path.clone()).build(window, cx)
            })
        });
        let control = div()
            .w(px(400.))
            .max_w_full()
            .flex()
            .items_center()
            .gap_1()
            .child(on_press_view(browse, cx, |this, _, cx| {
                this.choose_worktree_location(cx)
            }))
            .when_some(path, |control, path| {
                control.child(updates_ui::copy_button(
                    COPY,
                    path,
                    "Copy worktree path",
                    self.updates.read(cx).copied.is_shown(COPY),
                    cx,
                ))
            });
        self.settings_row(
            "settings-worktree-location",
            "Worktree folder",
            self.location_error.clone().unwrap_or_default(),
            control.into_any_element(),
        )
    }

    fn choose_worktree_location(&mut self, cx: &mut Context<'_, Self>) {
        if self.location_busy {
            return;
        }
        self.location_busy = true;
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose where to store worktrees".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picker
                .await
                .map_err(|_| ())
                .and_then(|result| result.map_err(|_| ()))
                .map(|paths| paths.and_then(|paths| paths.into_iter().next()));
            let _ = this.update(cx, |this, cx| match picked {
                Ok(Some(path)) => {
                    let request =
                        cx.background_spawn(async move { locations::choose_folder(&path) });
                    this.show_worktree_location_result(request, cx);
                }
                Ok(None) => {
                    this.location_busy = false;
                    cx.notify();
                }
                Err(()) => {
                    this.location_busy = false;
                    this.location_error = Some("Could not open the folder picker.".into());
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn read_worktree_location(&mut self, cx: &mut Context<'_, Self>) {
        if self.location_busy {
            return;
        }
        self.location_busy = true;
        let request = cx.background_spawn(async { locations::active() });
        self.show_worktree_location_result(request, cx);
    }

    fn show_worktree_location_result(
        &mut self,
        request: Task<std::io::Result<PathBuf>>,
        cx: &mut Context<'_, Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                this.location_busy = false;
                match result {
                    Ok(path) => {
                        this.worktree_location = Some(path);
                        this.location_error = None;
                    }
                    Err(error) => this.location_error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Workspace {
    pub(super) fn settings_advanced_button(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        // Advanced is the last row until its fields are expanded.
        self.settings_disclosure_button(id, "Advanced", label, cx)
            .rounded(px(0.))
            .when(!self.show_settings_advanced(id), |el| {
                el.rounded_b(px(settings_page_ui::SETTINGS_CARD_RADIUS_PX) - gpui::px(1.))
            })
            .into_any_element()
    }

    pub(super) fn settings_disclosure_button(
        &self,
        id: &'static str,
        text: &'static str,
        label: &'static str,
        cx: &Context<'_, Self>,
    ) -> bruhs_ui::press::Control {
        let expanded = self.settings_advanced.contains(id);
        let language = self.ui_language();
        // Theme `disclosure` summary: caret before the words, turning as it opens.
        let button = bruhs_ui::disclosure::disclosure_summary(
            id,
            language.text(label),
            expanded,
            bruhs_ui::press::Interactivity::Enabled,
        )
        .w_full()
        .px(px(15.))
        // A full-width row in a card: hovered rows take `fill-hover`.
        .hover(|el| el.bg(theme::fill_hover()))
        .child(bruhs_ui::disclosure::DisclosureCaret::new(
            format!("{id}-caret"),
            expanded,
        ))
        .child(language.text(text));
        on_press_view(button, cx, move |this, _, cx| {
            if !this.settings_advanced.remove(id) {
                this.settings_advanced.insert(id);
            }
            this.set_settings_open_dropdown(None);
            cx.notify();
        })
    }

    pub(super) fn show_settings_advanced(&self, id: &'static str) -> bool {
        self.settings_advanced.contains(id) || self.settings_search_inventory.borrow().is_some()
    }

    pub(super) fn worktree_settings(&self, cx: &Context<'_, Self>) -> AnyElement {
        let scoped = !self.settings_project_scope.is_empty();
        let mut creation = Vec::new();
        if !scoped {
            creation.push(self.worktree_location_row(cx));
        }
        creation.push(self.scoped_switch_row(
            ScopedSwitch::Remote,
            "settings-worktree-remote",
            "desktop-settings-row-worktree-remote",
            "Start from remote",
            "Branch from the latest upstream commit when available.",
            self.worktree_prefs.start_from_remote,
            cx,
        ));
        creation.push(self.settings_advanced_button(
            "worktree-creation-advanced",
            "Advanced creation settings",
            cx,
        ));
        if self.show_settings_advanced("worktree-creation-advanced") {
            creation.push(self.submodule_setting(cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .when_some(
                self.optional_project_scope_row("Apply settings to", cx),
                |page, scope| page.child(self.settings_card("", "", vec![scope])),
            )
            .child(self.settings_card("Creation", "", creation))
            .child(self.settings_card("Branches", "", self.branch_naming_rows(cx)))
            .child(self.settings_card("Cleanup", "", self.worktree_cleanup_rows(cx)))
            .into_any_element()
    }

    fn project_cleanup_mode(&self, project: &str) -> Option<CleanupMode> {
        self.project_defaults.get(project)?.worktree_cleanup_mode()
    }
    pub(super) fn cleanup_rules(&self, project: &str) -> (bool, KeepWhen) {
        let inherited = (self.cleanup_deleted_worktrees, self.cleanup_keep_when);
        match self.project_cleanup_mode(project) {
            None => inherited,
            Some(CleanupMode::Off) => (false, inherited.1),
            Some(CleanupMode::Custom) => {
                let p = &self.project_defaults[project];
                (
                    p.cleanup_deleted_worktrees.unwrap_or(inherited.0),
                    p.cleanup_keep_when.unwrap_or(inherited.1),
                )
            }
        }
    }

    pub(super) fn deleted_checkout(&self, t: &DesktopThread, cx: &App) -> Option<CleanupTarget> {
        let chat = t.chat.read(cx);
        let (enabled, keep) = self.cleanup_rules(chat.settings_project_path());
        if !enabled
            || chat.is_streaming
            || chat.handoff_pending
            || chat.has_pending_permission()
            || !chat.prompt_queue.for_thread(&t.id).is_empty()
        {
            return None;
        }
        CleanupTarget::new(
            &t.id,
            chat.settings_project_path(),
            chat.worktree_path.clone(),
            t.branch.clone(),
            keep,
        )
    }
    pub(super) fn cleanup_deleted_checkout(
        &mut self,
        checkout: CleanupTarget,
        cx: &mut Context<'_, Self>,
    ) {
        let CleanupTarget {
            path,
            branch,
            keep,
            thread_id,
            project,
        } = checkout;
        let target = bruhs_core::worktrees::resolve(std::path::Path::new(&path));
        let shared = self
            .threads
            .iter()
            .flat_map(|t| {
                let chat = t.chat.read(cx);
                std::iter::once(chat.project_path.as_str()).chain(chat.worktree_path.as_deref())
            })
            .chain(
                self.archived_threads
                    .iter()
                    .flat_map(|t| t.checkout_paths(cx)),
            )
            .filter(|path| !path.is_empty())
            .any(|other| {
                bruhs_core::worktrees::resolve(std::path::Path::new(other)).starts_with(&target)
            });
        if shared {
            self.worktree_cleanup_status =
                Some("Another thread uses this folder. It was kept.".into());
            return;
        }
        if let Some(branch) = branch {
            let Some(entry) = DeletedCheckout::capture(
                &thread_id,
                std::path::Path::new(&path),
                &project,
                branch,
                keep,
            ) else {
                self.worktree_cleanup_status = Some(
                    "The checkout could not be verified. Review its folder in Worktrees.".into(),
                );
                return;
            };
            let start = self.pending_worktree_cleanups.is_empty();
            self.pending_worktree_cleanups.push(entry);
            if start {
                self.watch_checkout_cleanup(cx);
            }
        } else if let Ok(id) = bruhs_models::ids::ThreadId::try_from(thread_id.as_str()) {
            self.pending_scratch_cleanups.push(ScratchCleanup {
                thread_id: id,
                path,
                keep_when: keep,
            });
        }
    }

    pub(super) fn watch_checkout_cleanup(&mut self, cx: &mut Context<'_, Self>) {
        if self.pending_worktree_cleanups.is_empty() {
            return;
        }
        self.worktree_cleanup_status = Some("Checkout cleanup is waiting for the host.".into());
        #[cfg(not(test))]
        let file = crate::paths::desktop_state_file();
        #[cfg(test)]
        let file = self.persistence_test_path.clone();
        let Some(file) = file else { return };
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(5))
                .await;
            let path = file.clone();
            let results = cx
                .background_spawn(async move {
                    bruhs_core::worktrees::retention::cleanup_results(&path)
                })
                .await;
            let Ok(waiting) = this.update(cx, |this, cx| {
                if let Ok(results) = results {
                    let mut changed = false;
                    for outcome in results {
                        if !this.pending_worktree_cleanups.contains(&outcome.request) {
                            continue;
                        }
                        this.worktree_cleanup_status =
                            Some(format!("{} · {}", outcome.request.branch, outcome.message));
                        if outcome.finished {
                            this.pending_worktree_cleanups
                                .retain(|r| r != &outcome.request);
                            changed = true;
                        }
                    }
                    if changed {
                        this.persist(cx);
                    }
                    cx.notify();
                }
                !this.pending_worktree_cleanups.is_empty()
            }) else {
                return;
            };
            if !waiting {
                return;
            }
        })
        .detach();
    }

    pub(super) fn dispatch_saved_scratch(
        &mut self,
        saved: Vec<ScratchCleanup>,
        cx: &mut Context<'_, Self>,
    ) {
        for entry in saved {
            if self.pending_scratch_cleanups.contains(&entry)
                && self
                    .dispatched_scratch_cleanups
                    .insert(entry.thread_id.to_string())
            {
                self.send_scratch_cleanup(entry, cx);
            }
        }
    }

    fn send_scratch_cleanup(&mut self, checkout: ScratchCleanup, cx: &mut Context<'_, Self>) {
        let deleted = checkout.thread_id.to_string();
        let work = crate::app_state::spawn_tokio(cx, async move {
            crate::server_client::ServerClient::workbench_client()
                .clean_deleted_scratch(&checkout)
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if result.is_ok()
                    || result
                        .as_ref()
                        .is_err_and(|e| e.conflict_message().is_some())
                {
                    this.pending_scratch_cleanups
                        .retain(|r| r.thread_id.as_str() != deleted);
                    this.dispatched_scratch_cleanups.remove(&deleted);
                    this.persist(cx);
                }
                this.worktree_cleanup_status = Some(match result {
                    Ok(()) => "The unused scratch folder was removed.".into(),
                    Err(e) if e.is_transport() => {
                        "Scratch cleanup is pending until the host is available.".into()
                    }
                    Err(e) => {
                        let reason = e.conflict_message().unwrap_or_else(|| e.to_string());
                        format!("The scratch folder was kept. {reason}")
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn select_worktree_cleanup(
        &mut self,
        id: &str,
        value: &str,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let project = self.settings_project_scope.clone();
        match id {
            "settings-worktree-cleanup-mode" if !project.is_empty() => {
                let mode = match value {
                    "inherit" => None,
                    "off" => Some(CleanupMode::Off),
                    "custom" => Some(CleanupMode::Custom),
                    _ => return false,
                };
                if mode == self.project_cleanup_mode(&project) {
                    cx.notify();
                    return true;
                }
                let (deleted, keep) = self.cleanup_rules(&project);
                let retention = self.retention();
                let p = self.project_defaults.entry(project.clone()).or_default();
                self.settings_advanced.remove("worktree-cleanup-advanced");
                p.worktree_retention = (mode == Some(CleanupMode::Custom)).then_some(retention);
                self.retention_editor = None;
                p.cleanup_mode = mode;
                p.cleanup_deleted_worktrees =
                    (mode == Some(CleanupMode::Custom)).then_some(deleted);
                p.cleanup_keep_when = (mode == Some(CleanupMode::Custom)).then_some(keep);
                if *p == Default::default() {
                    self.project_defaults.remove(&project);
                }
            }
            "settings-worktree-keep-when" => {
                let Some((keep, _, _)) = KeepWhen::CHOICES.iter().find(|(_, key, _)| *key == value)
                else {
                    return false;
                };
                if project.is_empty() {
                    self.cleanup_keep_when = *keep;
                } else if self.project_cleanup_mode(&project) == Some(CleanupMode::Custom) {
                    let prefs = self.project_defaults.entry(project).or_default();
                    prefs.cleanup_mode = Some(CleanupMode::Custom);
                    prefs.cleanup_keep_when = Some(*keep);
                }
            }
            _ => return false,
        }
        self.worktree_cleanup_status = None;
        self.persist_and_notify(cx);
        true
    }

    pub(super) fn worktree_cleanup_rows(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let project = &self.settings_project_scope;
        let (on, keep) = self.cleanup_rules(project);
        let mut rows = Vec::new();
        if !project.is_empty() {
            let mode = self.project_cleanup_mode(project);
            let (value, help) = match mode {
                None => (
                    "inherit",
                    "Changes to the environment’s cleanup rules also apply here.",
                ),
                Some(CleanupMode::Off) => {
                    ("off", "Bruhs skips automatic cleanup for this project.")
                }
                Some(CleanupMode::Custom) => (
                    "custom",
                    "The rules below override the environment for this project.",
                ),
            };
            let id = "settings-worktree-cleanup-mode";
            let row = "settings-row-worktree-cleanup-mode";
            let label = "Project cleanup rules";
            let control = settings_ui::control_column(self.choice_control(
                id,
                label,
                value,
                &[("inherit", "Inherit"), ("off", "Off"), ("custom", "Custom")],
                cx,
            ));
            let custom_environment = self.cleanup_deleted_worktrees
                || self.cleanup_keep_when != KeepWhen::default()
                || self.worktree_retention != WorktreeRetention::default();
            let actions = self.setting_source_actions(
                WorktreeSetting::Cleanup,
                id,
                row,
                label,
                custom_environment.then(|| "Custom".into()),
                "Not set",
                mode.is_some(),
                cx,
            );
            rows.push(self.settings_row_with_reset(
                row,
                label,
                help,
                None,
                false,
                Some(control),
                Some(actions),
            ));
            if mode != Some(CleanupMode::Custom) {
                return rows;
            }
        }
        let label = "Clean up after thread deletion";
        rows.push(self.settings_row(
            "settings-row-cleanup-deleted",
            label,
            self.worktree_cleanup_status.clone().unwrap_or_else(|| {
                "Remove the deleted thread’s unused worktree or scratch folder. Keep the Git branch.".into()
            }),
            settings_ui::switch(
                "settings-cleanup-deleted",
                on,
                false,
                label,
                cx,
                |this, _, cx| {
                    let project = &this.settings_project_scope;
                    let enabled = !this.cleanup_rules(project).0;
                    if project.is_empty() {
                        this.cleanup_deleted_worktrees = enabled;
                    } else if this.project_cleanup_mode(project) == Some(CleanupMode::Custom) {
                        let prefs = this.project_defaults.entry(project.clone()).or_default();
                        prefs.cleanup_mode = Some(CleanupMode::Custom);
                        prefs.cleanup_deleted_worktrees = Some(enabled);
                    }
                    this.worktree_cleanup_status = None;
                    this.persist_and_notify(cx);
                },
            ),
        ));
        rows.extend(self.retention_rows(false, cx));
        rows.push(self.settings_advanced_button(
            "worktree-cleanup-advanced",
            "Advanced cleanup settings",
            cx,
        ));
        if !self.show_settings_advanced("worktree-cleanup-advanced") {
            return rows;
        }
        rows.extend(self.retention_rows(true, cx));
        let choices = KeepWhen::CHOICES.map(|(_, key, label)| (key, label));
        let protection = "Files that prevent cleanup";
        rows.push(self.settings_row(
            "settings-row-worktree-keep-when",
            protection,
            if project.is_empty() {
                let scratch = match keep {
                    KeepWhen::TrackedChanges => "Scratch folders can be removed with their files.",
                    _ => "Scratch folders are kept if they contain anything besides a top-level node_modules folder.",
                };
                format!("{} {scratch}", keep.description())
            } else {
                keep.description().to_owned()
            },
            settings_ui::control_column(self.choice_control(
                "settings-worktree-keep-when",
                protection,
                keep.key(),
                &choices,
                cx,
            )),
        ));
        rows
    }
}
