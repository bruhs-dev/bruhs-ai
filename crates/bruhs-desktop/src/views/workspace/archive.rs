//! Archived threads leave the sidebar and the agent thread catalog. Restore
//! reuses their chat in this session or loads the saved history after restart.

use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct ArchivedRecord {
    pub(super) thread: PersistedThread,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archived_at: Option<EpochMs>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    draft: String,
}

pub(super) enum ArchivedThread {
    Live(Box<DesktopThread>, EpochMs),
    Stored(Box<ArchivedRecord>),
}

impl ArchivedThread {
    pub(super) fn id(&self) -> &str {
        match self {
            Self::Live(thread, _) => &thread.id,
            Self::Stored(record) => &record.thread.id,
        }
    }

    pub(super) fn project_root<'a>(&'a self, cx: &'a App) -> Option<&'a str> {
        match self {
            Self::Live(t, _) => {
                let chat = t.chat.read(cx);
                chat.project_scoped.then(|| chat.settings_project_path())
            }
            Self::Stored(r) if !r.thread.project_name.is_empty() => r
                .thread
                .project_settings_root
                .as_deref()
                .or(r.thread.project_path.as_deref()),
            Self::Stored(_) => None,
        }
    }

    pub(super) fn checkout_paths<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = &'a str> {
        let paths = match self {
            Self::Live(t, _) => {
                let chat = t.chat.read(cx);
                [
                    Some(chat.project_path.as_str()),
                    chat.worktree_path.as_deref(),
                ]
            }
            Self::Stored(r) => [
                r.thread.project_path.as_deref(),
                r.thread.worktree_path.as_deref(),
            ],
        };
        paths.into_iter().flatten()
    }

    pub(super) fn snapshot(&self, cx: &App) -> ArchivedRecord {
        match self {
            Self::Stored(record) => (**record).clone(),
            Self::Live(thread, at) => ArchivedRecord {
                archived_at: Some(*at),
                thread: thread.snapshot(cx),
                draft: thread
                    .chat
                    .read(cx)
                    .input_state
                    .read(cx)
                    .value()
                    .to_string(),
            },
        }
    }
}

impl Workspace {
    pub(super) fn archive_thread(&mut self, id: &str, cx: &mut Context<'_, Self>) {
        let Some(index) = self
            .threads
            .iter()
            .position(|thread| thread.id == id && !thread.chat.read(cx).is_streaming)
        else {
            return;
        };
        self.end_thread_waits_on(id, cx);
        self.title_requests.remove(id);
        self.cancel_quota_recovery(id);
        self.unread_thread_ids.remove(id);
        self.active_thread_id =
            threads_ui::thread_selection_after_delete(self.active_thread_id.take(), id);
        self.archived_threads.insert(
            0,
            ArchivedThread::Live(Box::new(self.threads.remove(index)), EpochMs::now()),
        );
        self.sync_thread_catalog(cx);
        self.persist_and_notify(cx);
    }

    fn restore_archived_thread(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(index) = self
            .archived_threads
            .iter()
            .position(|thread| thread.id() == id)
        else {
            return;
        };
        let thread = match self.archived_threads.remove(index) {
            ArchivedThread::Live(thread, _) => *thread,
            ArchivedThread::Stored(record) => {
                let ArchivedRecord {
                    thread: persisted,
                    draft,
                    ..
                } = *record;
                let thread = Self::create_thread_from_persisted(
                    persisted,
                    &self.current_model,
                    self.permission_mode,
                    window,
                    cx,
                );
                if !draft.is_empty() {
                    thread.chat.update(cx, |chat, cx| {
                        chat.input_state.update(cx, |input, cx| {
                            let end = draft.len();
                            input.set_value(draft, window, cx);
                            input.set_selected_range(end..end, cx);
                        });
                    });
                }
                thread
            }
        };
        self.stamp_chat_run_prefs(&thread.chat, cx);
        self.threads.insert(0, thread);
        self.sync_thread_catalog(cx);
        self.persist_and_notify(cx);
    }

