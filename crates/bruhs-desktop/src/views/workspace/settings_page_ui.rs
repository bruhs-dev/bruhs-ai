//! The settings dialog shell: section nav, scroll spy, rows, cards, and the General, Keyboard and About sections.

use super::*;
use crate::views::theme_regions::ThemeRegion as _;
use bruhs_models::theme::Role as ThemeRole;
use bruhs_ui::dropdown::Dropdown;
use bruhs_ui::input::Input;
use bruhs_ui::press::on_press_view;
use bruhs_ui::zoom::px;

mod about;
mod nav;
mod options;
mod search;
mod sections;

pub(super) const SETTINGS_CARD_RADIUS_PX: f32 = 14.;

impl SettingsSection {
    pub(super) const ALL: [SettingsSection; 23] = [
        Self::Notifications,
        Self::Appearance,
        Self::Keyboard,
        Self::Voice,
        Self::Updates,
        Self::Browser,
        Self::Devices,
        Self::ScheduledTasks,
        Self::Projects,
        Self::SourceControl,
        Self::Worktrees,
        Self::Inbox,
        Self::Environments,
        Self::Access,
        Self::Vault,
        Self::Apps,
        Self::Meetings,
        Self::Maintenance,
        Self::Backup,
        Self::Diagnostics,
        Self::Labs,
        Self::About,
        Self::Archived,
    ];

    fn group_heading(self) -> Option<&'static str> {
        match self {
            SettingsSection::Updates => Some("Agents"),
            SettingsSection::Projects => Some("Code"),
            SettingsSection::Inbox => Some("Connections"),
            SettingsSection::Maintenance => Some("Application"),
            _ => None,
        }
    }

    fn nav_index(self) -> usize {
        let mut row = 0;
        for section in Self::ALL {
            row += usize::from(section.group_heading().is_some());
            if section == self {
                break;
            }
            row += 1;
        }
        row
    }

    /// Web section ids (`SECTIONS[i].0`).
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Vault => "vault",
            Self::Apps => "apps",
            Self::Inbox => "inbox",
            Self::Backup => "backup",
            Self::Notifications => "notifications",
            Self::Updates => "updates",
            Self::Appearance => "appearance",
            Self::Projects => "projects",
            Self::SourceControl => "source-control",
            Self::Diagnostics => "diagnostics",
            Self::Maintenance => "maintenance",
            Self::Worktrees => "worktrees",
            Self::Voice => "voice",
            Self::Browser => "browser",
            Self::ScheduledTasks => "scheduled-tasks",
            Self::Environments => "connections",
            Self::Devices => "devices",
            Self::Labs => "labs",
            Self::Access => "access",
            Self::Archived => "archived",
            Self::Meetings => "meetings",
            Self::Keyboard => "keyboard",
            Self::About => "about",
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub(super) fn from_id(id: &str) -> Option<Self> {
        match id {
            "general" | "beta" => return Some(Self::Notifications),
            "providers" => return Some(Self::Updates),
            "calendar" | "mail" => return Some(Self::Inbox),
            "recording" | "transcription" | "speakers" | "people" => return Some(Self::Meetings),
            _ => {}
        }
        Self::ALL.into_iter().find(|section| section.id() == id)
    }

    /// Web `SECTIONS` icons: settings · download · activity · calendar · mic · activity ·
    /// users · book-open · keyboard · help-circle.
    pub(super) fn icon_path(self) -> &'static str {
        match self {
            Self::Vault => bruhs_ui::icons::LOCK_KEYHOLE,
            Self::Apps => bruhs_ui::icons::PLUG,
            Self::Inbox => bruhs_ui::icons::INBOX,
            Self::Backup => assets::BACKUP_ICON_PATH,
            Self::Notifications => bruhs_ui::icons::BELL,
            Self::Updates => assets::BOT_ICON_PATH,
            Self::Appearance => bruhs_ui::icons::PALETTE,
            Self::Projects => assets::FOLDER_ICON_PATH,
            Self::SourceControl => assets::GIT_BRANCH_ICON_PATH,
            Self::Diagnostics => assets::ACTIVITY_ICON_PATH,
            Self::Maintenance => assets::WRENCH_ICON_PATH,
            Self::Worktrees => bruhs_ui::icons::FOLDER_TREE,
            Self::Voice => assets::MIC_ICON_PATH,
            Self::Browser => assets::TOOL_GLOBE_ICON_PATH,
            Self::ScheduledTasks => assets::CLOCK_ICON_PATH,
            Self::Environments => bruhs_ui::icons::SERVER,
            Self::Devices => assets::SMARTPHONE_ICON_PATH,
            Self::Labs => assets::FLASK_ICON_PATH,
            Self::Access => bruhs_ui::icons::SHIELD_CHECK,
            Self::Archived => assets::ARCHIVE_ICON_PATH,
            Self::Meetings => assets::MIC_ICON_PATH,
            Self::Keyboard => assets::KEYBOARD_ICON_PATH,
            Self::About => assets::HELP_CIRCLE_ICON_PATH,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Vault => bruhs_models::vault::VAULT_TITLE,
            Self::Apps => bruhs_models::apps::APPS_TITLE,
            Self::Inbox => bruhs_models::inbox_accounts::INBOX_TITLE,
            Self::Backup => bruhs_models::backup::BACKUP_TITLE,
            Self::Notifications => "Notifications",
            Self::Updates => "Providers",
            Self::Appearance => "Appearance",
            Self::Projects => "Projects",
            Self::SourceControl => "Source control",
            Self::Diagnostics => "Diagnostics",
            Self::Maintenance => "Maintenance",
            Self::Worktrees => "Worktrees",
            Self::Voice => "Voice",
            Self::Browser => "Browser",
            Self::ScheduledTasks => "Scheduled tasks",
            Self::Environments => "Environments",
            Self::Devices => "Devices",
            Self::Labs => "Labs",
            Self::Access => "Sharing & access",
            Self::Archived => "Archive",
            Self::Meetings => "Meetings",
            Self::Keyboard => "Keyboard shortcuts",
            Self::About => "About",
        }
    }

    /// Optional subtitle shown under standalone section cards.
    pub(super) fn description(self) -> &'static str {
        match self {
            Self::Vault => bruhs_models::vault::VAULT_DESCRIPTION,
            Self::Backup => bruhs_models::backup::BACKUP_DESCRIPTION,
            _ => "",
        }
    }

    pub(super) fn selector(self) -> &'static str {
        match self {
            Self::Vault => "desktop-settings-nav-vault",
            Self::Apps => "desktop-settings-nav-apps",
            Self::Inbox => "desktop-settings-nav-inbox",
            Self::Backup => "desktop-settings-nav-backup",
            Self::Notifications => "desktop-settings-nav-notifications",
            Self::Updates => "desktop-settings-nav-updates",
            Self::Appearance => "desktop-settings-nav-appearance",
            Self::Projects => "desktop-settings-nav-projects",
            Self::SourceControl => "desktop-settings-nav-source-control",
            Self::Diagnostics => "desktop-settings-nav-diagnostics",
            Self::Maintenance => "desktop-settings-nav-maintenance",
            Self::Worktrees => "desktop-settings-nav-worktrees",
            Self::Voice => "desktop-settings-nav-voice",
            Self::Browser => "desktop-settings-nav-browser",
            Self::ScheduledTasks => "desktop-settings-nav-scheduled-tasks",
            Self::Environments => "desktop-settings-nav-environments",
            Self::Devices => "desktop-settings-nav-devices",
            Self::Labs => "desktop-settings-nav-labs",
            Self::Access => "desktop-settings-nav-access",
            Self::Archived => "desktop-settings-nav-archived",
            Self::Meetings => "desktop-settings-nav-meetings",
            Self::Keyboard => "desktop-settings-nav-keyboard",
            Self::About => "desktop-settings-nav-about",
        }
    }
}

