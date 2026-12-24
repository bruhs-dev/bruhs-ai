//! Saved data and assertions for the normal native-platform performance binary.
use super::*;
use bruhs_ui::zoom::px;
use serde_json::{json, Value};
use sha2::Digest as _;

#[cfg(feature = "visual-reference")]
pub(crate) mod screens;

#[cfg(feature = "visual-reference")]
impl Workspace {
    pub(crate) fn native_turn(
        &mut self,
        step: &str,
        turn: &crate::views::chat::native_turns::Turn,
        cx: &mut Context<'_, Self>,
    ) {
        let thread = self.active_thread().expect("active conversation");
        assert_eq!(thread.id, "native-thread-000000");
        thread
            .chat
            .update(cx, |chat, cx| chat.native_turn(step, turn, cx));
        cx.notify();
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum NativeAction {
    Redraw,
    SearchHit,
    SearchMiss,
    ClearSearch,
    SelectLast,
    HideSidebar,
    ShowSidebar,
}

impl NativeAction {
    pub(crate) const ALL: [Self; 7] = [
        Self::Redraw,
        Self::SearchHit,
        Self::SearchMiss,
        Self::ClearSearch,
        Self::SelectLast,
        Self::HideSidebar,
        Self::ShowSidebar,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Redraw => "redraw",
            Self::SearchHit => "search-hit",
            Self::SearchMiss => "search-miss",
            Self::ClearSearch => "clear-search",
            Self::SelectLast => "previous-thread-wrap",
            Self::HideSidebar => "hide-sidebar",
            Self::ShowSidebar => "show-sidebar",
        }
    }
}

pub(crate) fn conversation_messages() -> Value {
    let done = 4_102_444_800_000_i64;
    json!([
        {"role":"user","content":"Make the settings search match the desktop field, then run the Peel tests."},
        {"role":"assistant","model":DEFAULT_AGENT_MODEL,
         "thinking":"Compare the field layers first, then the hint and the icon.",
         "content":"I compared both search fields layer by layer.\n\nThe field needs three changes:\n\n1. A **14 pt** magnifier before the text.\n2. A `/` hint while the query is empty.\n3. Fill and border blended from the sidebar tone.\n\n```rust\nlet (style, border) = appearance::sidebar_search();\nlet fill = style.fill.unwrap_or(border);\nsearch_box(field, query.is_empty())\n```\n\nAll 600 Peel tests pass, and the custom theme keeps its field color.",
         "tool_calls":[
            {"text_offset":45,"id":"visual-read","tool":"Read","input":{"file_path":"crates/bruhs-peel/src/dock/settings.rs"},"output":"pub(crate) fn navigation(&self) -> View<Action> {"},
            {"text_offset":352,"id":"visual-test","tool":"Bash","input":{"command":"cargo test -p bruhs-peel","description":"Run the Peel tests"},"output":"test result: ok. 600 passed; 0 failed"}
         ],
         "duration_ms":42_000,"started_at_ms":done-42_000,"completed_at_ms":done},
        {"role":"user","content":"Looks right. Commit it."},
        {"role":"assistant","model":DEFAULT_AGENT_MODEL,
         "content":"Committed as `4240f6bbf` on main.",
         "duration_ms":3_000,"started_at_ms":done-3_000,"completed_at_ms":done}
    ])
}

pub(crate) fn saved_bytes(
    threads: usize,
    project_path: &str,
    conversation: bool,
) -> Result<Vec<u8>, serde_json::Error> {
    let mut state = PersistedWorkspaceState {
        current_model: Some(DEFAULT_AGENT_MODEL.into()),
        calendar_anchor: Some("2026-05-12".into()),
        permission_mode: Some(PermissionMode::Default),
        ..Default::default()
    };
    for (index, rule) in state
        .scheduling_preferences
        .availability
        .iter_mut()
        .enumerate()
    {
        rule.id = format!("00000000-0000-4000-8000-{index:012}");
    }
    for index in 0..threads {
        state.threads.push(serde_json::from_value(json!({
            "id":format!("native-thread-{index:06}"),
            "title":if index+1==threads {format!("Native quartz café 👩🏽‍💻 {index}")} else {format!("Native saved thread café {index}")},
            "project_name":"","project_path":project_path,
            "model_id":DEFAULT_AGENT_MODEL,"permission_mode":"default",
            "updated_at_ms":4_102_444_800_000_i64,"pinned":true,"pin_rank":index,
            "messages":if conversation && index == 0 { conversation_messages() } else { json!([]) },
        }))?);
    }
    serde_json::to_vec(&state)
}

impl Workspace {
    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_message_count(&self, cx: &App) -> usize {
        self.active_thread()
            .map_or(0, |thread| thread.chat.read(cx).messages.len())
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_toggle_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let was_open = self.right_panel_open();
        self.toggle_panel(&TogglePanel, window, cx);
        assert_eq!(self.right_panel_open(), !was_open);
        assert_eq!(self.panel_launcher_visible, !was_open);
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn verify_resized_panel(&self, cx: &App) {
        assert!(self.tasks_panel_visible);
        assert_eq!(self.right_panel_width, 640.);
        assert_eq!(
            self.right_panel_split_state.read(cx).sizes()[1],
            bruhs_ui::zoom::px(640.)
        );
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_open_tasks(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.toggle_tasks(&ToggleTasks, window, cx);
        assert!(self.tasks_panel_visible && !self.panel_launcher_visible);
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_day_plan(
        &mut self,
        show: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        assert_eq!(self.active_view, bruhs_models::AppView::Calendar);
        if show {
            assert_eq!(self.calendar_mode, DesktopCalendarMode::Month);
            if let Ok(value) = std::env::var("BRUHS_VISUAL_PLAN_MS") {
                let now =
                    bruhs_time::Timestamp::from_millis(value.parse().expect("planning clock"))
                        .expect("planning instant")
                        .to_local();
                assert_eq!(now.date(), today_date(), "capture crossed midnight");
                self.day_plan_test_now = Some(now);
            }
            self.plan_my_day(window, cx);
            assert!(self.day_plan_proposal.is_some());
        } else {
            self.day_plan_test_now = None;
            self.day_plan_proposal = None;
            self.calendar_mode = DesktopCalendarMode::Month;
            cx.notify();
        }
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_task_card(&mut self) {
        assert!(self.work_items.is_empty() && self.selected_work_item_id.is_none());
        let task = DesktopWorkItem {
            id: "visual-task".into(),
            title: "Review offline draft".into(),
            description: Some("Check selection and focus.".into()),
            project_id: None,
            priority: DesktopPriority::High,
            status: DesktopWorkItemStatus::Backlog,
            due_date: None,
            source: None,
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        };
        self.work_items.push(task);
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_task_move(&mut self, status: DesktopWorkItemStatus) {
        assert!(self.selected_work_item_id.is_none());
        assert!(tasks_ui::move_work_item_to_status(
            &mut self.work_items,
            "visual-task",
            status
        ));
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_task_detail(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.native_task_move(DesktopWorkItemStatus::Backlog);
        self.native_task_layout(bruhs_models::TaskViewMode::List);
        let task = &self.work_items[0];
        tasks_ui::set_task_detail_inputs(
            [
                &self.task_detail_title_input,
                &self.task_detail_description_input,
                &self.task_detail_due_input,
                &self.task_detail_cycle_input,
                &self.task_detail_waiting_input,
            ],
            task,
            window,
            cx,
        );
        self.selected_work_item_id = Some(task.id.clone());
        cx.notify();
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_task_calendar(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.toggle_date_picker(date_picker_ui::DatePickerTarget::TaskDetailDue, window, cx);
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_task_delete(
        &mut self,
        show: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        assert_eq!(self.selected_work_item_id.as_deref(), Some("visual-task"));
        if show {
            self.close_date_picker(cx);
            self.request_delete_work_item("visual-task", window, cx);
        } else {
            self.cancel_task_delete(window, cx);
            self.selected_work_item_id = None;
            let task = self.work_items.pop().expect("synthetic task");
            assert_eq!(task.id, "visual-task");
        }
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_keyboard_scene(&mut self, visible: bool, cx: &mut Context<'_, Self>) {
        self.native_settings_scene(visible.then_some("keyboard"), cx);
    }

    pub(crate) fn native_settings_scene(&mut self, page: Option<&str>, cx: &mut Context<'_, Self>) {
        let visible = page.is_some();
        if let Some(page) = page {
            let section = match page {
                "keyboard" => SettingsSection::Keyboard,
                "notifications" => SettingsSection::Notifications,
                "voice" => SettingsSection::Voice,
                "providers" => SettingsSection::Updates,
                "projects" => SettingsSection::Projects,
                "source-control" => SettingsSection::SourceControl,
                "worktrees" => SettingsSection::Worktrees,
                "browser" => SettingsSection::Browser,
                "scheduled-tasks" => SettingsSection::ScheduledTasks,
                "devices" => SettingsSection::Devices,
                "environments" => SettingsSection::Environments,
                "sharing" => SettingsSection::Access,
                "vault" => SettingsSection::Vault,
                "plugins" => SettingsSection::Apps,
                "meetings" => SettingsSection::Meetings,
                other => panic!("no settings scene {other}"),
            };
            self.open_overlay(Overlay::Settings {
                open_dropdown: None,
            });
            self.set_settings_section(section, cx);
            assert_eq!(self.settings_section, section);
        } else {
            self.dismiss_overlay(|overlay| matches!(overlay, Overlay::Settings { .. }));
        }
        assert_eq!(self.settings_visible(), visible);
        cx.notify();
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_review_scene(
        &mut self,
        viewed: bool,
        query: &str,
        working: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.tasks_panel_visible = false;
        self.diff_panel_visible = true;
        self.last_panel_surface = RightPanelSurface::Diff;
        self.sync_chat_panel_flags(cx);
        self.diff_panel.update(cx, |panel, cx| {
            panel.visual_review(viewed, query, working, cx)
        });
        assert_eq!(self.right_panel_width, 640.);
        cx.notify();
    }

    #[cfg(feature = "visual-reference")]
    pub(crate) fn native_snooze_scene(
        &mut self,
        custom: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let id = self.sidebar_thread_ids(cx)[1].clone();
        assert_eq!(id, "native-thread-000001");
        assert_ne!(self.active_thread_id.as_ref(), Some(&id));
        if custom {
            assert_eq!(self.thread_menu_id.as_ref(), Some(&id));
            self.open_snooze_custom(&id, window, cx);
            assert_eq!(self.snooze_custom().expect("custom Snooze dialog").0, id);
        } else {
            self.show_snooze_menu(&id, sidebar_ui::ThreadMenuPage::Snooze, window, cx);
        }
    }

    pub(crate) fn prepare_native_action(
        &mut self,
        action: NativeAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.sidebar_visible = !matches!(action, NativeAction::ShowSidebar);
        self.sidebar_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        if let Some(id) = self.sidebar_thread_ids(cx).first().cloned() {
            if self.active_thread_id.as_ref() != Some(&id) {
                self.select_thread_by_id(&id, cx);
            }
        }
        if matches!(action, NativeAction::ClearSearch) {
            self.sidebar_search
                .update(cx, |input, cx| input.set_value("quartz", window, cx));
        }
        self.workspace_focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn dispatch_native_action(
        &mut self,
        action: NativeAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match action {
            NativeAction::Redraw => cx.notify(),
            NativeAction::SearchHit | NativeAction::SearchMiss | NativeAction::ClearSearch => {
                let query = match action {
                    NativeAction::SearchHit => "quartz",
                    NativeAction::SearchMiss => "no-native-title-matches-this-query",
                    _ => "",
                };
                self.sidebar_search
                    .update(cx, |input, cx| input.set_value(query, window, cx));
            }
            NativeAction::SelectLast => window.dispatch_action(Box::new(PrevThread), cx),
            NativeAction::HideSidebar | NativeAction::ShowSidebar => {
                window.dispatch_action(Box::new(ToggleSidebar), cx)
            }
        }
    }

    pub(crate) fn verify_native_action(
        &self,
        action: NativeAction,
        initial: &Value,
        cx: &App,
    ) -> Value {
        assert!(self.threads.iter().all(|t| {
            let chat = t.chat.read(cx);
            !chat.is_streaming
                && chat.prompt_queue.is_empty()
                && chat.messages.is_empty()
                && !chat.project_scoped
                && chat.session_id.is_none()
        }));
        assert!(
            !self.diff_panel_visible && !self.files_panel_visible && !self.preview_panel_visible
        );
        let mut expected = initial.clone();
        expected["sidebar_visible"] = json!(!matches!(action, NativeAction::HideSidebar));
        let ids = self.sidebar_thread_ids(cx);
        match action {
            NativeAction::SearchHit => {
                assert_eq!(self.sidebar_query(cx), "quartz");
                assert_eq!(ids.len(), 1);
            }
            NativeAction::SearchMiss => {
                assert_eq!(self.sidebar_query(cx), "no-native-title-matches-this-query");
                assert!(ids.is_empty());
            }
            _ => assert!(self.sidebar_query(cx).is_empty()),
        }
        if matches!(action, NativeAction::SelectLast) {
            expected["active_thread_id"] = json!(ids.last());
        }
        if self.sidebar_visible {
            let viewport = self.sidebar_viewport.borrow();
            assert_eq!(
                viewport.list.item_count(),
                ids.len(),
                "all synthetic matches remain in the list"
            );
            if !ids.is_empty() {
                assert_eq!(viewport.list.logical_scroll_top().item_ix, 0);
                let first = viewport.first_row_bounds.expect("first result is laid out");
                assert!(first.size.width > px(0.0) && first.size.height > px(0.0));
                assert!(viewport.list.viewport_bounds().size.height > px(0.0));
            }
        }
        let actual = serde_json::to_value(self.snapshot(cx)).expect("synthetic snapshot");
        assert_eq!(actual, expected, "native {} state", action.label());
        json!({
            "snapshot_sha256": format!("{:x}", sha2::Sha256::digest(serde_json::to_vec(&actual).expect("snapshot bytes"))),
            "sidebar_order_ids": ids.len(),
            "sidebar_order_sha256": format!("{:x}", sha2::Sha256::digest(serde_json::to_vec(&ids).expect("ordered sidebar IDs"))),
            "sidebar_query": self.sidebar_query(cx),
            "active_thread_id": self.active_thread_id,
            "sidebar_visible": self.sidebar_visible,
        })
    }

    pub(crate) fn native_snapshot(&self, cx: &App) -> Value {
        serde_json::to_value(self.snapshot(cx)).expect("synthetic snapshot")
    }

    pub(crate) fn native_save_settled(&self) -> bool {
        matches!(self.save_status, SaveStatus::Saved)
    }

    pub(crate) fn native_verify_startup_auth(&self, expected: usize, cx: &App) -> Value {
        assert_eq!(self.threads.len(), expected);
        for (index, thread) in self.threads.iter().enumerate() {
            assert_eq!(thread.id, format!("native-thread-{index:06}"));
            assert_eq!(
                thread.chat.read(cx).native_fixture_auth_user(),
                Some("fixture@example.invalid")
            );
        }
        let snapshot = self.native_snapshot(cx);
        self.verify_native_action(NativeAction::Redraw, &snapshot, cx);
        snapshot
    }

    pub(crate) fn native_request_fixture_save(&mut self, cx: &mut Context<'_, Self>) {
        self.persist(cx);
    }
}
