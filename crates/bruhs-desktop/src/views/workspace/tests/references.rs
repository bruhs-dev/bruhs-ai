use super::*;

#[test]
fn desktop_task_form_copy_should_match_web_reference() {
    assert_eq!(TASK_DIALOG_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASK_DIALOG_LABEL_FONT_FAMILY, "Monaspace Argon");
    assert_eq!(TASK_DIALOG_TITLE_TEXT_SIZE_PX, 13.0);
    assert_eq!(TASK_FORM_LABEL_TEXT_SIZE_PX, 12.0);
    // The theme's field gap (`--spacing(2)`).
    assert_eq!(FORM_FIELD_GAP_PX, 8.0);
    assert_eq!(FORM_CONTROL_RADIUS_PX, 8.0);
    assert_eq!(FORM_SELECT_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(FORM_SELECT_BODY_TEXT_SIZE_PX, 13.0);
    assert_eq!(FORM_SELECT_HEIGHT_PX, 32.0);
    assert_eq!(FORM_SELECT_MENU_MAX_HEIGHT_PX, 184.0);
    assert_eq!(FORM_INPUT_HEIGHT_PX, 32.0);
    assert_eq!(FORM_INPUT_TEXT_SIZE_PX, 14.0);
    assert_eq!(FORM_THREE_ROW_TEXTAREA_HEIGHT_PX, 76.0);
    assert_eq!(FORM_FIVE_ROW_TEXTAREA_HEIGHT_PX, 118.0);
    assert_eq!(FORM_DIALOG_SECTION_X_PADDING_PX, 16.0);
    assert_eq!(FORM_GRID_GAP_PX, 12.0);
    assert_eq!(FORM_SELECT_MENU_Y_PADDING_PX, 4.0);
    assert_eq!(FORM_SELECT_OPTION_GAP_PX, 8.0);
    assert_eq!(FORM_SELECT_OPTION_X_PADDING_PX, 12.0);
    assert_eq!(FORM_SELECT_OPTION_Y_PADDING_PX, 6.0);
    assert_eq!(TASK_CREATE_OVERLAY_OPACITY, 0.70);
    assert_eq!(TASK_CREATE_HEADER_Y_PADDING_PX, 12.0);
    assert_eq!(TASK_CREATE_BODY_Y_PADDING_PX, 12.0);
    assert_eq!(TASK_CREATE_BODY_GAP_PX, 12.0);
    assert_eq!(TASK_CREATE_FOOTER_Y_PADDING_PX, 12.0);
    assert_eq!(TASK_CREATE_FOOTER_GAP_PX, 8.0);
    assert_eq!(TASK_CREATE_FOOTER_BG_OPACITY, 0.40);
    assert_eq!(TASK_DETAIL_PANEL_WIDTH_PX, 384.0);
    assert_eq!(TASK_DETAIL_TITLE_TEXT_SIZE_PX, 14.0);
    assert_eq!(TASK_DETAIL_HEADER_Y_PADDING_PX, 12.0);
    assert_eq!(TASK_DETAIL_BODY_Y_PADDING_PX, 16.0);
    assert_eq!(TASK_DETAIL_BODY_GAP_PX, 16.0);
    assert_eq!(TASK_DETAIL_FOOTER_Y_PADDING_PX, 12.0);
    assert_eq!(TASK_DETAIL_STATUS_CHIP_RADIUS_PX, 8.0);
    assert_eq!(TASK_DETAIL_STATUS_CHIP_X_PADDING_PX, 10.0);
    assert_eq!(TASK_DETAIL_STATUS_CHIP_Y_PADDING_PX, 4.0);
    assert_eq!(TASK_DETAIL_STATUS_CHIP_GAP_PX, 6.0);
    assert_eq!(TASK_DETAIL_STATUS_CHIP_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_DETAIL_STATUS_CHIP_ACTIVE_BORDER_OPACITY, 0.30);
    assert_eq!(TASK_CREATE_TITLE_PLACEHOLDER, "What needs to be done?");
    assert_eq!(
        TASK_CREATE_DESCRIPTION_PLACEHOLDER,
        "Add details (optional)"
    );
    assert_eq!(TASK_CREATE_DUE_PLACEHOLDER, "Select date");
    assert_eq!(TASK_DETAIL_CLOSE_LABEL, "Close");
    assert_eq!(TASK_DETAIL_TITLE_PLACEHOLDER, "Title");
    assert_eq!(TASK_DETAIL_DESCRIPTION_PLACEHOLDER, "Add description");
    assert_eq!(TASK_DETAIL_DUE_PLACEHOLDER, "");
    assert_eq!(EVENT_DIALOG_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(EVENT_DIALOG_LABEL_FONT_FAMILY, "Monaspace Argon");
    assert_eq!(EVENT_DIALOG_TITLE_TEXT_SIZE_PX, 13.0);
    assert_eq!(EVENT_FORM_LABEL_TEXT_SIZE_PX, 12.0);
    assert_eq!(EVENT_CREATE_OVERLAY_OPACITY, 0.70);
    assert_eq!(EVENT_CREATE_HEADER_Y_PADDING_PX, 12.0);
    assert_eq!(EVENT_CREATE_BODY_Y_PADDING_PX, 12.0);
    assert_eq!(EVENT_CREATE_BODY_GAP_PX, 12.0);
    assert_eq!(EVENT_CREATE_FOOTER_Y_PADDING_PX, 12.0);
    assert_eq!(EVENT_CREATE_FOOTER_GAP_PX, 8.0);
    assert_eq!(EVENT_CREATE_FOOTER_BG_OPACITY, 0.40);
    assert_eq!(EVENT_CREATE_ACTION_GAP_PX, 8.0);
    assert_eq!(EVENT_CREATE_DELETE_X_PADDING_PX, 12.0);
    assert_eq!(EVENT_CREATE_DELETE_Y_PADDING_PX, 8.0);
    assert_eq!(EVENT_CREATE_DELETE_HOVER_BG_OPACITY, 0.10);
    assert_eq!(EVENT_COLOR_OPTION_X_PADDING_PX, 12.0);
    assert_eq!(EVENT_COLOR_OPTION_Y_PADDING_PX, 6.0);
    assert_eq!(EVENT_ALL_DAY_GAP_PX, 8.0);
    assert_eq!(EVENT_ALL_DAY_CHECK_SIZE_PX, 14.0);
    assert_eq!(EVENT_ALL_DAY_CHECK_RADIUS_PX, 4.0);
    assert_eq!(EVENT_ALL_DAY_CHECK_TEXT_SIZE_PX, 12.0);
    assert_eq!(EVENT_EDIT_LABEL, "Edit event");
    assert_eq!(EVENT_CREATE_SUBMIT_LABEL, "Create");
    assert_eq!(EVENT_SAVE_SUBMIT_LABEL, "Save");
    assert_eq!(EVENT_DELETE_LABEL, "Delete");
    assert_eq!(EVENT_CANCEL_LABEL, "Cancel");
    assert_eq!(EVENT_TITLE_PLACEHOLDER, "What's happening?");
    assert_eq!(EVENT_DATETIME_PLACEHOLDER, "");
    assert_eq!(EVENT_NOTES_PLACEHOLDER, "Add details (optional)");
}

#[test]
fn desktop_multiline_form_rows_should_match_web_reference() {
    assert_eq!(TASK_CREATE_DESCRIPTION_ROWS, 3);
    assert_eq!(TASK_DETAIL_DESCRIPTION_ROWS, 5);
    assert_eq!(EVENT_NOTES_ROWS, 3);
}

#[test]
fn desktop_task_detail_selects_should_match_web_native_select_behavior() {
    let mut item = work_item("task-1", DesktopWorkItemStatus::Todo);
    item.project_id = Some("project-1".to_string());
    item.priority = DesktopPriority::High;

    assert!(!select_task_detail_project_option_like_web(
        &mut item,
        Some("project-1".to_string())
    ));
    assert_eq!(item.updated_at, EpochMs::UNIX_EPOCH);
    assert_eq!(
        task_detail_menu_after_native_select_selection(
            Some(TaskDetailMenu::Project),
            TaskDetailMenu::Project
        ),
        None
    );
    assert_eq!(
        task_detail_menu_after_native_select_selection(
            Some(TaskDetailMenu::Status),
            TaskDetailMenu::Project
        ),
        Some(TaskDetailMenu::Status)
    );

    assert!(select_task_detail_project_option_like_web(&mut item, None));
    assert_eq!(item.project_id, None);
    assert!(item.updated_at > EpochMs::UNIX_EPOCH);

    item.updated_at = EpochMs::UNIX_EPOCH;
    assert!(!select_task_detail_status_option_like_web(
        &mut item,
        DesktopWorkItemStatus::Todo
    ));
    assert_eq!(item.updated_at, EpochMs::UNIX_EPOCH);

    assert!(select_task_detail_status_option_like_web(
        &mut item,
        DesktopWorkItemStatus::Done
    ));
    assert_eq!(item.status, DesktopWorkItemStatus::Done);
    assert!(item.updated_at > EpochMs::UNIX_EPOCH);

    item.updated_at = EpochMs::UNIX_EPOCH;
    assert!(!select_task_detail_priority_option_like_web(
        &mut item,
        DesktopPriority::High
    ));
    assert_eq!(item.updated_at, EpochMs::UNIX_EPOCH);

    assert!(select_task_detail_priority_option_like_web(
        &mut item,
        DesktopPriority::Low
    ));
    assert_eq!(item.priority, DesktopPriority::Low);
    assert!(item.updated_at > EpochMs::UNIX_EPOCH);
}

#[test]
fn desktop_task_detail_status_chips_should_update_active_status_like_web_reference() {
    let mut item = work_item("task-1", DesktopWorkItemStatus::Todo);

    click_task_detail_status_chip_like_web(&mut item, DesktopWorkItemStatus::Todo);

    assert_eq!(item.status, DesktopWorkItemStatus::Todo);
    assert!(item.updated_at > EpochMs::UNIX_EPOCH);
}

#[test]
fn task_create_submit_should_preserve_selection_like_web_reference() {
    assert_eq!(
        task_create_selected_work_item_after_submit(None, "created"),
        None
    );
    assert_eq!(
        task_create_selected_work_item_after_submit(Some("existing".to_string()), "created"),
        Some("existing".to_string())
    );
}

#[test]
fn project_filter_change_should_preserve_selected_task_like_web_reference() {
    assert_eq!(
        project_filter_selection_after_change(Some("project-2".to_string()), None),
        (Some("project-2".to_string()), None)
    );
    assert_eq!(
        project_filter_selection_after_change(
            Some("project-2".to_string()),
            Some("task-1".to_string())
        ),
        (Some("project-2".to_string()), Some("task-1".to_string()))
    );
    assert_eq!(
        project_filter_selection_after_change(None, Some("task-1".to_string())),
        (None, Some("task-1".to_string()))
    );
}

#[test]
fn desktop_project_sidebar_copy_should_match_web_reference() {
    assert_eq!(TASKS_ALL_PROJECTS_LABEL, "All tasks");
    assert_eq!(TASKS_NEW_PROJECT_LABEL, "New project");
    assert_eq!(TASKS_NEW_TASK_LABEL, "New task");
    assert_eq!(PROJECT_SIDEBAR_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(PROJECT_SIDEBAR_LABEL_FONT_FAMILY, "Monaspace Argon");
    assert_eq!(PROJECT_SIDEBAR_BORDER_OPACITY, 0.50);
    assert_eq!(PROJECT_SIDEBAR_CONTENT_X_PADDING_PX, 12.0);
    assert_eq!(PROJECT_SIDEBAR_CONTENT_Y_PADDING_PX, 8.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_STACK_GAP_PX, 2.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_HEIGHT_PX, 32.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_RADIUS_PX, 8.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_GAP_PX, 6.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_X_PADDING_PX, 8.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_TEXT_SIZE_PX, 12.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_TEXT_SIZE_PX, 12.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_HEIGHT_PX, 36.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_CONTAINER_X_PADDING_PX, 12.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_CONTAINER_BOTTOM_PADDING_PX, 12.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_GAP_PX, 6.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_X_PADDING_PX, 12.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_Y_PADDING_PX, 8.0);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_BORDER_OPACITY, 0.50);
    assert_eq!(PROJECT_SIDEBAR_FOOTER_HOVER_BORDER_OPACITY, 0.50);
    assert_eq!(PROJECT_SIDEBAR_DELETE_ICON_SIZE_PX, theme::ICON_PX);
    assert_eq!(PROJECT_SIDEBAR_ROW_ACTION_RADIUS_PX, 4.0);
    assert_eq!(PROJECT_SIDEBAR_ROW_ACTION_PADDING_PX, 2.0);
    assert_eq!(CALENDAR_NEW_EVENT_LABEL, "New event");
    assert_eq!(PROJECT_DELETE_LABEL, "Delete project");
    assert_eq!(PROJECT_DELETE_CANCEL_LABEL, "Cancel");
    assert_eq!(PROJECT_DELETE_CONFIRM_LABEL, "Delete");
    assert_eq!(PROJECT_DELETE_BODY_PADDING_PX, 16.0);
    assert_eq!(PROJECT_DELETE_BODY_GAP_PX, 16.0);
    assert_eq!(PROJECT_DELETE_ACTION_GAP_PX, 8.0);
    assert_eq!(PROJECT_DELETE_PROMPT_TEXT_SIZE_PX, 14.0);
}

#[test]
fn desktop_tasks_header_typography_should_match_web_reference() {
    assert_eq!(TASKS_HEADER_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASKS_HEADER_CONTROL_GAP_PX, 4.0);
    assert_eq!(TASKS_HEADER_CONTROL_RADIUS_PX, 8.0);
    assert_eq!(TASKS_HEADER_NEW_TASK_LEFT_MARGIN_PX, 4.0);
}

#[test]
fn desktop_dialog_metrics_should_match_web_reference() {
    assert_eq!(DESKTOP_DIALOG_MD_WIDTH_PX, 448.0);
    assert_eq!(DESKTOP_DIALOG_LG_WIDTH_PX, 576.0);
    // Modal dialogs take the bruhs `.dialog` radius, `rounded-mango`.
    assert_eq!(DESKTOP_DIALOG_RADIUS_PX, 22.0);
    assert_eq!(DESKTOP_MODAL_TITLE_TEXT_SIZE_PX, 16.0);
    assert_eq!(DESKTOP_MODAL_OVERLAY_OPACITY, 0.70);
    assert_eq!(DESKTOP_MODAL_HEADER_X_PADDING_PX, 16.0);
    assert_eq!(DESKTOP_MODAL_HEADER_Y_PADDING_PX, 10.0);
    assert_eq!(bruhs_ui::dialog::DIALOG_EDGE_GAP_PX, 32.0);
    assert_eq!(DESKTOP_MODAL_FOCUS_TRAP_KEY, "tab");
    assert_eq!(DESKTOP_MODAL_FOCUS_START_TAB_INDEX, 0);
    assert_eq!(DESKTOP_MODAL_FOCUS_END_TAB_INDEX, 999);
    assert_eq!(SETTINGS_CODE_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(SETTINGS_CLOSE_BUTTON_SIZE_PX, theme::CONTROL_SM_PX);
    assert_eq!(SETTINGS_CONTROL_RADIUS_PX, 8.0);
    assert_eq!(SETTINGS_BODY_X_PADDING_PX, 24.0);
    assert_eq!(SETTINGS_BODY_Y_PADDING_PX, 20.0);
    assert_eq!(SETTINGS_BODY_GAP_PX, 24.0);
    assert_eq!(SETTINGS_SECTION_GAP_PX, 8.0);
    assert_eq!(SETTINGS_META_TEXT_SIZE_PX, 12.0);
    assert_eq!(SETTINGS_CODE_RADIUS_PX, 4.0);
    assert_eq!(SETTINGS_MODEL_ROW_MIN_HEIGHT_PX, 44.0);
    assert_eq!(SETTINGS_ROW_TEXT_GAP_PX, 4.0);
    assert_eq!(SETTINGS_MODEL_LABEL_TEXT_SIZE_PX, 13.0);
    assert_eq!(SETTINGS_CLOSE_LABEL, "Close settings");
}

#[test]
fn desktop_task_status_glyphs_should_match_web_reference() {
    let glyphs = DesktopWorkItemStatus::all()
        .iter()
        .map(|status| (status.as_str(), status.glyph()))
        .collect::<Vec<_>>();

    assert_eq!(
        glyphs,
        vec![
            ("backlog", "⬚"),
            ("todo", "⃝"),
            ("in_progress", "◐"),
            ("done", "●"),
            ("canceled", "⊘"),
        ]
    );
}

#[test]
fn desktop_priority_glyphs_should_match_web_reference() {
    let glyphs = DesktopPriority::all()
        .iter()
        .map(|priority| (priority.as_str(), priority.glyph()))
        .collect::<Vec<_>>();

    assert_eq!(
        glyphs,
        vec![
            ("none", ""),
            ("urgent", "‼"),
            ("high", "▲"),
            ("medium", "◆"),
            ("low", "▼"),
        ]
    );
}

#[test]
fn desktop_task_board_columns_should_match_web_reference() {
    let columns = DesktopWorkItemStatus::board_columns()
        .iter()
        .map(|status| status.as_str())
        .collect::<Vec<_>>();

    assert_eq!(columns, vec!["backlog", "todo", "in_progress", "done"]);
}

#[test]
fn desktop_task_board_typography_should_match_web_reference() {
    assert_eq!(TASK_BOARD_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASK_BOARD_PADDING_PX, 16.0);
    assert_eq!(TASK_BOARD_GAP_PX, 12.0);
    assert_eq!(TASK_BOARD_COLUMN_MIN_WIDTH_PX, 190.0);
    assert_eq!(TASK_BOARD_COLUMN_RADIUS_PX, 8.0);
    assert_eq!(TASK_BOARD_DRAG_OVER_RING_PX, 2.0);
    assert_eq!(TASK_BOARD_DRAG_OVER_RING_OPACITY, 0.40);
    assert_eq!(TASK_BOARD_COLUMN_COMPLETED_OPACITY, 0.70);
    assert_eq!(TASK_BOARD_COLUMN_COMPLETED_BG_OPACITY, 0.50);
    assert_eq!(TASK_BOARD_COLUMN_ACTIVE_BG_OPACITY, 0.30);
    assert_eq!(TASK_BOARD_HEADER_X_PADDING_PX, 12.0);
    assert_eq!(TASK_BOARD_HEADER_Y_PADDING_PX, 10.0);
    assert_eq!(TASK_BOARD_HEADER_GAP_PX, 8.0);
    assert_eq!(TASK_BOARD_HEADER_DOT_SIZE_PX, 8.0);
    assert_eq!(TASK_BOARD_HEADER_DOT_RADIUS_PX, 999.0);
    assert_eq!(TASK_BOARD_COUNT_RADIUS_PX, 999.0);
    assert_eq!(TASK_BOARD_COUNT_X_PADDING_PX, 6.0);
    assert_eq!(TASK_BOARD_COUNT_BG_OPACITY, 0.50);
    assert_eq!(TASK_BOARD_HEADER_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_BOARD_BODY_PADDING_PX, 8.0);
    assert_eq!(TASK_BOARD_BODY_GAP_PX, 8.0);
    assert_eq!(TASK_BOARD_EMPTY_Y_PADDING_PX, 16.0);
    assert_eq!(TASK_BOARD_COUNT_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_CARD_RADIUS_PX, 8.0);
    assert_eq!(TASK_CARD_PADDING_PX, 12.0);
    assert_eq!(TASK_CARD_GAP_PX, 8.0);
    assert_eq!(TASK_CARD_TOP_ROW_GAP_PX, 8.0);
    assert_eq!(TASK_CARD_BORDER_OPACITY, 0.30);
    assert_eq!(TASK_CARD_BG_OPACITY, 0.60);
    assert_eq!(TASK_CARD_HOVER_BORDER_OPACITY, 0.50);
    assert_eq!(TASK_DRAG_PREVIEW_RADIUS_PX, 6.0);
    assert_eq!(TASK_DRAG_PREVIEW_BORDER_OPACITY, 0.45);
    assert_eq!(TASK_DRAG_PREVIEW_BG_OPACITY, 0.92);
    assert_eq!(TASK_CARD_PRIORITY_MARGIN_TOP_PX, 2.0);
    assert_eq!(TASK_CARD_TITLE_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_CARD_DUE_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_PRIORITY_EMPTY_OPACITY, 0.20);
}

#[test]
fn desktop_task_list_typography_should_match_web_reference() {
    assert_eq!(TASK_LIST_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASK_LIST_HEADER_HEIGHT_PX, 34.0);
    assert_eq!(TASK_LIST_HEADER_X_PADDING_PX, 20.0);
    assert_eq!(TASK_LIST_HEADER_GAP_PX, 8.0);
    assert_eq!(TASK_LIST_HEADER_BORDER_OPACITY, 0.50);
    assert_eq!(TASK_LIST_HEADER_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_LIST_BODY_Y_PADDING_PX, 4.0);
    assert_eq!(TASK_LIST_STATUS_SLOT_WIDTH_PX, 24.0);
    assert_eq!(TASK_LIST_PRIORITY_COLUMN_WIDTH_PX, 32.0);
    assert_eq!(TASK_LIST_DUE_COLUMN_WIDTH_PX, 80.0);
    assert_eq!(TASK_ROW_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASK_ROW_RADIUS_PX, 8.0);
    assert_eq!(TASK_ROW_X_PADDING_PX, 20.0);
    assert_eq!(TASK_ROW_Y_PADDING_PX, 8.0);
    assert_eq!(TASK_ROW_GAP_PX, 8.0);
    assert_eq!(TASK_ROW_STATUS_DOT_SIZE_PX, 10.0);
    assert_eq!(TASK_ROW_STATUS_DOT_RADIUS_PX, 999.0);
    assert_eq!(TASK_ROW_TITLE_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_ROW_DUE_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASK_PRIORITY_BAR_WIDTH_PX, 2.0);
    assert_eq!(TASK_PRIORITY_BAR_GAP_PX, 1.0);
    assert_eq!(TASK_PRIORITY_BAR_RADIUS_PX, 999.0);
    assert_eq!(TASK_PRIORITY_BAR_HEIGHTS_PX, [4.0, 6.0, 8.0, 10.0]);
}

#[test]
fn desktop_calendar_modes_should_match_web_reference() {
    let modes = [
        DesktopCalendarMode::Day,
        DesktopCalendarMode::Week,
        DesktopCalendarMode::Month,
    ]
    .iter()
    .map(|mode| (mode.as_str(), mode.label()))
    .collect::<Vec<_>>();

    assert_eq!(
        modes,
        vec![("day", "Day"), ("week", "Week"), ("month", "Month")]
    );
    assert_eq!(CALENDAR_PREVIOUS_LABEL, "Previous");
    assert_eq!(CALENDAR_NEXT_LABEL, "Next");
    assert_eq!(CALENDAR_NEW_EVENT_LABEL, "New event");
    assert_eq!(CALENDAR_TASK_DUE_LABEL, "Task due");
    assert_eq!(CALENDAR_BODY_FONT_FAMILY, "Monaspace Neon");
    // Web text-body-sm and text-label are 13px; text-label-sm is 12px.
    assert_eq!(CALENDAR_NAV_TEXT_SIZE_PX, 13.0);
    assert_eq!(CALENDAR_TODAY_TEXT_SIZE_PX, 13.0);
    assert_eq!(CALENDAR_DATE_TEXT_SIZE_PX, 13.0);
    assert_eq!(CALENDAR_PILL_TEXT_SIZE_PX, 12.0);
    assert_eq!(CALENDAR_TIMEGRID_HEADER_TEXT_SIZE_PX, 13.0);
    assert_eq!(CALENDAR_TIMEGRID_HOUR_TEXT_SIZE_PX, 12.0);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_TEXT_SIZE_PX, 12.0);
    assert_eq!(DESKTOP_TIMEGRID_NOW_DOT_PX, 8.0);
    assert_eq!(DESKTOP_TIMEGRID_RESIZE_HANDLE_PX, 6.0);
    assert_eq!(TIMEGRID_DRAG_PREVIEW_RADIUS_PX, 6.0);
    assert_eq!(TIMEGRID_DRAG_PREVIEW_BORDER_OPACITY, 0.55);
    assert_eq!(TIMEGRID_DRAG_PREVIEW_BG_OPACITY, 0.32);
}

#[test]
fn desktop_calendar_title_formatting_should_match_web_reference() {
    let may_four = Date::new(2026, 5, 4).expect("test date should be valid");
    let may_thirty_one = Date::new(2026, 5, 31).expect("test date should be valid");

    assert_eq!(format_month_year(may_four), "May 2026");
    assert_eq!(format_full_date(may_four), "May 4, 2026");
    assert_eq!(format_week_range(may_four), "May 3 to 9, 2026");
    assert_eq!(format_week_range(may_thirty_one), "May 31 to Jun 6, 2026");
}

#[test]
fn desktop_calendar_metrics_should_match_web_reference() {
    assert_eq!(CALENDAR_HEADER_BORDER_OPACITY, 0.40);
    assert_eq!(CALENDAR_HEADER_TITLE_GROUP_GAP_PX, 12.0);
    assert_eq!(CALENDAR_NAV_GROUP_GAP_PX, 4.0);
    assert_eq!(CALENDAR_NAV_BUTTON_SIZE_PX, 32.0);
    assert_eq!(CALENDAR_CONTROL_RADIUS_PX, 8.0);
    // Web's padding less the 1px border that stands in for its focus ring.
    assert_eq!(CALENDAR_TODAY_X_PADDING_PX, 7.0);
    assert_eq!(CALENDAR_ACTION_GROUP_GAP_PX, 8.0);
    assert_eq!(CALENDAR_MONTH_TODAY_SIZE_PX, 20.0);
    assert_eq!(CALENDAR_MONTH_TODAY_RADIUS_PX, 999.0);
    assert_eq!(CALENDAR_MONTH_CELL_PADDING_PX, 6.0);
    assert_eq!(CALENDAR_MONTH_CELL_BORDER_OPACITY, 0.30);
    assert_eq!(CALENDAR_WEEKDAY_X_PADDING_PX, 8.0);
    assert_eq!(CALENDAR_WEEKDAY_Y_PADDING_PX, 6.0);
    assert_eq!(CALENDAR_PILL_DOT_SIZE_PX, 6.0);
    assert_eq!(CALENDAR_PILL_DOT_RADIUS_PX, 999.0);
    assert_eq!(CALENDAR_TIMEGRID_AXIS_WIDTH_PX, 56.0);
    assert_eq!(CALENDAR_TIMEGRID_HEADER_X_PADDING_PX, 8.0);
    assert_eq!(CALENDAR_TIMEGRID_HEADER_Y_PADDING_PX, 6.0);
    assert_eq!(CALENDAR_TIMEGRID_HEADER_BORDER_OPACITY, 0.40);
    assert_eq!(CALENDAR_TIMEGRID_COLUMN_BORDER_OPACITY, 0.30);
    assert_eq!(CALENDAR_TIMEGRID_HOUR_X_PADDING_PX, 6.0);
    assert_eq!(CALENDAR_TIMEGRID_HOUR_TOP_PADDING_PX, 2.0);
    assert_eq!(CALENDAR_TIMEGRID_HOUR_LABEL_BORDER_OPACITY, 0.40);
    assert_eq!(CALENDAR_TIMEGRID_HOUR_SLOT_BORDER_OPACITY, 0.30);
    assert_eq!(CALENDAR_TIMEGRID_NOW_LINE_HEIGHT_PX, 1.0);
    assert_eq!(CALENDAR_TIMEGRID_NOW_DOT_OFFSET_PX, -4.0);
    assert_eq!(CALENDAR_TIMEGRID_NOW_DOT_RADIUS_PX, 999.0);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_INSET_PX, 2.0);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_RADIUS_PX, 8.0);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_X_PADDING_PX, 6.0);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_Y_PADDING_PX, 4.0);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_BORDER_OPACITY, 0.40);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_BG_OPACITY, 0.30);
    assert_eq!(CALENDAR_TIMEGRID_EVENT_HOVER_BG_OPACITY, 0.34);
}