    fn request_archived_delete(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(index) = self.archived_threads.iter().position(|t| t.id() == id) else {
            return;
        };
        let title = match &self.archived_threads[index] {
            ArchivedThread::Live(t, _) => &t.chat.read(cx).thread_title,
            ArchivedThread::Stored(r) => &r.thread.title,
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &bruhs_models::logic::sidebar::thread_delete_question(title),
            Some(bruhs_models::logic::sidebar::ARCHIVED_DELETE_DETAIL),
            &[
                PromptButton::Cancel("Cancel".into()),
                PromptButton::Ok("Delete".into()),
            ],
            cx,
        );
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(1) {
                let _ = this.update(cx, |this, cx| this.delete_archive(&id, cx));
            }
        })
        .detach();
    }

    fn delete_archive(&mut self, id: &str, cx: &mut Context<'_, Self>) {
        let Some(index) = self.archived_threads.iter().position(|t| t.id() == id) else {
            return;
        };
        let checkout = match self.archived_threads.remove(index) {
            ArchivedThread::Live(t, _) => {
                self.retire_question_files(t.chat.read(cx).messages.iter().flat_map(|m| &m.files));
                self.deleted_checkout(&t, cx)
            }
            ArchivedThread::Stored(r) => {
                self.retire_question_files(r.thread.messages.iter().flat_map(|m| &m.files));
                let project = r
                    .thread
                    .project_settings_root
                    .as_deref()
                    .or(r.thread.project_path.as_deref())
                    .unwrap_or_default();
                let (enabled, keep) = self.cleanup_rules(project);
                if enabled && !r.thread.cleanup_busy && r.thread.prompt_queue.is_empty() {
                    worktree_storage::CleanupTarget::new(
                        &r.thread.id,
                        project,
                        r.thread.worktree_path,
                        r.thread.branch,
                        keep,
                    )
                } else {
                    None
                }
            }
        };
        if let Some(checkout) = checkout {
            self.cleanup_deleted_checkout(checkout, cx);
        }
        self.details.hidden_inline.remove(id);
        self.thread_origins
            .retain(|child, origin| child != id && origin.parent() != id);
        self.known_thread_pulls.remove(id);
        self.pull_check_times.remove(id);
        self.persist_and_notify(cx);
    }
    pub(super) fn render_archived_threads(&self, cx: &Context<'_, Self>) -> AnyElement {
        let notice = |selector: &'static str, text: &'static str| {
            div()
                .id(selector)
                .debug_selector(move || selector.into())
                .role(Role::Status)
                .px_4()
                .py_4()
                .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
                .text_color(theme::rambutan_300())
                .child(text)
                .into_any_element()
        };
        if self.archived_threads.is_empty() {
            return self.settings_card(
                "",
                "",
                vec![notice(
                    "settings-archive-empty",
                    bruhs_models::logic::sidebar::ARCHIVED_THREADS_EMPTY,
                )],
            );
        }
        let filter = self.archive_filter.read(cx).value();
        let query = settings_page_ui::normalize_search(&filter);
        let now = EpochMs::now();
        let mut rows: Vec<_> = self
            .archived_threads
            .iter()
            .filter_map(|thread| {
                let (title, project, archived_at, updated_at) = match thread {
                    ArchivedThread::Live(thread, at) => (
                        &thread.chat.read(cx).thread_title,
                        &thread.project_name,
                        Some(*at),
                        thread.updated_at_ms,
                    ),
                    ArchivedThread::Stored(record) => (
                        &record.thread.title,
                        &record.thread.project_name,
                        record.archived_at,
                        record.thread.updated_at_ms,
                    ),
                };
                if !query.is_empty() {
                    let terms = settings_page_ui::normalize_search(&format!("{project} {title}"));
                    if !query.split_whitespace().all(|word| terms.contains(word)) {
                        return None;
                    }
                }
                let id = thread.id().to_owned();
                let selector = format!("settings-restore-thread-{id}");
                let deleting = id.clone();
                let delete_selector = format!("archive-delete-{id}");
                let delete = web_button(
                    SharedString::from(delete_selector.clone()),
                    WebButtonVariant::Ghost,
                    WebButtonSize::IconDefault,
                    ButtonState::Enabled,
                )
                .debug_selector(move || delete_selector)
                .flex_none()
                .aria_label(format!("Delete archived thread {title}"))
                .tooltip(|window, cx| {
                    bruhs_ui::tooltip::Tooltip::new("Delete archived thread").build(window, cx)
                })
                .child(
                    svg()
                        .path(bruhs_ui::icons::IconName::Trash.path())
                        .size(px(theme::ICON_PX))
                        .text_color(theme::rambutan_400()),
                );
                let delete = on_press_view(delete, cx, move |this, window, cx| {
                    this.request_archived_delete(&deleting, window, cx)
                });
                let restore = web_button(
                    SharedString::from(format!("settings-restore-thread-{id}")),
                    WebButtonVariant::Outline,
                    WebButtonSize::Default,
                    ButtonState::Enabled,
                )
                .debug_selector(move || selector)
                .aria_label(format!("Restore {title}"))
                .flex_none()
                .child("Restore");
                let restore = on_press_view(restore, cx, move |this, window, cx| {
                    this.restore_archived_thread(&id, window, cx)
                });
                let age = relative_age(archived_at.unwrap_or(updated_at), now);
                let timing =
                    bruhs_models::logic::sidebar::archived_timing(archived_at.is_some(), &age);
                let line = if project.is_empty() {
                    timing
                } else {
                    format!("{project} · {timing}")
                };
                Some(plain_settings_row(
                    format!("settings-archived-thread-{}", thread.id()),
                    title.clone(),
                    line,
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(restore)
                            .child(delete)
                            .into_any_element(),
                    ),
                ))
            })
            .collect();
        let matching = rows.len();
        if rows.is_empty() {
            rows.push(notice("settings-archive-no-match", "No matching threads"));
        }
        let total = bruhs_models::logic::sidebar::archived_count(self.archived_threads.len());
        let count = if query.is_empty() {
            total
        } else {
            format!("{matching} of {total}")
        };
        let label = settings_heading_label(count.into(), None);
        // Keep the field available if restoring a match brings the list below the threshold.
        let heading = if self.archived_threads.len() > 5 || !filter.is_empty() {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .debug_selector(|| "settings-archive-filter".into())
                        .child(
                            Input::new(&self.archive_filter)
                                .aria_label("Filter archived threads")
                                .cleanable(true),
                        ),
                )
                .child(label)
                .into_any_element()
        } else {
            label.into_any_element()
        };
        self.settings_card_with_heading(heading, rows)
    }
}

