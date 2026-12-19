mod settings_workflows;
mod thread_branch_picker;
mod thread_details_scripts;
mod thread_resource_flow;
mod unified_projects;
use super::threads_ui::{
    step_thread_index, thread_link, thread_selection_after_delete, THREAD_TITLE_GENERAL,
};
use super::Overlay;
use super::TaskGlyph;
use super::{
    calendar_anchor_after_event_dialog_open, canonical_project_location,
    click_task_detail_status_chip_like_web, default_event_start,
    desktop_model_provider_groups_like_web, desktop_state_backup_path, event_color,
    event_form_times_from_inputs, event_timegrid_surface_color, event_timegrid_text_color,
    focused_input_should_receive_plain_shortcut, format_desktop_due_date,
    format_event_form_datetime, format_full_date, format_month_year, format_week_range,
    home_dir_path, initial_active_thread_id_after_start, initial_active_view_after_start,
    initial_calendar_anchor_after_start, initial_calendar_mode_after_start,
    initial_permission_mode_from_persisted, initial_selected_calendar_event_after_start,
    initial_selected_project_after_start, initial_selected_work_item_after_start,
    initial_sidebar_visible_after_start, is_web_checkbox_activation_key, lay_out_timegrid_events,
    load_desktop_state_from_path, load_desktop_state_with_backup, move_timegrid_event_to,
    move_work_item_to_status, normalize_event_form_times, parse_event_form_datetime,
    permission_mode_after_cycle, project_delete_prompt, project_filter_selection_after_change,
    project_picker_directory_error_like_web, project_task_count, provider_label,
    push_recent_project, read_project_directory, resize_timegrid_event_end_to,
    restored_thread_model_id, restored_thread_permission_mode, right_panel_after_toggle,
    select_task_detail_priority_option_like_web, select_task_detail_project_option_like_web,
    select_task_detail_status_option_like_web, selected_project_name_like_web, showing_surface,
    snap_timegrid_offset_seconds, task_create_selected_work_item_after_submit,
    task_detail_menu_after_native_select_selection, tasks_panel_visibility_after_toggle,
    work_item_due_on, write_desktop_state_atomically, AgentProvider, AppView, ClosePanel,
    DesktopCalendarEvent, DesktopCalendarMode, DesktopPriority, DesktopProject,
    DesktopProjectLocation, DesktopTaskViewMode, DesktopWorkItem, DesktopWorkItemStatus,
    FocusCommandBar, OpenLocalServers, OpenProjectPicker, OpenSettings, PermissionMode,
    PersistedThread, PersistedWorkspaceState, RightPanelSurface, TaskCreateMenu, TaskDetailMenu,
    ToggleDiff, TogglePanel, WorkItemPlanning, Workspace, CALENDAR_ACTION_GROUP_GAP_PX,
    CALENDAR_BODY_FONT_FAMILY, CALENDAR_CONTROL_RADIUS_PX, CALENDAR_DATE_TEXT_SIZE_PX,
    CALENDAR_HEADER_BORDER_OPACITY, CALENDAR_HEADER_TITLE_GROUP_GAP_PX,
    CALENDAR_MONTH_CELL_BORDER_OPACITY, CALENDAR_MONTH_CELL_PADDING_PX,
    CALENDAR_MONTH_TODAY_RADIUS_PX, CALENDAR_MONTH_TODAY_SIZE_PX, CALENDAR_NAV_BUTTON_SIZE_PX,
    CALENDAR_NAV_GROUP_GAP_PX, CALENDAR_NAV_TEXT_SIZE_PX, CALENDAR_NEW_EVENT_LABEL,
    CALENDAR_NEXT_LABEL, CALENDAR_PILL_DOT_RADIUS_PX, CALENDAR_PILL_DOT_SIZE_PX,
    CALENDAR_PILL_TEXT_SIZE_PX, CALENDAR_PREVIOUS_LABEL, CALENDAR_TASK_DUE_LABEL,
    CALENDAR_TIMEGRID_AXIS_WIDTH_PX, CALENDAR_TIMEGRID_COLUMN_BORDER_OPACITY,
    CALENDAR_TIMEGRID_EVENT_BG_OPACITY, CALENDAR_TIMEGRID_EVENT_BORDER_OPACITY,
    CALENDAR_TIMEGRID_EVENT_HOVER_BG_OPACITY, CALENDAR_TIMEGRID_EVENT_INSET_PX,
    CALENDAR_TIMEGRID_EVENT_RADIUS_PX, CALENDAR_TIMEGRID_EVENT_TEXT_SIZE_PX,
    CALENDAR_TIMEGRID_EVENT_X_PADDING_PX, CALENDAR_TIMEGRID_EVENT_Y_PADDING_PX,
    CALENDAR_TIMEGRID_HEADER_BORDER_OPACITY, CALENDAR_TIMEGRID_HEADER_TEXT_SIZE_PX,
    CALENDAR_TIMEGRID_HEADER_X_PADDING_PX, CALENDAR_TIMEGRID_HEADER_Y_PADDING_PX,
    CALENDAR_TIMEGRID_HOUR_LABEL_BORDER_OPACITY, CALENDAR_TIMEGRID_HOUR_SLOT_BORDER_OPACITY,
    CALENDAR_TIMEGRID_HOUR_TEXT_SIZE_PX, CALENDAR_TIMEGRID_HOUR_TOP_PADDING_PX,
    CALENDAR_TIMEGRID_HOUR_X_PADDING_PX, CALENDAR_TIMEGRID_NOW_DOT_OFFSET_PX,
    CALENDAR_TIMEGRID_NOW_DOT_RADIUS_PX, CALENDAR_TIMEGRID_NOW_LINE_HEIGHT_PX,
    CALENDAR_TODAY_TEXT_SIZE_PX, CALENDAR_TODAY_X_PADDING_PX, CALENDAR_WEEKDAY_X_PADDING_PX,
    CALENDAR_WEEKDAY_Y_PADDING_PX, CHAT_NO_ACTIVE_THREAD_LABEL, CHAT_NO_ACTIVE_THREAD_TEXT_SIZE_PX,
    COMMAND_ACTIONS, COMMAND_BAR_ACTION_RADIUS_PX, COMMAND_BAR_ACTION_TEXT_SIZE_PX,
    COMMAND_BAR_ACTION_X_PADDING_PX, COMMAND_BAR_ACTION_Y_PADDING_PX, COMMAND_BAR_BODY_FONT_FAMILY,
    COMMAND_BAR_EMPTY_X_PADDING_PX, COMMAND_BAR_EMPTY_Y_PADDING_PX, COMMAND_BAR_FOOTER_HINT_GAP_PX,
    COMMAND_BAR_FOOTER_TEXT_SIZE_PX, COMMAND_BAR_FOOTER_X_PADDING_PX,
    COMMAND_BAR_FOOTER_Y_PADDING_PX, COMMAND_BAR_GROUP_BOTTOM_PADDING_PX,
    COMMAND_BAR_GROUP_TEXT_SIZE_PX, COMMAND_BAR_GROUP_TOP_PADDING_PX,
    COMMAND_BAR_GROUP_X_PADDING_PX, COMMAND_BAR_INPUT_PLACEHOLDER, COMMAND_BAR_INPUT_TEXT_SIZE_PX,
    COMMAND_BAR_INPUT_X_PADDING_PX, COMMAND_BAR_INPUT_Y_PADDING_PX, COMMAND_BAR_LABEL_FONT_FAMILY,
    COMMAND_BAR_LIST_MAX_HEIGHT_PX, COMMAND_BAR_LIST_X_PADDING_PX, COMMAND_BAR_LIST_Y_PADDING_PX,
    COMMAND_BAR_OVERLAY_OPACITY, DESKTOP_DIALOG_LG_WIDTH_PX, DESKTOP_DIALOG_MD_WIDTH_PX,
    DESKTOP_DIALOG_RADIUS_PX, DESKTOP_HOUR_ROW_PX, DESKTOP_MODAL_FOCUS_END_TAB_INDEX,
    DESKTOP_MODAL_FOCUS_START_TAB_INDEX, DESKTOP_MODAL_FOCUS_TRAP_KEY,
    DESKTOP_MODAL_HEADER_X_PADDING_PX, DESKTOP_MODAL_HEADER_Y_PADDING_PX,
    DESKTOP_MODAL_OVERLAY_OPACITY, DESKTOP_MODAL_TITLE_TEXT_SIZE_PX,
    DESKTOP_TEXT_INPUT_GUARDED_SHORTCUTS, DESKTOP_TIMEGRID_MIN_DISPLAY_PX,
    DESKTOP_TIMEGRID_MIN_DISPLAY_SECONDS, DESKTOP_TIMEGRID_NOW_DOT_PX,
    DESKTOP_TIMEGRID_RESIZE_HANDLE_PX, EVENT_ALL_DAY_CHECK_RADIUS_PX, EVENT_ALL_DAY_CHECK_SIZE_PX,
    EVENT_ALL_DAY_CHECK_TEXT_SIZE_PX, EVENT_ALL_DAY_GAP_PX, EVENT_CANCEL_LABEL,
    EVENT_COLOR_OPTIONS, EVENT_COLOR_OPTION_X_PADDING_PX, EVENT_COLOR_OPTION_Y_PADDING_PX,
    EVENT_CREATE_ACTION_GAP_PX, EVENT_CREATE_BODY_GAP_PX, EVENT_CREATE_BODY_Y_PADDING_PX,
    EVENT_CREATE_DELETE_HOVER_BG_OPACITY, EVENT_CREATE_DELETE_X_PADDING_PX,
    EVENT_CREATE_DELETE_Y_PADDING_PX, EVENT_CREATE_FOOTER_BG_OPACITY, EVENT_CREATE_FOOTER_GAP_PX,
    EVENT_CREATE_FOOTER_Y_PADDING_PX, EVENT_CREATE_HEADER_Y_PADDING_PX,
    EVENT_CREATE_OVERLAY_OPACITY, EVENT_CREATE_SUBMIT_LABEL, EVENT_DATETIME_PLACEHOLDER,
    EVENT_DELETE_LABEL, EVENT_DIALOG_BODY_FONT_FAMILY, EVENT_DIALOG_LABEL_FONT_FAMILY,
    EVENT_DIALOG_TITLE_TEXT_SIZE_PX, EVENT_EDIT_LABEL, EVENT_FORM_LABEL_TEXT_SIZE_PX,
    EVENT_NOTES_PLACEHOLDER, EVENT_NOTES_ROWS, EVENT_SAVE_SUBMIT_LABEL, EVENT_TITLE_PLACEHOLDER,
    FORM_CONTROL_RADIUS_PX, FORM_DIALOG_SECTION_X_PADDING_PX, FORM_FIELD_GAP_PX,
    FORM_FIVE_ROW_TEXTAREA_HEIGHT_PX, FORM_GRID_GAP_PX, FORM_INPUT_HEIGHT_PX,
    FORM_INPUT_TEXT_SIZE_PX, FORM_SELECT_BODY_FONT_FAMILY, FORM_SELECT_BODY_TEXT_SIZE_PX,
    FORM_SELECT_HEIGHT_PX, FORM_SELECT_MENU_MAX_HEIGHT_PX, FORM_SELECT_MENU_Y_PADDING_PX,
    FORM_SELECT_OPTION_GAP_PX, FORM_SELECT_OPTION_X_PADDING_PX, FORM_SELECT_OPTION_Y_PADDING_PX,
    FORM_THREE_ROW_TEXTAREA_HEIGHT_PX, MODEL_CATALOG, PROJECT_DELETE_ACTION_GAP_PX,
    PROJECT_DELETE_BODY_GAP_PX, PROJECT_DELETE_BODY_PADDING_PX, PROJECT_DELETE_CANCEL_LABEL,
    PROJECT_DELETE_CONFIRM_LABEL, PROJECT_DELETE_LABEL, PROJECT_DELETE_PROMPT_TEXT_SIZE_PX,
    PROJECT_SIDEBAR_BODY_FONT_FAMILY, PROJECT_SIDEBAR_BORDER_OPACITY,
    PROJECT_SIDEBAR_CONTENT_X_PADDING_PX, PROJECT_SIDEBAR_CONTENT_Y_PADDING_PX,
    PROJECT_SIDEBAR_DELETE_ICON_SIZE_PX, PROJECT_SIDEBAR_FOOTER_BORDER_OPACITY,
    PROJECT_SIDEBAR_FOOTER_CONTAINER_BOTTOM_PADDING_PX,
    PROJECT_SIDEBAR_FOOTER_CONTAINER_X_PADDING_PX, PROJECT_SIDEBAR_FOOTER_GAP_PX,
    PROJECT_SIDEBAR_FOOTER_HEIGHT_PX, PROJECT_SIDEBAR_FOOTER_HOVER_BORDER_OPACITY,
    PROJECT_SIDEBAR_FOOTER_TEXT_SIZE_PX, PROJECT_SIDEBAR_FOOTER_X_PADDING_PX,
    PROJECT_SIDEBAR_FOOTER_Y_PADDING_PX, PROJECT_SIDEBAR_LABEL_FONT_FAMILY,
    PROJECT_SIDEBAR_ROW_ACTION_PADDING_PX, PROJECT_SIDEBAR_ROW_ACTION_RADIUS_PX,
    PROJECT_SIDEBAR_ROW_GAP_PX, PROJECT_SIDEBAR_ROW_HEIGHT_PX, PROJECT_SIDEBAR_ROW_RADIUS_PX,
    PROJECT_SIDEBAR_ROW_STACK_GAP_PX, PROJECT_SIDEBAR_ROW_TEXT_SIZE_PX,
    PROJECT_SIDEBAR_ROW_X_PADDING_PX, SETTINGS_BODY_GAP_PX, SETTINGS_BODY_X_PADDING_PX,
    SETTINGS_BODY_Y_PADDING_PX, SETTINGS_CLOSE_BUTTON_SIZE_PX, SETTINGS_CLOSE_LABEL,
    SETTINGS_CODE_FONT_FAMILY, SETTINGS_CODE_RADIUS_PX, SETTINGS_CONTROL_RADIUS_PX,
    SETTINGS_META_TEXT_SIZE_PX, SETTINGS_MODEL_LABEL_TEXT_SIZE_PX,
    SETTINGS_MODEL_ROW_MIN_HEIGHT_PX, SETTINGS_ROW_TEXT_GAP_PX, SETTINGS_SECTION_GAP_PX,
    TASKS_ALL_PROJECTS_LABEL, TASKS_HEADER_BODY_FONT_FAMILY, TASKS_HEADER_CONTROL_GAP_PX,
    TASKS_HEADER_CONTROL_RADIUS_PX, TASKS_HEADER_NEW_TASK_LEFT_MARGIN_PX, TASKS_NEW_PROJECT_LABEL,
    TASKS_NEW_TASK_LABEL, TASK_BOARD_BODY_FONT_FAMILY, TASK_BOARD_BODY_GAP_PX,
    TASK_BOARD_BODY_PADDING_PX, TASK_BOARD_COLUMN_ACTIVE_BG_OPACITY,
    TASK_BOARD_COLUMN_COMPLETED_BG_OPACITY, TASK_BOARD_COLUMN_COMPLETED_OPACITY,
    TASK_BOARD_COLUMN_MIN_WIDTH_PX, TASK_BOARD_COLUMN_RADIUS_PX, TASK_BOARD_COUNT_BG_OPACITY,
    TASK_BOARD_COUNT_RADIUS_PX, TASK_BOARD_COUNT_TEXT_SIZE_PX, TASK_BOARD_COUNT_X_PADDING_PX,
    TASK_BOARD_DRAG_OVER_RING_OPACITY, TASK_BOARD_DRAG_OVER_RING_PX, TASK_BOARD_EMPTY_Y_PADDING_PX,
    TASK_BOARD_GAP_PX, TASK_BOARD_HEADER_DOT_RADIUS_PX, TASK_BOARD_HEADER_DOT_SIZE_PX,
    TASK_BOARD_HEADER_GAP_PX, TASK_BOARD_HEADER_TEXT_SIZE_PX, TASK_BOARD_HEADER_X_PADDING_PX,
    TASK_BOARD_HEADER_Y_PADDING_PX, TASK_BOARD_PADDING_PX, TASK_CARD_BG_OPACITY,
    TASK_CARD_BORDER_OPACITY, TASK_CARD_DUE_TEXT_SIZE_PX, TASK_CARD_GAP_PX,
    TASK_CARD_HOVER_BORDER_OPACITY, TASK_CARD_PADDING_PX, TASK_CARD_PRIORITY_MARGIN_TOP_PX,
    TASK_CARD_RADIUS_PX, TASK_CARD_TITLE_TEXT_SIZE_PX, TASK_CARD_TOP_ROW_GAP_PX,
    TASK_CREATE_BODY_GAP_PX, TASK_CREATE_BODY_Y_PADDING_PX, TASK_CREATE_DESCRIPTION_PLACEHOLDER,
    TASK_CREATE_DESCRIPTION_ROWS, TASK_CREATE_DUE_PLACEHOLDER, TASK_CREATE_FOOTER_BG_OPACITY,
    TASK_CREATE_FOOTER_GAP_PX, TASK_CREATE_FOOTER_Y_PADDING_PX, TASK_CREATE_HEADER_Y_PADDING_PX,
    TASK_CREATE_OVERLAY_OPACITY, TASK_CREATE_TITLE_PLACEHOLDER, TASK_DETAIL_BODY_GAP_PX,
    TASK_DETAIL_BODY_Y_PADDING_PX, TASK_DETAIL_CLOSE_LABEL, TASK_DETAIL_DESCRIPTION_PLACEHOLDER,
    TASK_DETAIL_DESCRIPTION_ROWS, TASK_DETAIL_DUE_PLACEHOLDER, TASK_DETAIL_FOOTER_Y_PADDING_PX,
    TASK_DETAIL_HEADER_Y_PADDING_PX, TASK_DETAIL_PANEL_WIDTH_PX,
    TASK_DETAIL_STATUS_CHIP_ACTIVE_BORDER_OPACITY, TASK_DETAIL_STATUS_CHIP_GAP_PX,
    TASK_DETAIL_STATUS_CHIP_RADIUS_PX, TASK_DETAIL_STATUS_CHIP_TEXT_SIZE_PX,
    TASK_DETAIL_STATUS_CHIP_X_PADDING_PX, TASK_DETAIL_STATUS_CHIP_Y_PADDING_PX,
    TASK_DETAIL_TITLE_PLACEHOLDER, TASK_DETAIL_TITLE_TEXT_SIZE_PX, TASK_DIALOG_BODY_FONT_FAMILY,
    TASK_DIALOG_LABEL_FONT_FAMILY, TASK_DIALOG_TITLE_TEXT_SIZE_PX, TASK_DRAG_PREVIEW_BG_OPACITY,
    TASK_DRAG_PREVIEW_BORDER_OPACITY, TASK_DRAG_PREVIEW_RADIUS_PX, TASK_FORM_LABEL_TEXT_SIZE_PX,
    TASK_LIST_BODY_FONT_FAMILY, TASK_LIST_BODY_Y_PADDING_PX, TASK_LIST_DUE_COLUMN_WIDTH_PX,
    TASK_LIST_HEADER_BORDER_OPACITY, TASK_LIST_HEADER_GAP_PX, TASK_LIST_HEADER_HEIGHT_PX,
    TASK_LIST_HEADER_TEXT_SIZE_PX, TASK_LIST_HEADER_X_PADDING_PX,
    TASK_LIST_PRIORITY_COLUMN_WIDTH_PX, TASK_LIST_STATUS_SLOT_WIDTH_PX, TASK_PRIORITY_BAR_GAP_PX,
    TASK_PRIORITY_BAR_HEIGHTS_PX, TASK_PRIORITY_BAR_RADIUS_PX, TASK_PRIORITY_BAR_WIDTH_PX,
    TASK_PRIORITY_EMPTY_OPACITY, TASK_ROW_BODY_FONT_FAMILY, TASK_ROW_DUE_TEXT_SIZE_PX,
    TASK_ROW_GAP_PX, TASK_ROW_RADIUS_PX, TASK_ROW_STATUS_DOT_RADIUS_PX,
    TASK_ROW_STATUS_DOT_SIZE_PX, TASK_ROW_TITLE_TEXT_SIZE_PX, TASK_ROW_X_PADDING_PX,
    TASK_ROW_Y_PADDING_PX, TIMEGRID_DRAG_PREVIEW_BG_OPACITY, TIMEGRID_DRAG_PREVIEW_BORDER_OPACITY,
    TIMEGRID_DRAG_PREVIEW_RADIUS_PX, WEEKDAY_NAMES, WORKSPACE_SIDEBAR_BORDER_OPACITY,
    WORKSPACE_SIDEBAR_TAB_RADIUS_PX, WORKSPACE_SIDE_PANEL_MIN_WIDTH_PX,
    WORKSPACE_SIDE_PANEL_WIDTH_PX,
};
use super::{CloseOverlays, OpenTerminalView, TogglePreview, ToggleTerminal};
use crate::{app_state::DesktopState, assets, theme};
use bruhs_core::registry::TaskUpdate;
use bruhs_core::TaskKind;
use bruhs_models::EpochMs;
use bruhs_time::{Date, DateTime};
use bruhs_ui::zoom::px;
use gpui::{AppContext as _, Entity, Focusable};
use std::{cell::RefCell, fs, rc::Rc};