#[test]
fn desktop_calendar_weekday_headers_should_match_web_reference() {
    assert_eq!(
        WEEKDAY_NAMES,
        &["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
    );
}

#[test]
fn desktop_event_color_options_should_match_web_reference() {
    assert_eq!(
        EVENT_COLOR_OPTIONS,
        &[
            ("persimmon", "Persimmon"),
            ("blueberry", "Blueberry"),
            ("pandan", "Pandan"),
            ("lychee", "Lychee"),
            ("durian", "Durian"),
            ("mangosteen", "Mangosteen"),
            ("dragonfruit", "Dragonfruit"),
        ]
    );
    assert_eq!(
        event_color(Some("persimmon")),
        crate::theme::persimmon_400()
    );
    assert_eq!(event_color(None), crate::theme::rambutan_500());
    assert_eq!(
        event_timegrid_surface_color(Some("blueberry")),
        crate::theme::blueberry_500()
    );
    assert_eq!(
        event_timegrid_surface_color(None),
        crate::theme::rambutan_500()
    );
    assert_eq!(
        event_timegrid_text_color(Some("pandan")),
        crate::theme::pandan_100()
    );
    assert_eq!(
        event_timegrid_text_color(None),
        crate::theme::rambutan_100()
    );
}

#[test]
fn default_event_start_should_round_up_to_next_half_hour() {
    assert_eq!(
        default_event_start(dt(2026, 5, 4, 10, 7)),
        dt(2026, 5, 4, 10, 30)
    );
}

#[test]
fn default_event_start_should_roll_to_next_day() {
    assert_eq!(
        default_event_start(dt(2026, 5, 4, 23, 59)),
        dt(2026, 5, 5, 0, 0)
    );
}

#[test]
fn event_form_datetime_should_round_trip_without_seconds() {
    let value = dt(2026, 5, 4, 9, 30);
    assert_eq!(
        parse_event_form_datetime(&format_event_form_datetime(value)),
        Some(value)
    );
}

#[test]
fn event_dialog_open_should_preserve_calendar_anchor_like_web_reference() {
    let current_anchor = Date::new(2026, 7, 15).expect("test date should be valid");
    let event_start_at = dt(2026, 5, 4, 9, 0);

    assert_eq!(
        calendar_anchor_after_event_dialog_open(current_anchor, event_start_at),
        current_anchor
    );
}

#[test]
fn normalize_event_form_times_should_extend_end_after_start() {
    let start = dt(2026, 5, 4, 9, 0);
    let end = dt(2026, 5, 4, 8, 0);
    assert_eq!(
        normalize_event_form_times(start, end, false),
        (start, dt(2026, 5, 4, 10, 0))
    );
}

#[test]
fn normalize_event_form_times_should_convert_all_day_to_midnight_range() {
    let start = dt(2026, 5, 4, 9, 30);
    let end = dt(2026, 5, 4, 12, 0);
    assert_eq!(
        normalize_event_form_times(start, end, true),
        (dt(2026, 5, 4, 0, 0), dt(2026, 5, 5, 0, 0))
    );
}

#[test]
fn event_form_times_from_inputs_should_match_web_invalid_datetime_fallbacks() {
    let fallback_now = dt(2026, 5, 4, 9, 2);
    assert_eq!(
        event_form_times_from_inputs("not-a-date", "also-bad", false, fallback_now),
        (dt(2026, 5, 4, 9, 30), dt(2026, 5, 4, 10, 30))
    );
    assert_eq!(
        event_form_times_from_inputs("2026-05-04T11:00", "also-bad", false, fallback_now),
        (dt(2026, 5, 4, 11, 0), dt(2026, 5, 4, 12, 0))
    );
    assert_eq!(
        event_form_times_from_inputs("not-a-date", "also-bad", true, fallback_now),
        (dt(2026, 5, 4, 0, 0), dt(2026, 5, 5, 0, 0))
    );
}

#[test]
fn work_item_due_on_should_match_local_date_string() {
    let item = DesktopWorkItem {
        source: None,
        id: "task-1".to_string(),
        project_id: None,
        title: "Ship parity".to_string(),
        description: None,
        status: DesktopWorkItemStatus::Todo,
        priority: DesktopPriority::Medium,
        due_date: Some("2026-05-04".to_string()),
        planning: WorkItemPlanning::default(),
        updated_at: EpochMs::UNIX_EPOCH,
    };

    assert!(work_item_due_on(
        &item,
        Date::new(2026, 5, 4).expect("test date should be valid")
    ));
}

#[test]
fn format_desktop_due_date_should_match_web_relative_labels() {
    let today = Date::new(2026, 5, 4).expect("test date should be valid");

    assert_eq!(
        format_desktop_due_date("2026-05-04", today).map(|(label, _)| label),
        Some("today".to_string())
    );
    assert_eq!(
        format_desktop_due_date("2026-05-05", today).map(|(label, _)| label),
        Some("tomorrow".to_string())
    );
    assert_eq!(
        format_desktop_due_date("2026-05-06", today).map(|(label, _)| label),
        Some("May 6".to_string())
    );
    assert!(format_desktop_due_date("not-a-date", today).is_none());
}

#[test]
fn project_task_count_should_only_count_matching_project_items() {
    let mut first = work_item("task-1", DesktopWorkItemStatus::Todo);
    first.project_id = Some("project-1".to_string());
    let mut second = work_item("task-2", DesktopWorkItemStatus::Todo);
    second.project_id = Some("project-2".to_string());
    let mut third = work_item("task-3", DesktopWorkItemStatus::Todo);
    third.project_id = Some("project-1".to_string());

    assert_eq!(project_task_count(&[first, second, third], "project-1"), 2);
}

#[test]
fn selected_project_name_should_match_web_missing_project_fallback() {
    let projects = vec![DesktopProject {
        id: "project-1".to_string(),
        name: "Roadmap".to_string(),
    }];

    assert_eq!(selected_project_name_like_web(&projects, None), "All tasks");
    assert_eq!(
        selected_project_name_like_web(&projects, Some("project-1")),
        "Roadmap"
    );
    assert_eq!(
        selected_project_name_like_web(&projects, Some("missing")),
        "Project"
    );
}

#[test]
fn project_delete_prompt_should_match_web_pluralization() {
    assert_eq!(
        project_delete_prompt("Roadmap", 1),
        "Delete project \"Roadmap\" and 1 task?"
    );
    assert_eq!(
        project_delete_prompt("Roadmap", 2),
        "Delete project \"Roadmap\" and 2 tasks?"
    );
}

#[test]
fn move_work_item_to_status_should_update_matching_item() {
    let mut items = vec![work_item("task-1", DesktopWorkItemStatus::Todo)];

    assert!(move_work_item_to_status(
        &mut items,
        "task-1",
        DesktopWorkItemStatus::Done
    ));
    assert_eq!(items[0].status, DesktopWorkItemStatus::Done);
    assert!(items[0].updated_at > EpochMs::UNIX_EPOCH);
}

#[test]
fn move_work_item_to_status_should_noop_when_status_already_matches() {
    let mut items = vec![work_item("task-1", DesktopWorkItemStatus::Todo)];

    assert!(!move_work_item_to_status(
        &mut items,
        "task-1",
        DesktopWorkItemStatus::Todo
    ));
    assert_eq!(items[0].updated_at, EpochMs::UNIX_EPOCH);
}

#[test]
fn move_work_item_to_status_should_noop_when_item_is_missing() {
    let mut items = vec![work_item("task-1", DesktopWorkItemStatus::Todo)];

    assert!(!move_work_item_to_status(
        &mut items,
        "missing",
        DesktopWorkItemStatus::Done
    ));
    assert_eq!(items[0].status, DesktopWorkItemStatus::Todo);
}

#[test]
fn activation_keys_should_match_web_button_keyboard_behavior() {
    assert!(is_web_checkbox_activation_key("space"));
    assert!(!is_web_checkbox_activation_key("enter"));
}

#[test]
fn snap_timegrid_offset_seconds_should_snap_to_fifteen_minutes() {
    assert_eq!(
        snap_timegrid_offset_seconds(DESKTOP_HOUR_ROW_PX * 1.20),
        4500
    );
}

#[test]
fn move_timegrid_event_to_should_snap_and_preserve_duration() {
    let mut event = event("event", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 10, 30));
    let date = Date::new(2026, 5, 5).expect("test date should be valid");
    let pointer_y = DESKTOP_HOUR_ROW_PX * 13.18 + 8.0;

    assert!(move_timegrid_event_to(&mut event, date, pointer_y, 8.0));
    assert_eq!(event.start_at, dt(2026, 5, 5, 13, 15));
    assert_eq!(event.end_at, dt(2026, 5, 5, 14, 45));
}