fn settings_inset(width: f32) -> f32 {
    if width < 768.0 {
        24.0
    } else {
        40.0
    }
}

fn settings_nav_width(width: f32) -> f32 {
    if width < 768.0 {
        56.0
    } else {
        240.0
    }
}

/// Every Settings row's control column: 320px (web `sm:w-80`) fits the
/// longest realistic values (model names, intervals) without truncating.
pub(super) const SETTINGS_ROW_CONTROL_WIDTH_PX: f32 = 320.0;
/// Row titles and the line under them share the desktop's 13px interface
/// size, as fields and disclosures do (docs/ui-standards.md).
pub(crate) const SETTINGS_ROW_TITLE_TEXT_SIZE_PX: f32 = theme::APP_UI_TEXT_SIZE_PX;
pub(super) const SETTINGS_ROW_DESCRIPTION_TEXT_SIZE_PX: f32 = theme::APP_UI_TEXT_SIZE_PX;
/// The 13px line height (`line-height: 1.5`, rounded) of a row's text.
const SETTINGS_ROW_LINE_PX: f32 = 20.0;
pub(super) const SETTINGS_MODEL_DROPDOWN_ID: &str = "desktop-model";
pub(super) const SETTINGS_ACCESS_MODE_DROPDOWN_ID: &str = "desktop-access-mode";
pub(super) fn settings_cards_width(viewport_width: f32) -> f32 {
    let available = (viewport_width - 2.0 * settings_inset(viewport_width)).min(1280.0)
        - settings_nav_width(viewport_width)
        - 2.0 * SETTINGS_BODY_X_PADDING_PX
        - 2.0;
    available.clamp(1.0, SETTINGS_PAGE_CONTENT_MAX_WIDTH_PX)
}