mod after_today;
mod calendar_completion;
mod calendar_redesign;
mod calendar_zones;
mod command_bar;
mod day_plan_acceptance;
mod dialog_focus;
mod inbox_acceptance;
mod inbox_records;
mod inbox_restart;
mod inbox_settings;
mod keys;
mod knowledge_exchange;
pub(super) mod launch;
mod meeting_delete;
mod meetings_sidebar;
mod panels;
mod parity_rows;
mod project_task_calendar_flows;
mod project_task_detail;
mod references;
mod shell_surfaces;
mod shortcuts;
mod sidebar;
mod state_and_commands;
mod thread_menu;
mod top_bars;
mod updates;

fn dt(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime {
    Date::new(year, month, day)
        .and_then(|date| date.and_hms(hour, minute, 0))
        .expect("test datetime should be valid")
}

fn event(id: &str, start_at: DateTime, end_at: DateTime) -> DesktopCalendarEvent {
    DesktopCalendarEvent {
        id: id.to_string(),
        title: id.to_string(),
        start_at,
        end_at,
        all_day: false,
        color: None,
        notes: None,
        ..Default::default()
    }
}

/// A workspace with two sidebar threads ("General chat" active, "Alpha
/// session"), Escape bound like the app. Returns the two thread ids.
pub(super) fn thread_menu_workspace(
    cx: &mut gpui::TestAppContext,
) -> (
    Entity<Workspace>,
    &mut gpui::VisualTestContext,
    String,
    String,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        cx.bind_keys([
            gpui::KeyBinding::new("escape", super::CloseOverlays, None),
            gpui::KeyBinding::new("cmd-k", FocusCommandBar, None),
        ]);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    let (general_id, code_id) = workspace.update_in(cx, |workspace, window, cx| {
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = true;
        let general = Workspace::create_thread_with_title(
            String::new(),
            String::new(),
            workspace.current_model.clone(),
            workspace.permission_mode,
            "General chat",
            window,
            cx,
        );
        let code = Workspace::create_thread_with_title(
            "Alpha".to_string(),
            "/tmp/alpha".to_string(),
            workspace.current_model.clone(),
            workspace.permission_mode,
            "Alpha session",
            window,
            cx,
        );
        let ids = (general.id.clone(), code.id.clone());
        workspace.active_thread_id = Some(general.id.clone());
        workspace.threads = vec![general, code];
        cx.notify();
        ids
    });
    cx.run_until_parked();
    (workspace, cx, general_id, code_id)
}

/// A full key press. GPUI clicks a focused control on key up, which
/// `simulate_keystrokes` never sends.
fn press_key(cx: &mut gpui::VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("test keystroke should parse");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn start_sidebar_drag(cx: &mut gpui::VisualTestContext, id: &str) {
    let start = rendered_bounds(cx, thread_row_debug_selector(id)).center();
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::default());
    move_sidebar_drag(cx, gpui::point(start.x + px(8.), start.y));
    assert!(cx.update(|_, cx| cx.has_active_drag()));
}

fn move_sidebar_drag(cx: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_move(
        at,
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
}

fn submit_sidebar_drag(cx: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
}

fn open_thread_menu_by_right_click(cx: &mut gpui::VisualTestContext, thread_id: &str) {
    let row = cx
        .debug_bounds(thread_row_debug_selector(thread_id))
        .expect("the thread's card is visible");
    cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Right,
        position: row.center(),
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
}

fn open_thread_menu_by_pointer(cx: &mut gpui::VisualTestContext, thread_id: &str) {
    hover_debug_selector(cx, thread_row_debug_selector(thread_id));
    cx.run_until_parked();
    click_debug_selector(cx, thread_actions_debug_selector(thread_id));
    cx.run_until_parked();
}

fn assert_provider_logo_bounds(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} should be rendered"));
    assert_eq!(f32::from(bounds.size.width), assets::PROVIDER_LOGO_SIZE_PX);
    assert_eq!(f32::from(bounds.size.height), assets::PROVIDER_LOGO_SIZE_PX);
}

fn click_debug_selector(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = rendered_bounds(cx, selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
}

pub(super) fn click_prompt_button(cx: &mut gpui::VisualTestContext, index: usize) {
    cx.run_until_parked();
    click_debug_selector(
        cx,
        ["bruhs-prompt-button-0", "bruhs-prompt-button-1"][index],
    );
}

fn double_click_debug_selector(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = rendered_bounds(cx, selector);
    let position = bounds.center();
    cx.simulate_event(gpui::MouseDownEvent {
        position,
        modifiers: gpui::Modifiers::default(),
        button: gpui::MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position,
        modifiers: gpui::Modifiers::default(),
        button: gpui::MouseButton::Left,
        click_count: 2,
    });
}

/// A click on an event opens its card; the card's Edit opens the dialog.
pub(super) fn edit_from_calendar_card(cx: &mut gpui::VisualTestContext) {
    assert_rendered_bounds(cx, "desktop-calendar-event-card");
    click_debug_selector(cx, "desktop-calendar-card-edit");
    cx.run_until_parked();
}

/// A click on the grid drafts an event; More options opens the dialog.
pub(super) fn more_options_from_calendar_composer(cx: &mut gpui::VisualTestContext) {
    assert_rendered_bounds(cx, "desktop-calendar-composer");
    click_debug_selector(cx, "desktop-calendar-composer-more");
    cx.run_until_parked();
}

fn hover_debug_selector(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = rendered_bounds(cx, selector);
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::default());
}

fn rendered_bounds(
    cx: &mut gpui::VisualTestContext,
    selector: &'static str,
) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} should be rendered"))
}

