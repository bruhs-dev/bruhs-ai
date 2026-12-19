//! Settings, Backup: Restore (D8, D15, D17). **Choose backup file** asks
//! for one file on this computer, **Open backup** opens it with the typed
//! password, the page shows what it holds and replaces this computer's
//! data only after **Replace my data**. The desktop then says Bruhs is
//! stopping and starts itself again, so the new instance applies the
//! restore before it opens anything. The page never keeps the restore
//! password.

use super::super::vault_settings::{field, labelled};
use super::super::*;
use super::{block, button, card, danger, line, small, BackupSettings, Slot};
use crate::server_client::backup::Wiped;
use crate::server_client::ServerError;
use bruhs_models::backup::{
    preview_facts, validate_password, ApplyAccepted, ApplyRestore, BackupOverview, OpenBackup,
    OpenSource, RestorePreview, RestoreSource, RestoreStatus, CANCEL, CHOOSE_FILE, INVALID_REQUEST,
    PASSWORD, REPLACE, REPLACE_WARNING, RESTORED, RESTORE_GROUP, RESTORE_PENDING,
    RESTORE_ROLLED_BACK, STOPPING,
};
use bruhs_ui::input::InputContentType;
use std::time::Duration;

/// Long enough for `STOPPING` to draw before this app quits.
const RELAUNCH_AFTER: Duration = Duration::from_millis(300);
/// A restore applied at most this long before this section was made is
/// this launch's own: its outcome shows once.
const RECENT_RESULT_MS: i64 = 10 * 60 * 1000;
/// Clock skew allowed the other way.
const RESULT_SKEW_MS: i64 = 60 * 1000;
/// Web `sm:w-80`.
const PASSWORD_WIDTH_PX: f32 = 320.0;
/// The preview's label column: fits "May be incomplete".
const FACT_LABEL_WIDTH_PX: f32 = 144.0;

/// The Restore group's progress.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Restoring {
    Idle,
    /// The open job's line once it runs, and its id for **Cancel**.
    Working {
        line: Option<String>,
        job: Option<String>,
    },
    Preview(Box<RestorePreview>),
    /// The apply was sent; its answer hasn't come. Says `STOPPING` from
    /// the press (M5).
    Applying,
    /// The apply was accepted: this app starts again.
    Stopping,
    Finished {
        lines: Vec<String>,
        rolled_back: bool,
    },
    /// A restore waits for the next start.
    Pending,
}

/// The Restore group's state.
pub(super) struct Restore {
    pub(super) step: Restoring,
    pub(super) error: Option<String>,
    /// The file **Choose backup file** picked.
    pub(super) chosen: Option<PathBuf>,
    pub(super) password: Entity<InputState>,
    /// What the group showed before an apply, for a refusal.
    before: Option<Restoring>,
    /// The source an apply on its way restores.
    applying: Option<RestoreSource>,
    /// The open dialog is up.
    choosing: bool,
    /// A preview just showed: focus moves to its Cancel.
    focus_preview: bool,
    pub(super) choose_focus: FocusHandle,
    pub(super) cancel_focus: FocusHandle,
    replace_focus: FocusHandle,
    prompt_task: Option<Task<()>>,
    relaunch_task: Option<Task<()>>,
}

impl Restore {
    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, BackupSettings>) -> Self {
        Self {
            step: Restoring::Idle,
            error: None,
            chosen: None,
            password: cx.new(|cx| InputState::new(window, cx).masked(true)),
            before: None,
            applying: None,
            choosing: false,
            focus_preview: false,
            choose_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            replace_focus: cx.focus_handle().tab_stop(true),
            prompt_task: None,
            relaunch_task: None,
        }
    }

    /// Settings opened: the group starts over.
    pub(super) fn reset(&mut self) {
        self.step = Restoring::Idle;
        self.error = None;
        self.chosen = None;
        self.before = None;
        self.applying = None;
        self.focus_preview = false;
    }

    /// The overview's restore state, unless the group is already showing
    /// one of its own.
    pub(super) fn loaded(&mut self, overview: &BackupOverview) {
        if self.step != Restoring::Idle {
            return;
        }
        if overview.pending.is_some() {
            self.step = Restoring::Pending;
        } else if let Some(staged) = &overview.staged {
            self.step = Restoring::Preview(Box::new(staged.preview.clone()));
        }
    }

    pub(super) fn opened(&mut self, preview: Box<RestorePreview>) {
        self.step = Restoring::Preview(preview);
        self.chosen = None;
        self.focus_preview = true;
    }

    /// An open that failed: the form comes back with its message.
    pub(super) fn fail(&mut self, message: String) {
        self.step = Restoring::Idle;
        self.error = Some(message);
    }

    /// Whether the open form shows: not while a preview waits for an
    /// answer or Bruhs restarts. After an outcome it comes back (M10).
    fn picking(&self) -> bool {
        !matches!(
            self.step,
            Restoring::Working { .. }
                | Restoring::Preview(_)
                | Restoring::Applying
                | Restoring::Stopping
        )
    }
}