/// App breadcrumb header and 44rem card column.
pub(super) const SETTINGS_PAGE_HEADER_HEIGHT_PX: f32 = theme::APP_HEADER_HEIGHT_PX;
pub(super) const SETTINGS_PAGE_X_PADDING_PX: f32 = 20.0;
pub(super) const SETTINGS_PAGE_CLOSE_ICON_PX: f32 = theme::ICON_PX;
pub(super) const SETTINGS_PAGE_CONTENT_MAX_WIDTH_PX: f32 = 704.0;
pub(super) const SETTINGS_CODE_FONT_FAMILY: &str = "Monaspace Neon";
pub(super) const SETTINGS_CLOSE_BUTTON_SIZE_PX: f32 = theme::CONTROL_SM_PX;
// Align the visible X with the breadcrumb inset. Its stroke has a 5-unit
// inset on the 24-unit viewBox, and the icon is centered in the close button.
const SETTINGS_PAGE_HEADER_RIGHT_PADDING_PX: f32 = SETTINGS_PAGE_X_PADDING_PX
    - (SETTINGS_CLOSE_BUTTON_SIZE_PX - SETTINGS_PAGE_CLOSE_ICON_PX) / 2.0
    - SETTINGS_PAGE_CLOSE_ICON_PX * 5.0 / 24.0;
pub(super) const SETTINGS_CONTROL_RADIUS_PX: f32 = 8.0;
/// Settings body spacing and scroll-spy fold.
pub(super) const SETTINGS_BODY_X_PADDING_PX: f32 = 24.0;
pub(super) const SETTINGS_BODY_Y_PADDING_PX: f32 = 20.0;
pub(super) const SETTINGS_BODY_GAP_PX: f32 = 24.0;
/// Disabled settings rows use the same opacity as the web component.
pub(super) const SETTINGS_ROW_DISABLED_OPACITY: f32 = 0.6;
/// Web rows are `px-4` inside an inset ring; the desktop card ring is a real
/// 1px border, so 15px keeps the same 672px content box.
pub(crate) const SETTINGS_ROW_X_PADDING_PX: f32 = 15.0;
pub(super) const SETTINGS_SECTION_GAP_PX: f32 = 8.0;
pub(super) const SETTINGS_META_TEXT_SIZE_PX: f32 = 12.0;
pub(super) const SETTINGS_CODE_RADIUS_PX: f32 = 4.0;
pub(super) const SETTINGS_MODEL_ROW_MIN_HEIGHT_PX: f32 = 44.0;
pub(super) const SETTINGS_ROW_TEXT_GAP_PX: f32 = 4.0;
pub(super) const SETTINGS_MODEL_LABEL_TEXT_SIZE_PX: f32 = theme::APP_UI_TEXT_SIZE_PX;
pub(super) const SETTINGS_CLOSE_LABEL: &str = "Close settings";
pub(super) const SETTINGS_DESIGN_SYSTEM_URL: &str = "https://design.bruhs.dev";

fn settings_row_padding(viewport_width: f32) -> f32 {
    if viewport_width < 640.0 {
        11.0
    } else {
        SETTINGS_ROW_X_PADDING_PX
    }
}

fn settings_rows_stack(viewport_width: f32) -> bool {
    let content_width =
        settings_cards_width(viewport_width) - 2.0 * (settings_row_padding(viewport_width) + 1.0);
    content_width < theme::SETTINGS_INLINE_CONTENT_WIDTH_PX
}

#[derive(Clone)]
pub(super) struct SettingsHit {
    command: Option<String>,
    source_title: Option<SharedString>,
    keywords: SharedString,
    section: SettingsSection,
    title: SharedString,
    selector: Option<SharedString>,
}

pub(super) use bruhs_models::logic::settings_search::normalize_search;

impl SettingsHit {
    fn rank(&self, query: &str, section_label: &str) -> Option<u8> {
        bruhs_models::logic::settings_search::rank(
            query,
            &self.title,
            self.source_title.as_deref(),
            [section_label, self.section.label()],
            &self.keywords,
        )
    }
}

#[derive(Clone)]
pub(super) struct SettingsReveal {
    selector: SharedString,
    pending: Rc<std::cell::Cell<bool>>,
    scroll: ScrollHandle,
    workspace: gpui::EntityId,
}

#[derive(IntoElement)]
struct SettingsRow {
    force_stacked: bool,
    title_mark: Option<AnyElement>,
    label_action: Option<AnyElement>,
    custom_label: Option<AnyElement>,
    reveal: Option<SettingsReveal>,
    selector: SharedString,
    title: SharedString,
    description: SharedString,
    live_description: Option<SharedString>,
    disabled: bool,
    control: Option<AnyElement>,
    reset: Option<AnyElement>,
}

