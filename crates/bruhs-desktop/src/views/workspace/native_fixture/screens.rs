use super::*;

pub(crate) fn screen_tasks() -> Value {
    let task = |id: &str, title: &str, status: &str, priority: &str, due: Option<&str>| {
        json!({"id":id,"project_id":null,"title":title,
            "description":(id == "screen-draft").then_some("Check selection and focus.\nThen compare the saved copy."),
            "status":status,"priority":priority,"due_date":due,
            "planning":WorkItemPlanning::default(),"updated_at":4_102_444_800_000_i64})
    };
    json!([
        task("screen-draft", "Review offline draft", "todo", "high", Some("2099-05-20")),
        task("screen-long", "Compare the imported irrigation schedule with last season's notes and write down what changed for each field", "todo", "medium", None),
        task("screen-late", "Order replacement tubing", "in_progress", "urgent", Some("2020-02-03")),
        task("screen-low", "Sort the old photos", "backlog", "low", None),
        task("screen-plain", "Call the nursery", "backlog", "none", None),
        task("screen-done", "Send the harvest summary", "done", "medium", Some("2020-02-01")),
    ])
}

impl Workspace {
    pub(crate) fn screen_saved(&self) -> bool {
        self.save_status.is_saved()
    }

    pub(crate) fn screen_settings(&mut self, page: Option<&str>, cx: &mut Context<'_, Self>) {
        if page == Some("appearance") {
            self.open_overlay(Overlay::Settings {
                open_dropdown: None,
            });
            self.set_settings_section(SettingsSection::Appearance, cx);
            cx.notify();
        } else {
            self.native_settings_scene(page, cx);
        }
    }

    pub(crate) fn screen_task(
        &mut self,
        scene: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.active_view = bruhs_models::AppView::Tasks;
        self.task_view_mode = if scene == "tasks-board" {
            DesktopTaskViewMode::Board
        } else {
            DesktopTaskViewMode::List
        };
        match scene {
            "tasks-detail" => self.select_work_item_by_id("screen-draft", window, cx),
            "tasks-date" => {
                self.toggle_date_picker(
                    date_picker_ui::DatePickerTarget::TaskDetailDue,
                    window,
                    cx,
                );
            }
            "tasks-delete" => {
                self.close_date_picker(cx);
                self.request_delete_work_item("screen-draft", window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn screen_task_done(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.cancel_task_delete(window, cx);
        self.selected_work_item_id = None;
        self.active_view = bruhs_models::AppView::Chat;
        cx.notify();
    }

    pub(crate) fn screen_review(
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
        cx.notify();
    }
}