#[test]
fn move_timegrid_event_to_should_preserve_short_duration_like_web() {
    let mut event = event("event", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 9, 10));
    let date = Date::new(2026, 5, 5).expect("test date should be valid");
    let pointer_y = DESKTOP_HOUR_ROW_PX * 13.18;

    assert!(move_timegrid_event_to(&mut event, date, pointer_y, 0.0));
    assert_eq!(event.start_at, dt(2026, 5, 5, 13, 15));
    assert_eq!(event.end_at, dt(2026, 5, 5, 13, 25));
}

#[test]
fn move_timegrid_event_to_should_clamp_inside_target_day() {
    let mut event = event("event", dt(2026, 5, 4, 22, 30), dt(2026, 5, 5, 1, 0));
    let date = Date::new(2026, 5, 6).expect("test date should be valid");

    assert!(move_timegrid_event_to(
        &mut event,
        date,
        DESKTOP_HOUR_ROW_PX * 23.75,
        0.0
    ));
    assert_eq!(event.start_at, dt(2026, 5, 6, 21, 30));
    assert_eq!(event.end_at, dt(2026, 5, 7, 0, 0));
}

#[test]
fn resize_timegrid_event_end_to_should_snap_and_enforce_min_duration() {
    let mut event = event("event", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 10, 0));
    let date = Date::new(2026, 5, 4).expect("test date should be valid");

    assert!(resize_timegrid_event_end_to(
        &mut event,
        date,
        DESKTOP_HOUR_ROW_PX * 9.05
    ));
    assert_eq!(event.end_at, dt(2026, 5, 4, 9, 15));
}