/// A card's heading over its body, as [`Workspace::settings_card`] draws
/// it: the title and an optional line under it, already in the reader's
/// language.
pub(crate) fn settings_heading_label(
    title: SharedString,
    description: Option<SharedString>,
) -> Div {
    div()
        .px(px(SETTINGS_ROW_X_PADDING_PX + 1.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(SETTINGS_ROW_TITLE_TEXT_SIZE_PX))
                .text_color(theme::rambutan_100())
                .child(title),
        )
        .when_some(description, |el, description| {
            el.child(
                div()
                    .mt(px(2.0))
                    .text_size(px(SETTINGS_ROW_DESCRIPTION_TEXT_SIZE_PX))
                    .line_height(px(SETTINGS_ROW_LINE_PX))
                    .font_family(theme::CODE_FONT_FAMILY)
                    .text_color(theme::rambutan_400())
                    .child(description),
            )
        })
}

/// A heading over a framed card, spaced as the Settings page's cards.
pub(crate) fn settings_titled_card(heading: impl IntoElement, rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(SETTINGS_SECTION_GAP_PX))
        .child(heading)
        .child(settings_card_frame(rows))
}

/// A settings row (title, the line under it, the control on the right) for
/// a view outside the workspace. Unlike [`Workspace::settings_row`] it is
/// not listed in the Settings search.
pub(crate) fn plain_settings_row(
    selector: impl Into<SharedString>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: Option<AnyElement>,
) -> AnyElement {
    SettingsRow {
        force_stacked: false,
        title_mark: None,
        label_action: None,
        custom_label: None,
        reveal: None,
        selector: selector.into(),
        title: title.into(),
        description: description.into(),
        live_description: None,
        disabled: false,
        control,
        reset: None,
    }
    .into_any_element()
}

/// A settings card's framed body: its rows on `longan-900`, a hairline
/// between each. Views outside the workspace (Agent notifications) draw
/// their cards with it too.
pub(crate) fn settings_card_frame(rows: Vec<AnyElement>) -> Div {
    let mut body = div()
        .rounded(px(SETTINGS_CARD_RADIUS_PX))
        .border_1()
        .border_color(gpui::white().opacity(0.05))
        .bg(theme::longan_900())
        .flex()
        .flex_col();
    let count = rows.len();
    for (index, row) in rows.into_iter().enumerate() {
        body = body.child(
            div()
                .when(index + 1 < count, |el| {
                    el.border_b_1()
                        .border_color(theme::longan_800().opacity(0.7))
                })
                .child(row),
        );
    }
    body
}

impl RenderOnce for SettingsRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let viewport_width = bruhs_ui::zoom::css_px(window.viewport_size().width);
        let stacked = self.force_stacked || settings_rows_stack(viewport_width);
        let selector = self.selector;
        let label_selector = selector.clone();
        let control_selector = selector.clone();
        // The line under a title: 13px secondary text, as a field's help.
        let meta = |text: SharedString| {
            div()
                .mt(px(SETTINGS_ROW_TEXT_GAP_PX))
                .text_size(px(SETTINGS_ROW_DESCRIPTION_TEXT_SIZE_PX))
                .font_family(theme::CODE_FONT_FAMILY)
                .font_weight(FontWeight::NORMAL)
                .line_height(px(SETTINGS_ROW_LINE_PX))
                .theme_foreground(ThemeRole::TextSecondary, theme::rambutan_400(), cx)
                .child(text)
        };
        div()
            .when_some(self.reveal, |row, reveal| {
                row.bg(theme::persimmon_500().opacity(0.09))
                    .on_children_prepainted(move |children, _, cx| {
                        let Some(label) = children.first() else {
                            return;
                        };
                        if reveal.pending.replace(false) {
                            let scroll = reveal.scroll.clone();
                            let id = reveal.workspace;
                            let top = label.top();
                            cx.defer(move |cx| {
                                let y = scroll.offset().y + scroll.bounds().top() - top + px(20.);
                                scroll.set_offset(point(
                                    px(0.),
                                    y.clamp(-scroll.max_offset().y, px(0.)),
                                ));
                                cx.notify(id);
                            });
                        }
                    })
            })
            .group(selector.clone())
            .debug_selector(move || selector.to_string())
            .min_h(px(SETTINGS_MODEL_ROW_MIN_HEIGHT_PX))
            .min_w_0()
            .px(px(settings_row_padding(viewport_width)))
            .py_3()
            .flex()
            .when(stacked, |el| el.flex_col().items_start().gap_3())
            .when(!stacked, |el| el.items_center().justify_between().gap_8())
            .when(self.disabled, |el| {
                el.opacity(SETTINGS_ROW_DISABLED_OPACITY)
            })
            .child(self.custom_label.unwrap_or_else(|| {
                div()
                    .debug_selector(move || format!("{label_selector}-label"))
                    .min_w_0()
                    .when(stacked, |el| el.w_full())
                    .when(!stacked, |el| el.flex_1())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(SETTINGS_ROW_TITLE_TEXT_SIZE_PX))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(SETTINGS_ROW_LINE_PX))
                            .theme_foreground(ThemeRole::Text, theme::rambutan_100(), cx)
                            .when(self.title_mark.is_some() || self.reset.is_some(), |title| {
                                title.flex().items_center().gap_1()
                            })
                            .children(self.title_mark)
                            .child(self.title)
                            .children(self.reset),
                    )
                    .when(!self.description.is_empty(), |el| {
                        el.child(meta(self.description))
                    })
                    .children(self.label_action.map(|action| div().flex().child(action)))
                    .when_some(
                        self.live_description.filter(|live| !live.is_empty()),
                        |el, live| el.child(meta(live)),
                    )
                    .into_any_element()
            }))
            .when_some(self.control, |row, control| {
                row.child(
                    div()
                        .debug_selector(move || format!("{control_selector}-control"))
                        .min_w_0()
                        .max_w_full()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .when(stacked, |el| el.w_full().flex_wrap())
                        .when(!stacked, |el| el.justify_end())
                        .gap_2()
                        .child(control),
                )
            })
    }
}