/// The last restore's outcome as the group's lines.
fn outcome(status: &RestoreStatus) -> Option<Restoring> {
    if status.pending.is_some() {
        return Some(Restoring::Pending);
    }
    let warnings = status.result.as_ref()?.warnings.clone();
    let rolled_back = warnings
        .iter()
        .any(|warning| warning == RESTORE_ROLLED_BACK);
    let mut lines = Vec::new();
    if !rolled_back {
        lines.push(RESTORED.to_owned());
    }
    lines.extend(warnings);
    Some(Restoring::Finished { lines, rolled_back })
}

impl BackupSettings {
    /// Choose backup file: one file, from the open dialog.
    pub(super) fn choose(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.busy || self.restore.choosing {
            return;
        }
        self.restore.choosing = true;
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(CHOOSE_FILE.into()),
        });
        self.restore.prompt_task = Some(cx.spawn_in(window, async move |this, cx| {
            // A dialog that couldn't open counts as cancelled.
            let paths = paths.await.ok().and_then(Result::ok).flatten();
            let _ = this.update_in(cx, |this, window, cx| this.chosen(paths, window, cx));
        }));
    }

    fn chosen(
        &mut self,
        paths: Option<Vec<PathBuf>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.restore.choosing = false;
        if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
            if self.restore.chosen.as_ref() != Some(&path) {
                self.restore
                    .password
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.restore.chosen = Some(path);
            self.restore.error = None;
            if self.page_focus.contains_focused(window, cx) {
                self.restore.password.focus_handle(cx).focus(window, cx);
            }
        }
        cx.notify();
    }

    /// Open backup: reads and empties the password, then opens the chosen
    /// file and follows the job to the preview.
    pub(super) fn open(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.busy {
            return;
        }
        let Some(chosen) = self.restore.chosen.clone() else {
            return;
        };
        let mut password = super::take(&self.restore.password, window, cx);
        // A backup password follows the rule, so one that doesn't can't open
        // it: say so before a key derivation (M1).
        if let Err(error) = validate_password(&password) {
            self.restore.error = Some(error.to_owned());
            cx.notify();
            return;
        }
        let Some(path) = chosen.to_str().map(str::to_owned) else {
            self.restore.error = Some(INVALID_REQUEST.to_owned());
            cx.notify();
            return;
        };
        self.busy = true;
        self.restore.error = None;
        self.restore.step = Restoring::Working {
            line: None,
            job: None,
        };
        if self.page_focus.contains_focused(window, cx) {
            self.page_focus.focus(window, cx);
        }
        let body = Wiped(OpenBackup {
            source: OpenSource::Path { path },
            password: std::mem::take(&mut *password),
        });
        drop(password);
        cx.notify();
        let operation = self.calls.open(body, cx);
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = operation.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(job) => this.follow(Slot::Restore, job, cx),
                Err(error) => this.fail(Slot::Restore, error.backup_message(), cx),
            });
        }));
    }

    /// Cancel on the preview: drops the opened backup.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.busy {
            return;
        }
        let Restoring::Preview(preview) = &self.restore.step else {
            return;
        };
        let id = preview.id.clone();
        self.busy = true;
        self.hold_focus_on_page(window, cx);
        cx.notify();
        let operation = self.calls.discard(id, cx);
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = operation.await;
            let _ = this.update_in(cx, |this, window, cx| this.discarded(result, window, cx));
        }));
    }

    pub(super) fn discarded(
        &mut self,
        result: Result<(), ServerError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.busy = false;
        match result {
            Ok(()) => {
                self.restore.step = Restoring::Idle;
                self.restore.error = None;
                if self.page_focus.is_focused(window) {
                    self.restore.choose_focus.focus(window, cx);
                }
            }
            Err(error) => self.restore.error = Some(error.backup_message()),
        }
        cx.notify();
    }

    /// Replace my data or Put back: the confirmed apply (D15), from this
    /// app, so the server lets it run while this app is open (D17).
    pub(super) fn apply(
        &mut self,
        source: RestoreSource,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.restore.error = None;
        self.restore.before = Some(std::mem::replace(
            &mut self.restore.step,
            Restoring::Applying,
        ));
        self.restore.applying = Some(source.clone());
        self.hold_focus_on_page(window, cx);
        let body = ApplyRestore {
            source,
            replace: true,
            from_desktop: true,
        };
        cx.notify();
        let operation = self.calls.apply(body, cx);
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = operation.await;
            let _ = this.update_in(cx, |this, window, cx| this.applied(result, window, cx));
        }));
    }

    /// The server answered an apply. Accepted: say Bruhs is stopping and
    /// start this app again. Refused: the group shows what it showed
    /// before with the reason, and a waiting restore shows once the
    /// overview is read again.
    pub(super) fn applied(
        &mut self,
        result: Result<ApplyAccepted, ServerError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let source = self.restore.applying.take();
        let before = self.restore.before.take().unwrap_or(Restoring::Idle);
        match result {
            Ok(_) => {
                self.restore.step = Restoring::Stopping;
                self.restore.relaunch_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(RELAUNCH_AFTER).await;
                    let _ = this.update(cx, |this, cx| {
                        let relaunch = this.relaunch.clone();
                        relaunch(cx);
                    });
                }));
            }
            Err(error) => {
                self.busy = false;
                self.restore.step = before;
                match source {
                    Some(RestoreSource::PreRestore { stamp }) => {
                        self.put_back_refused(&stamp, &error, window, cx);
                    }
                    _ => {
                        self.restore.error = Some(error.backup_message());
                        if self.page_focus.is_focused(window) {
                            self.restore.replace_focus.focus(window, cx);
                        }
                    }
                }
                self.reload(cx);
            }
        }
        cx.notify();
    }

    /// Read the last restore's outcome once per launch.
    pub(super) fn read_status(&mut self, cx: &mut Context<'_, Self>) {
        let operation = self.calls.status(cx);
        cx.spawn(async move |this, cx| {
            if let Ok(status) = operation.await {
                let _ = this.update(cx, |this, cx| this.status_answered(&status, cx));
            }
        })
        .detach();
    }

    /// The outcome of a restore this launch applied, while the group has
    /// nothing of its own to show.
    pub(super) fn status_answered(&mut self, status: &RestoreStatus, cx: &mut Context<'_, Self>) {
        if self.restore.step != Restoring::Idle {
            return;
        }
        let recent = status.result.as_ref().is_some_and(|result| {
            let since = self.made_at.millis_since(result.applied_at_ms);
            (-RESULT_SKEW_MS..=RECENT_RESULT_MS).contains(&since)
        });
        if !recent && status.pending.is_none() {
            return;
        }
        if let Some(step) = outcome(status) {
            self.restore.step = step;
            cx.notify();
        }
    }

    /// A preview that just showed takes focus on its Cancel, the safe
    /// choice, when focus was on the page: the form it replaced is gone.
    pub(super) fn focus_new_preview(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.restore.focus_preview)
            && self.page_focus.contains_focused(window, cx)
        {
            self.restore.cancel_focus.focus(window, cx);
        }
    }

    fn render_open_form(&self, cx: &Context<'_, Self>) -> AnyElement {
        let restore = &self.restore;
        let mut choose = button(
            "desktop-backup-choose",
            "desktop-backup-choose".into(),
            if restore.chosen.is_some() {
                "Change file"
            } else {
                CHOOSE_FILE
            },
            WebButtonVariant::Outline,
            self.busy,
        );
        if !self.busy {
            choose = choose.track_focus(&restore.choose_focus);
        }
        let choose = on_press_view(choose, cx, |this, window, cx| this.choose(window, cx));
        let chosen = restore.chosen.as_ref().map(|path| {
            let name = path
                .file_name()
                .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
                .into_owned();
            small(name, theme::rambutan_300()).debug_selector(|| "desktop-backup-chosen".into())
        });
        let open_disabled = self.busy || restore.chosen.is_none();
        let open = on_press_view(
            button(
                "desktop-backup-open",
                "desktop-backup-open".into(),
                "Preview backup",
                WebButtonVariant::Primary,
                open_disabled,
            ),
            cx,
            |this, window, cx| this.open(window, cx),
        );
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(choose)
                    .children(chosen),
            )
            .when(restore.chosen.is_some(), |el| {
                el.child(div().max_w(px(PASSWORD_WIDTH_PX)).min_w_0().child(labelled(
                    PASSWORD,
                    field(
                        &restore.password,
                        PASSWORD,
                        false,
                        Some(InputContentType::Password),
                    ),
                )))
            })
            .when(restore.chosen.is_some(), |el| {
                el.child(div().flex().child(open))
            })
            .into_any_element()
    }

    fn render_preview(&self, preview: &RestorePreview, cx: &Context<'_, Self>) -> AnyElement {
        let mut replace = danger(button(
            "desktop-backup-replace",
            "desktop-backup-replace".into(),
            REPLACE,
            WebButtonVariant::Outline,
            self.busy,
        ));
        let mut cancel = button(
            "desktop-backup-cancel",
            "desktop-backup-cancel".into(),
            CANCEL,
            WebButtonVariant::Outline,
            self.busy,
        );
        if !self.busy {
            replace = replace.track_focus(&self.restore.replace_focus);
            cancel = cancel.track_focus(&self.restore.cancel_focus);
        }
        let id = preview.id.clone();
        let replace = on_press_view(replace, cx, move |this, window, cx| {
            this.apply(RestoreSource::Staged { id: id.clone() }, window, cx);
        });
        let cancel = on_press_view(cancel, cx, |this, window, cx| this.discard(window, cx));
        // Short facts, label then value, as a description list.
        let facts = preview_facts(preview, crate::launcher::version())
            .into_iter()
            .enumerate()
            .map(|(index, (label, value))| {
                let selector = format!("desktop-backup-preview-line-{index}");
                div()
                    .id(SharedString::from(selector.clone()))
                    .role(Role::ListItem)
                    .aria_label(format!("{label}: {value}"))
                    .debug_selector(move || selector)
                    .min_w_0()
                    .flex()
                    .gap_4()
                    .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
                    .line_height(px(20.))
                    .child(
                        div()
                            .w(px(FACT_LABEL_WIDTH_PX))
                            .flex_shrink_0()
                            .text_color(theme::rambutan_400())
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme::rambutan_100())
                            .child(value),
                    )
            });
        div()
            .id("desktop-backup-preview")
            .debug_selector(|| "desktop-backup-preview".into())
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("desktop-backup-preview-lines")
                    .role(Role::List)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(facts),
            )
            .child(
                div().mt_4().child(
                    bruhs_ui::banner::banner(
                        "desktop-backup-replace-warning",
                        bruhs_ui::banner::BannerTone::Warning,
                        REPLACE_WARNING,
                    )
                    .debug_selector("desktop-backup-replace-warning"),
                ),
            )
            .child(
                div()
                    .mt_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(replace)
                    .child(cancel),
            )
            .into_any_element()
    }

    /// What the restore says in its live region: progress, the wait (from
    /// the press, M5), the outcome or a waiting restore.
    fn render_restore_status(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        match &self.restore.step {
            Restoring::Idle | Restoring::Preview(_) => None,
            Restoring::Working { line, job } => {
                Some(self.job_progress(Slot::Restore, line.as_deref(), job.as_deref(), cx))
            }
            Restoring::Applying | Restoring::Stopping => Some(
                small(STOPPING, theme::rambutan_300())
                    .mt_2()
                    .debug_selector(|| "desktop-backup-stopping".into())
                    .into_any_element(),
            ),
            Restoring::Finished {
                lines, rolled_back, ..
            } => {
                let color = if *rolled_back {
                    theme::lychee_300()
                } else {
                    theme::pandan_300()
                };
                Some(
                    div()
                        .mt_2()
                        .flex()
                        .flex_col()
                        .debug_selector(|| "desktop-backup-restored".into())
                        .children(lines.iter().map(|text| small(text.clone(), color)))
                        .into_any_element(),
                )
            }
            Restoring::Pending => Some(
                small(RESTORE_PENDING, theme::durian_300())
                    .mt_2()
                    .debug_selector(|| "desktop-backup-pending".into())
                    .into_any_element(),
            ),
        }
    }

    pub(super) fn render_restore(&self, cx: &Context<'_, Self>) -> AnyElement {
        let preview = match &self.restore.step {
            Restoring::Preview(preview) => Some(self.render_preview(preview, cx)),
            _ => None,
        };
        let body = block()
            .when(self.restore.picking(), |el| {
                el.child(self.render_open_form(cx))
            })
            .children(preview)
            // One live region for every line the restore says (M4).
            .child(
                div()
                    .id("desktop-backup-restore-status")
                    .role(Role::Status)
                    .children(self.render_restore_status(cx)),
            )
            .when_some(self.restore.error.clone(), |el, message| {
                let color = super::error_color(&message);
                el.child(
                    line(
                        "desktop-backup-restore-error".into(),
                        message,
                        color,
                        Role::Alert,
                    )
                    .mt_1(),
                )
            });
        card(
            "desktop-backup-restore-group",
            RESTORE_GROUP,
            None,
            vec![body.into_any_element()],
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests;