fn assert_rendered_bounds(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let _ = rendered_bounds(cx, selector);
}

fn assert_no_rendered_bounds(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    assert!(
        cx.debug_bounds(selector).is_none(),
        "{selector} should not be rendered"
    );
}

fn project_row_debug_selector(project_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-project-row-{}",
        super::element_key(project_id)
    ))
}

fn project_delete_debug_selector(project_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-project-delete-{}",
        super::element_key(project_id)
    ))
}

fn project_dir_debug_selector(project_path: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-project-dir-{}",
        super::element_key(project_path)
    ))
}

fn task_row_debug_selector(item_id: &str) -> &'static str {
    leaked_debug_selector(format!("desktop-task-row-{}", super::element_key(item_id)))
}

fn task_card_debug_selector(item_id: &str) -> &'static str {
    leaked_debug_selector(format!("desktop-task-card-{}", super::element_key(item_id)))
}

fn task_board_column_debug_selector(status: DesktopWorkItemStatus) -> &'static str {
    leaked_debug_selector(format!("desktop-task-board-column-{}", status.as_str()))
}

fn calendar_event_pill_debug_selector(event_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-calendar-event-pill-{}",
        super::element_key(event_id)
    ))
}

fn calendar_task_pill_debug_selector(task_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-calendar-task-pill-{}",
        super::element_key(task_id)
    ))
}