impl Workspace {
    pub(super) fn open_project_settings(
        &mut self,
        scope: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        self.settings_project_scope = scope;
        self.set_settings_section(SettingsSection::Projects, cx);
    }

    pub(super) fn open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.usage_hubs.bounds().is_some()
            || self.provider_editor.is_some()
            || self.scheduled_task_dialog_visible(cx)
            || self.secret_provider_dialog_visible(cx)
        {
            return;
        }
        if !self.settings_visible() {
            self.linked_projects.leave_project_view();
            self.refresh_project_identities(cx);
            let current_system_language = language::Language::system();
            if self.system_language != current_system_language {
                self.system_language = current_system_language;
                self.refresh_language_ui(window, cx);
            }
            self.settings_search
                .update(cx, |input, cx| input.set_value("", window, cx));
            if !self.archive_filter.read(cx).is_empty() {
                self.archive_filter
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.settings_search_open = false;
            self.palette_return_focus = window
                .focused(cx)
                .map(|focus| (self.active_view.clone(), focus));
            self.settings_search_anchor = None;
            self.license_browser = None;
            self.license_forward = false;
            self.settings_section = SettingsSection::Notifications;
            self.settings_nav_reveal.set(true);
            self.settings_scroll.set_offset(point(px(0.0), px(0.0)));
        }
        self.open_overlay(Overlay::Settings {
            open_dropdown: None,
        });
        self.vault_settings
            .update(cx, |view, cx| view.refresh(window, cx));
        self.apps_settings
            .update(cx, |view, cx| view.refresh(window, cx));
        self.backup_settings
            .update(cx, |view, cx| view.refresh(window, cx));
        // A page on the web: nothing inside is focused until the first Tab.
        self.focus_modal_dialog(window, cx);
        cx.notify();
    }

    /// Select one settings pane and start at its first control.
    pub(super) fn set_settings_section(
        &mut self,
        section: SettingsSection,
        cx: &mut Context<'_, Self>,
    ) {
        self.license_browser = None;
        self.license_forward = false;
        self.retention_editor = None;
        self.settings_search_open = false;
        self.settings_search_catalog.clear();
        self.settings_search_anchor = None;
        self.provider_availability = self
            .provider_availability
            .as_ref()
            .map(|p| p.for_project(self.settings_project_scope.as_ref()))
            .map_err(Clone::clone);
        if self.settings_section == SettingsSection::Voice && section != SettingsSection::Voice {
            self.microphone_test.clear();
            self.voice_models.close();
            self.voice_cloud.dismiss();
        }
        let section_changed = self.settings_section != section;
        if section_changed
            && (section == SettingsSection::ScheduledTasks
                || self.settings_section == SettingsSection::ScheduledTasks)
        {
            self.reactive_automations
                .update(cx, |panel, _| panel.cancel_schedule_delete());
        }
        if section_changed {
            self.settings_advanced.clear();
            self.theme_navigation = Default::default();
        }
        self.settings_section = section;
        if section != SettingsSection::Projects {
            self.action_editor.open = false;
        }
        self.settings_nav_reveal.set(true);
        self.diagnostics.poll = None;
        let local_project_settings =
            section == SettingsSection::Projects && !self.linked_projects.viewing_inventory();
        if local_project_settings || section == SettingsSection::Voice {
            self.refresh_thread_models(cx);
        }
        if section == SettingsSection::Updates {
            self.refresh_thread_models(cx);
            self.refresh_linked_projects(false, cx);
            self.check_provider_health(cx);
            self.load_generators(cx);
            self.load_delivery_preferences(cx);
        }
        if section == SettingsSection::Maintenance {
            self.refresh_capture_retention(None, cx);
        }
        if section == SettingsSection::Worktrees {
            self.read_worktree_location(cx);
        }
        if local_project_settings || section == SettingsSection::Worktrees {
            self.watch_checkout_defaults(cx);
        } else {
            self.checkout_defaults_watch = None;
            self.checkout_defaults = Default::default();
        }
        #[cfg(target_os = "macos")]
        if section == SettingsSection::Labs {
            self.worktree_reuse.refresh();
        }
        if section == SettingsSection::Keyboard {
            self.refresh_keymap_file(cx);
        }
        self.watch_linked_shortcuts(section, cx);
        self.watch_linked_projects(section, cx);
        if section != SettingsSection::Environments {
            self.linked_keybindings.dismiss_form();
        }
        if section == SettingsSection::About {
            self.refresh_launcher(false, cx);
        }
        if section == SettingsSection::Diagnostics {
            self.open_diagnostics(cx);
        }
        self.environments.poll = None;
        if matches!(section, SettingsSection::Devices | SettingsSection::Browser) {
            self.refresh_tool_access(cx);
        }
        if section == SettingsSection::Access {
            self.update_trusted_folders(None, cx);
        }
        if section == SettingsSection::Environments {
            self.open_environments(cx);
        }
        if section_changed && section == SettingsSection::SourceControl {
            self.load_delivery_preferences(cx);
        }
        if section == SettingsSection::Voice {
            self.reload_voice_dictionary(cx);
            self.refresh_voice_runtime(None, cx);
            self.refresh_voice_devices(cx);
        }
        self.keybinding_recording = None;
        self.keybinding_draft = None;
        self.keybinding_when_open = None;
        self.settings_scroll.set_offset(point(px(0.), px(0.)));
        self.set_settings_open_dropdown(None);
        cx.notify();
    }