#[test]
fn lay_out_timegrid_events_should_split_overlapping_events_into_lanes() {
    let date = Date::new(2026, 5, 4).expect("test date should be valid");
    let events = vec![
        event("a", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 10, 0)),
        event("b", dt(2026, 5, 4, 9, 30), dt(2026, 5, 4, 10, 30)),
        event("c", dt(2026, 5, 4, 11, 0), dt(2026, 5, 4, 12, 0)),
    ];

    let laid_out = lay_out_timegrid_events(&events, date);

    assert_eq!(
        laid_out
            .iter()
            .map(|event| (event.event.id.as_str(), event.lane, event.lanes))
            .collect::<Vec<_>>(),
        vec![("a", 0, 2), ("b", 1, 2), ("c", 0, 2)]
    );
}

#[test]
fn lay_out_timegrid_events_should_preserve_same_start_order_like_web_reference() {
    let date = Date::new(2026, 5, 4).expect("test date should be valid");
    let events = vec![
        event("long", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 11, 0)),
        event("short", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 10, 0)),
    ];

    let laid_out = lay_out_timegrid_events(&events, date);

    assert_eq!(
        laid_out
            .iter()
            .map(|event| (event.event.id.as_str(), event.lane, event.lanes))
            .collect::<Vec<_>>(),
        vec![("long", 0, 2), ("short", 1, 2)]
    );
}

#[test]
fn lay_out_timegrid_events_should_use_web_minimum_display_height() {
    let date = Date::new(2026, 5, 4).expect("test date should be valid");
    let events = vec![event("short", dt(2026, 5, 4, 9, 0), dt(2026, 5, 4, 9, 15))];

    let laid_out = lay_out_timegrid_events(&events, date);

    assert_eq!(DESKTOP_TIMEGRID_MIN_DISPLAY_SECONDS, 30 * 60);
    assert_eq!(DESKTOP_TIMEGRID_MIN_DISPLAY_PX, 20.0);
    assert_eq!(laid_out.len(), 1);
    assert_eq!(laid_out[0].height_px, 20.0);
}

#[test]
fn lay_out_timegrid_events_should_skip_all_day_events() {
    let date = Date::new(2026, 5, 4).expect("test date should be valid");
    let mut all_day = event("all-day", dt(2026, 5, 4, 0, 0), dt(2026, 5, 5, 0, 0));
    all_day.all_day = true;

    assert!(lay_out_timegrid_events(&[all_day], date).is_empty());
}