fn calendar_timegrid_event_debug_selector(event_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-calendar-time-event-{}",
        super::element_key(event_id)
    ))
}

fn calendar_timegrid_event_resize_debug_selector(event_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-calendar-time-event-resize-{}",
        super::element_key(event_id)
    ))
}

fn background_task_row_debug_selector(task_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-background-task-row-{}",
        super::element_key(task_id)
    ))
}

fn background_task_expand_debug_selector(task_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-background-task-expand-{}",
        super::element_key(task_id)
    ))
}

fn background_task_dismiss_debug_selector(task_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-background-task-dismiss-{}",
        super::element_key(task_id)
    ))
}

fn background_task_log_debug_selector(task_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-background-task-log-{}",
        super::element_key(task_id)
    ))
}

fn task_detail_project_option_debug_selector(project_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-task-detail-project-option-{}",
        super::element_key(project_id)
    ))
}

fn thread_row_debug_selector(thread_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-thread-row-{}",
        super::element_key(thread_id)
    ))
}

fn thread_actions_debug_selector(thread_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-thread-actions-{}",
        super::element_key(thread_id)
    ))
}

fn thread_delete_debug_selector(thread_id: &str) -> &'static str {
    leaked_debug_selector(format!(
        "desktop-thread-delete-{}",
        super::element_key(thread_id)
    ))
}