    /// Toggle/select closures for a settings dropdown, routed back here.
    pub(super) fn settings_dropdown_handlers(
        &self,
        id: impl Into<SharedString>,
        cx: &Context<'_, Self>,
    ) -> (ToggleHandler, SelectHandler) {
        let id = id.into();
        let toggle_id = id.clone();
        let entity = cx.entity().downgrade();
        let toggle_entity = entity.clone();
        let on_toggle: ToggleHandler = Rc::new(move |_window, cx| {
            let id = toggle_id.clone();
            let _ = toggle_entity.update(cx, |this, cx| this.toggle_settings_dropdown(id, cx));
        });
        let on_select: SelectHandler = Rc::new(move |value, window, cx| {
            let id = id.clone();
            let value = value.to_owned();
            let _ = entity.update(cx, |this, cx| {
                this.select_settings_option(id.as_ref(), &value, window, cx)
            });
        });
        (on_toggle, on_select)
    }

    pub(super) fn choice_control(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        current: &str,
        choices: &[(&'static str, &'static str)],
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        self.settings_choice_dropdown(id, label, current, choices, cx)
            .into_any_element()
    }

    pub(super) fn settings_choice_dropdown(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        current: &str,
        choices: &[(&'static str, &'static str)],
        cx: &Context<'_, Self>,
    ) -> Dropdown {
        let options = choices
            .iter()
            .map(|&(value, label)| DropdownOption {
                value: value.into(),
                label: self.ui_language().text(label).into(),
                description: None,
            })
            .collect();
        self.settings_options_dropdown(id, label, current, options, cx)
    }

    /// A settings dropdown whose options were built by the caller, such as a
    /// saved value that is not one of the presets.
    pub(super) fn settings_options_dropdown(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        current: &str,
        options: Vec<DropdownOption>,
        cx: &Context<'_, Self>,
    ) -> Dropdown {
        let id = id.into();
        let (toggle, select) = self.settings_dropdown_handlers(id.clone(), cx);
        let listbox = self.settings_listbox(id.as_ref());
        Dropdown::new(
            id,
            self.ui_language().text(label),
            current,
            vec![DropdownGroup {
                label: None,
                mark: None,
                options,
            }],
            listbox,
            toggle,
            select,
        )
    }

    pub(super) fn settings_row(
        &self,
        selector: impl Into<SharedString>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        control: AnyElement,
    ) -> AnyElement {
        self.settings_row_opts(selector, title, description, None, false, control)
    }

    /// Row labels and controls stack when the settings column cannot fit both.
    pub(super) fn settings_row_opts(
        &self,
        selector: impl Into<SharedString>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        live_description: Option<SharedString>,
        disabled: bool,
        control: AnyElement,
    ) -> AnyElement {
        self.settings_row_with_reset(
            selector,
            title,
            description,
            live_description,
            disabled,
            Some(control),
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "settings row helper accepts optional live description and reset control"
    )]
    pub(super) fn settings_row_with_reset(
        &self,
        selector: impl Into<SharedString>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        live_description: Option<SharedString>,
        disabled: bool,
        control: Option<AnyElement>,
        reset: Option<AnyElement>,
    ) -> AnyElement {
        let mut row = self.searchable_settings_row(selector, title.into(), description.into());
        row.live_description = live_description;
        row.disabled = disabled;
        row.control = control;
        row.reset = reset;
        row.into_any_element()
    }