#[cfg(test)]
mod tests {
    #[gpui::test]
    fn filter_matches_project_and_title_and_survives_a_restore(cx: &mut gpui::TestAppContext) {
        use super::super::{OpenSettings, SettingsSection, Workspace};
        let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
        let id = workspace.update_in(cx, |ws, window, cx| {
            let mut last = String::new();
            for title in ["One", "Two", "Three", "Four", "Five", "Café layout"] {
                let thread = Workspace::create_thread_with_title(
                    "Atlas".into(),
                    "/tmp/atlas".into(),
                    ws.current_model.clone(),
                    ws.permission_mode,
                    title,
                    window,
                    cx,
                );
                last = thread.id.clone();
                ws.threads.push(thread);
                ws.archive_thread(&last, cx);
            }
            ws.open_settings(&OpenSettings, window, cx);
            ws.set_settings_section(SettingsSection::Archived, cx);
            last
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-archive-filter").is_some());
        workspace.update_in(cx, |ws, window, cx| {
            ws.archive_filter
                .update(cx, |input, cx| input.focus(window, cx));
        });
        cx.simulate_input("CAFE atlas");
        cx.run_until_parked();
        let selector = Box::leak(format!("settings-restore-thread-{id}").into_boxed_str());
        let restore = cx.debug_bounds(selector).expect("matching thread").center();
        cx.simulate_click(restore, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-archive-no-match").is_some());
        assert!(cx.debug_bounds("settings-archive-filter").is_some());
        workspace.update_in(cx, |ws, window, cx| {
            assert_eq!(ws.archived_threads.len(), 5);
            assert!(ws.threads.iter().any(|t| t.id == id));
            ws.archive_filter
                .update(cx, |input, cx| input.focus(window, cx));
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-archive-filter").is_none());
        assert!(cx.debug_bounds("settings-archive-no-match").is_none());
        assert!(workspace.read_with(cx, |ws, _| ws.settings_visible()));
    }

    #[gpui::test]
    fn deleting_one_archive_honors_confirmation_and_preserves_restored_threads(
        cx: &mut gpui::TestAppContext,
    ) {
        let (workspace, cx, first, second) = super::super::tests::thread_menu_workspace(cx);
        workspace.update_in(cx, |w, window, cx| {
            w.archive_thread(&first, cx);
            w.archive_thread(&second, cx);
            w.request_archived_delete(&first, window, cx);
        });
        super::super::tests::click_prompt_button(cx, 0);
        cx.run_until_parked();
        workspace.update_in(cx, |w, window, cx| {
            assert_eq!(w.snapshot(cx).archived_threads.len(), 2);
            w.request_archived_delete(&first, window, cx);
            w.restore_archived_thread(&first, window, cx);
        });
        super::super::tests::click_prompt_button(cx, 1);
        cx.run_until_parked();
        workspace.update_in(cx, |w, window, cx| {
            assert!(w.threads.iter().any(|t| t.id == first));
            w.request_archived_delete(&second, window, cx);
        });
        super::super::tests::click_prompt_button(cx, 1);
        cx.run_until_parked();
        workspace.update_in(cx, |w, _, cx| {
            assert!(w.snapshot(cx).archived_threads.is_empty())
        });
    }
}