fn leaked_debug_selector(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

#[derive(Clone, Copy)]
enum TestAuthState {
    Unauthenticated,
}

fn set_model_for_visual_test(
    workspace: &Entity<Workspace>,
    cx: &mut gpui::VisualTestContext,
    model_id: &'static str,
    auth_state: TestAuthState,
) {
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.current_model = model_id.to_string();
        let chats = workspace
            .threads
            .iter()
            .map(|thread| thread.chat.clone())
            .collect::<Vec<_>>();
        for chat in chats {
            chat.update(cx, |chat, cx| {
                chat.model_id = model_id.to_string();
                match auth_state {
                    TestAuthState::Unauthenticated => chat.force_unauthenticated_for_test(cx),
                }
            });
        }
        cx.notify();
    });
}

fn work_item(id: &str, status: DesktopWorkItemStatus) -> DesktopWorkItem {
    DesktopWorkItem {
        source: None,
        id: id.to_string(),
        project_id: None,
        title: id.to_string(),
        description: None,
        status,
        priority: DesktopPriority::Medium,
        due_date: None,
        planning: WorkItemPlanning::default(),
        updated_at: EpochMs::UNIX_EPOCH,
    }
}

fn persisted_thread(id: &str, model_id: &str, permission_mode: PermissionMode) -> PersistedThread {
    PersistedThread {
        model_options: Default::default(),
        kiro_choices: Default::default(),
        id: id.to_string(),
        title: "Thread".to_string(),
        project_name: String::new(),
        project_path: None,
        model_id: model_id.to_string(),
        permission_mode,
        project_permission_override: false,
        messages: Vec::new(),
        updated_at_ms: EpochMs::UNIX_EPOCH,
        pinned: false,
        settled: false,
        settled_at_ms: None,
        idle_settle_resumed_at: None,
        cleanup_busy: false,
        pin_rank: None,
        active_rank: None,
        snoozed_until_ms: None,
        branch: None,
        prompt_queue: Vec::new(),
        fresh_session: false,
        session_id: None,
        session_provider: None,
        import_context: None,
        import_key: None,
        fork: None,
        goal: None,
        worktree_path: None,
        project_settings_root: None,
        effort: None,
        run_locked: false,
        draft_placement: None,
        role: None,
        instructions_stamp: None,
        peel: None,
    }
}