    pub(super) fn settings_row_with_label_action(
        &self,
        selector: impl Into<SharedString>,
        title: impl Into<SharedString>,
        description: SharedString,
        action: AnyElement,
        control: AnyElement,
    ) -> AnyElement {
        let mut row = self.searchable_settings_row(selector, title.into(), description);
        row.label_action = Some(action);
        row.control = Some(control);
        row.into_any_element()
    }

    pub(super) fn stacked_settings_row(
        &self,
        selector: &'static str,
        title: &str,
        title_mark: AnyElement,
        description: SharedString,
        control: AnyElement,
    ) -> AnyElement {
        let mut row = self.searchable_settings_row(selector, title.to_owned().into(), description);
        row.force_stacked = true;
        row.title_mark = Some(title_mark);
        row.control = Some(control);
        row.into_any_element()
    }

    pub(super) fn settings_status_row(
        &self,
        selector: impl Into<SharedString>,
        title: &str,
        content: AnyElement,
    ) -> AnyElement {
        let mut row = self.searchable_settings_row(selector, title.to_owned().into(), "".into());
        row.custom_label = Some(content);
        row.into_any_element()
    }

    fn searchable_settings_row(
        &self,
        selector: impl Into<SharedString>,
        title: SharedString,
        description: SharedString,
    ) -> SettingsRow {
        let selector = selector.into();
        let language = self.ui_language();
        let localize = matches!(
            selector.as_ref(),
            "desktop-settings-row-thread-notifications"
                | "desktop-settings-row-in-app-notifications"
                | "settings-about-licenses"
                | "settings-access-require-approval"
                | "settings-access-hold-webhooks"
                | "settings-scheduled-hold-webhooks"
        );
        let translated_title = localize.then(|| language.translation(&title)).flatten();
        let translated_description = localize
            .then(|| language.translation(&description))
            .flatten();
        if let Some(rows) = self.settings_search_inventory.borrow_mut().as_mut() {
            let keywords = if translated_title.is_some() || translated_description.is_some() {
                format!(
                    "{title} {description} {}",
                    translated_description.unwrap_or("")
                )
                .into()
            } else {
                description.clone()
            };
            rows.push(SettingsHit {
                command: None,
                source_title: translated_title.map(|_| title.clone()),
                title: translated_title.map_or_else(|| title.clone(), SharedString::from),
                keywords,
                section: self.settings_section,
                selector: Some(selector.clone()),
            });
        }
        let title = translated_title.map(SharedString::from).unwrap_or(title);
        let description = translated_description
            .map(SharedString::from)
            .unwrap_or(description);
        SettingsRow {
            title_mark: None,
            label_action: None,
            force_stacked: false,
            reveal: self
                .settings_search_anchor
                .as_ref()
                .filter(|reveal| reveal.selector == selector)
                .cloned(),
            selector,
            title,
            description,
            custom_label: None,
            live_description: None,
            disabled: false,
            control: None,
            reset: None,
        }
    }
    pub(super) fn settings_card(
        &self,
        title: &'static str,
        description: &'static str,
        rows: Vec<AnyElement>,
    ) -> AnyElement {
        if title.is_empty() && description.is_empty() {
            return self.settings_card_body(rows).into_any_element();
        }
        self.settings_card_with_heading(
            self.settings_heading(title, description).into_any_element(),
            rows,
        )
    }

    fn settings_card_body(&self, rows: Vec<AnyElement>) -> Div {
        settings_card_frame(rows)
    }

    pub(super) fn settings_card_with_heading(
        &self,
        heading: AnyElement,
        rows: Vec<AnyElement>,
    ) -> AnyElement {
        settings_titled_card(heading, rows).into_any_element()
    }

    fn render_settings_notifications(&self, cx: &Context<'_, Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.settings_card(
                "Thread notifications",
                "Alerts when a thread is done, hits an error or is waiting on you.",
                self.thread_notification_rows(cx),
            ))
            .child(
                crate::views::reactive_automations::AgentNotificationSettings(
                    self.reactive_automations.clone(),
                    self.ui_language(),
                ),
            )
            .into_any_element()
    }

    pub(super) fn conversation_preview(cx: &App) -> Stateful<Div> {
        div()
            .id("settings-appearance-preview")
            .role(Role::Group)
            .aria_label("Conversation preview")
            .w_full()
            .border_t_1()
            .border_b_1()
            .border_color(theme::longan_800())
            .bg(cx.theme().background)
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div().flex().justify_end().child(
                    crate::views::chat::timeline_ui::user_message_bubble(cx)
                        .child("What changed in this branch?"),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(super::sidebar_ui::BrandLogo(px(28.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Bruhs"),
                            )
                            .child(
                                div()
                                    .text_color(cx.theme().foreground)
                                    .child("Search now remembers recent queries."),
                            ),
                    ),
            )
    }

    fn render_appearance(&self, width: f32, cx: &Context<'_, Self>) -> AnyElement {
        let step = |increase: bool| {
            let (id, text) = if increase {
                ("settings-zoom-in", "Zoom in")
            } else {
                ("settings-zoom-out", "Zoom out")
            };
            let level = if increase {
                crate::zoom::zoom_in(self.zoom)
            } else {
                crate::zoom::zoom_out(self.zoom)
            };
            web_button(
                id,
                WebButtonVariant::Outline,
                WebButtonSize::Small,
                ButtonState::disabled_if(level == self.zoom),
            )
            .aria_label(text)
            .debug_selector(move || id.into())
            .child(if increase { "+" } else { "−" })
            .when(level != self.zoom, |button| {
                on_press_view(button, cx, move |this, window, cx| {
                    this.set_zoom(level, window, cx)
                })
            })
        };
        let percentage = |value: String| {
            div()
                .min_w(px(bruhs_ui::stepper::STEPPER_VALUE_WIDTH_PX))
                .text_center()
                .child(value)
        };
        let reset = |id: &'static str, label: &'static str| {
            web_button(
                id,
                WebButtonVariant::Ghost,
                WebButtonSize::IconSmall,
                ButtonState::Enabled,
            )
            .debug_selector(move || id.into())
            .aria_label(label)
            .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
            .child(
                svg()
                    .path(assets::ROTATE_CCW_ICON_PATH)
                    .size(px(14.))
                    .text_color(theme::rambutan_400()),
            )
        };
        let interface = vec![
            self.settings_row_with_reset(
                "desktop-settings-row-contrast",
                "Contrast",
                "",
                None,
                false,
                Some(settings_ui::control_column(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(
                            self.render_settings_slider(settings_ui::SettingsSlider::Contrast, cx),
                        ))
                        .child(percentage(format!("{}%", self.appearance.contrast)))
                        .into_any_element(),
                )),
                (self.appearance.contrast != 100).then(|| {
                    on_press_view(
                        reset("settings-reset-contrast", "Reset contrast to 100%"),
                        cx,
                        |ws, _, cx| {
                            ws.set_settings_slider_value(
                                settings_ui::SettingsSlider::Contrast,
                                100.,
                                cx,
                            )
                        },
                    )
                    .into_any_element()
                }),
            ),
            self.settings_row_with_reset(
                "desktop-settings-row-zoom",
                "Zoom",
                "",
                None,
                false,
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(step(false))
                        .child(percentage(format!("{:.0}%", self.zoom * 100.)))
                        .child(step(true))
                        .into_any_element(),
                ),
                (self.zoom != crate::zoom::DEFAULT).then(|| {
                    on_press_view(
                        reset("settings-reset-zoom", "Reset zoom to 100%"),
                        cx,
                        |ws, w, cx| ws.set_zoom(crate::zoom::DEFAULT, w, cx),
                    )
                    .into_any_element()
                }),
            ),
            self.word_wrap_row(cx),
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.theme_library(width, cx))
            .child(self.settings_card("Interface", "", interface))
            .child(self.settings_card_body({
                let mut rows = vec![self
                    .settings_disclosure_button("appearance-advanced-fonts", "Fonts", "Fonts", cx)
                    .into_any_element()];
                if self.show_settings_advanced("appearance-advanced-fonts") {
                    rows.extend(self.render_font_rows(cx));
                }
                rows
            }))
            .into_any_element()
    }

    pub(super) fn catalog_model_groups(
        &self,
        cx: &Context<'_, Self>,
        include: impl Fn(AgentProvider) -> bool,
    ) -> Vec<DropdownGroup> {
        let mut groups = Vec::new();
        for provider in AgentProvider::ALL.into_iter().filter(|provider| {
            include(*provider)
                && self
                    .provider_availability
                    .as_ref()
                    .is_ok_and(|prefs| prefs.enabled(*provider))
        }) {
            let options: Vec<_> = self
                .thread_catalog
                .models
                .iter()
                .filter(|model| model.provider == provider)
                .map(|model| (model.id.as_str(), model.label.as_str()))
                .map(|(id, label)| DropdownOption {
                    value: id.to_owned().into(),
                    label: label.to_owned(),
                    description: Some(id.to_owned()),
                })
                .collect();
            if options.is_empty() {
                continue;
            }
            groups.push(DropdownGroup {
                label: Some(provider_label(provider).into()),
                mark: Some(provider_mark(provider, cx)),
                options,
            });
        }
        groups
    }

    pub(super) fn settings_heading(&self, title: &'static str, description: &'static str) -> Div {
        let language = self.ui_language();
        settings_heading_label(
            language.text(title).into(),
            (!description.is_empty()).then(|| language.text(description).into()),
        )
    }
}

#[cfg(test)]
mod ui_audit_tests;