fn update_report(
    codex: (&str, &str),
    app: bruhs_models::updates::AppUpdateState,
    runs: Vec<bruhs_models::updates::ProviderRun>,
) -> bruhs_models::updates::UpdatesReport {
    use bruhs_models::agent::AgentProvider;
    use bruhs_models::updates::{
        detect_install, update_command, AppUpdate, CommandContext, ProviderUpdate,
        ProviderUpdateState, UpdatesReport,
    };
    let provider = |provider, installed: &str, latest: &str, path: &str| {
        let install = detect_install(provider, path, path);
        ProviderUpdate {
            provider,
            state: ProviderUpdateState::Unknown,
            installed: Some(installed.into()),
            latest: Some(latest.into()),
            binary_path: Some(path.into()),
            update_command: update_command(
                &install,
                &CommandContext {
                    on_path: path,
                    latest: Some(latest),
                    ..CommandContext::default()
                },
            ),
            install: Some(install),
            manual_hint: None,
            compat: None,
            error: None,
        }
        .settle()
    };
    UpdatesReport {
        checked_at: bruhs_models::time::EpochMs::now(),
        online: true,
        providers: vec![
            provider(
                AgentProvider::Claude,
                "2.1.319",
                "2.1.319",
                "/Users/a/.local/share/claude/versions/2.1.319",
            ),
            provider(
                AgentProvider::Codex,
                codex.0,
                codex.1,
                "/opt/homebrew/Caskroom/codex/0.166.0/bin/codex",
            ),
        ],
        app: AppUpdate {
            state: app,
            built_commit: Some("3c5dfc3378a291b5801baee78ce72a9b77bfcdab".into()),
            remote_commit: Some("e723466aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
            remote_branch: Some("origin/main".into()),
            local_branch: None,
            repo_root: Some("/Users/a/bruhs-ai".into()),
            command: bruhs_models::updates::app_update_command(
                "/Users/a/bruhs-ai",
                app,
                true,
                "cargo run --release -p bruhs-desktop",
            ),
            error: None,
            release: None,
        },
        runs,
    }
}

fn update_run(
    id: u64,
    phase: bruhs_models::updates::RunPhase,
    outcome: Option<bruhs_models::updates::RunOutcome>,
) -> bruhs_models::updates::ProviderRun {
    bruhs_models::updates::ProviderRun {
        id,
        provider: bruhs_models::agent::AgentProvider::Codex,
        phase,
        started_at: bruhs_models::time::EpochMs::now(),
        finished_at: outcome.map(|_| bruhs_models::time::EpochMs::now()),
        command: Some("brew upgrade --cask codex".into()),
        last_line: Some("==> Upgrading codex".into()),
        from_version: Some("0.166.0".into()),
        to_version: Some("0.167.0".into()),
        outcome,
        message: outcome
            .map(|_| bruhs_models::updates::installer_failed_message(Some(1), "Error: offline")),
        output: "==> Upgrading codex\nError: offline".into(),
    }
}

/// Web `SidebarUpdateButton`, `UpdateConfirmDialog` and Settings → Updates.
/// The tests never confirm an update or click Check now: those run real
/// installers and checks.
fn assert_hover_corners(
    cx: &mut gpui::VisualTestContext,
    selector: &'static str,
    top: f32,
    bottom: f32,
) {
    assert_hover_radii(
        cx,
        selector,
        gpui::Corners {
            top_left: gpui::px(top),
            top_right: gpui::px(top),
            bottom_left: gpui::px(bottom),
            bottom_right: gpui::px(bottom),
        },
    );
}

fn assert_hover_radii(
    cx: &mut gpui::VisualTestContext,
    selector: &'static str,
    expected: gpui::Corners<gpui::Pixels>,
) {
    hover_debug_selector(cx, selector);
    cx.run_until_parked();
    let row = rendered_bounds(cx, selector);
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let row = row.scale(scale);
        let hover = window
            .painted_quads()
            .into_iter()
            .find(|quad| {
                quad.bounds.contains(&row.center())
                    && (quad.bounds.size.height - row.size.height).as_f32().abs() <= 1.0
                    // Ghost hover is the theme's `fill-hover` role.
                    && quad.background == theme::fill_hover().into()
            })
            .unwrap_or_else(|| panic!("{selector} should paint a hover background"));
        assert_eq!(hover.corner_radii, expected.scale(scale), "{selector}");
    });
}

struct TaskControlGeometryHarness {
    workspace: Entity<Workspace>,
}

impl gpui::Render for TaskControlGeometryHarness {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<'_, Self>,
    ) -> impl gpui::IntoElement {
        use gpui::div;
        use gpui::prelude::*;

        let tabs = self
            .workspace
            .update(cx, |workspace, cx| workspace.render_task_view_mode_tabs(cx));
        div().size_full().flex().items_start().child(tabs)
    }
}

fn docked_workspace(
    cx: &mut gpui::TestAppContext,
    view: AppView,
    height: f32,
) -> (Entity<Workspace>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let captured = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().expect("workspace");
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(height)));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.sidebar_visible = true;
        workspace.activate_sidebar_view(view, window, cx);
    });
    cx.run_until_parked();
    (workspace, cx)
}
