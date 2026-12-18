//! A bruh's own page (web `crew/page.rs`, `crew/chat.rs` and
//! `crew/settings.rs`): its face, name, job and status with Stop or Resume,
//! and tabs for its chat, memory, routines and settings. The workspace shows
//! the panel for `AppView::Bruh` and tells it which bruh; the panel owns the
//! page's state. Save sends `settings_commands`, so a face edit never
//! touches the agent.
mod task_thread_actions;
use super::app_grants::{app_grants, AppGrantsState};
use super::computer_view::ComputerView;
use super::create_bruh::{
    hint, labelled, text_field, ERROR_FILL_OPACITY, FIELD_RADIUS_PX, FIELD_TEXT_PX,
    FIELD_X_PADDING_PX,
};
use super::face_editor::still_view;
use super::transcript_list::{transcript_view, TranscriptList};
use super::vault_grants::{vault_grants, VaultGrantsState};
use super::*;
use crate::views::braille::braille_face;
use crate::views::chat::{desktop_markdown_style, untrusted_markdown};
use crate::views::crew_face::bruh_face;
use crate::views::dropdown::{
    dropdown, DropdownGroup, DropdownOption, Listbox, SelectHandler, ToggleHandler,
};
use bruhs_models::agent::{AgentProvider, ModelId};
use bruhs_models::crew::room::{APPROVAL_WANTS, LOAD_EARLIER};
use bruhs_models::crew::{
    access_options, approval_outcome, apps_unavailable, chat_follow_key, chat_markdown,
    clamp_level, composer_block, computer_switch_follows, computer_switch_off,
    computer_switch_reason, current_settings, job_line, line_key, locks_card, may_have_more,
    merge_runs, settings_commands_for, status_line, transcript, vault_grants_follow,
    vault_unavailable, AccessLevel, BruhAccess, BruhLook, BruhSettings, BruhStatus, RaiseLocks,
    TranscriptItem, COMPUTER_HINT, COMPUTER_SWITCH, COMPUTER_TAB, OWNER_ONLY_ACCESS, PAGE_FACE_PX,
    RAIL_FACE_PX, SEND_AS_ME_HINT,
};
use bruhs_models::logic::rich_response::markdown_with_allowed_images;
use bruhs_models::logic::run_place::CLAUDE_EFFORTS;
use bruhs_models::vault::{at_own_address, OWNER_ONLY_CARD};
use bruhs_ui::press::on_press_view;
use bruhs_ui::scroll::ScrollableElement;
use bruhs_ui::{press::Interactivity, switch::switch, text_field::TextInput};
use std::cell::Cell;
pub(crate) use task_thread_actions::TaskThreadDeletion;
use task_thread_actions::TaskThreadMenu;

/// Web `text-h3`.
pub(super) const TITLE_TEXT_PX: f32 = 18.0;
/// Web `text-body`.
pub(super) const BODY_TEXT_PX: f32 = 14.0;
/// Web `text-body-sm` and `text-label`.
pub(super) const SMALL_TEXT_PX: f32 = 13.0;
/// Web `text-label-sm`.
pub(super) const LABEL_TEXT_PX: f32 = 12.0;
/// Web `max-w-3xl`.
const COLUMN_MAX_PX: f32 = 768.0;
/// Web `p-4`, and `sm:px-6` from the `sm` breakpoint.
pub(super) const PAGE_PADDING_PX: f32 = 16.0;
/// Web `gap-3` between a transcript's lines.
pub(super) const TRANSCRIPT_GAP_PX: f32 = 12.0;
const PAGE_WIDE_PADDING_PX: f32 = 24.0;
const SM_BREAKPOINT_PX: f32 = 640.0;
/// Web `max-w-[80%]` on chat bubbles and cards.
const BUBBLE_SHARE: f32 = 0.8;
pub(super) const RADIUS_GRAPE_PX: f32 = 8.0;
/// Web `max-h-64` on an approval's full request.
const DETAIL_MAX_PX: f32 = 256.0;
/// Web `border-longan-800/50` hairlines.
pub(super) const HAIRLINE_OPACITY: f32 = 0.5;
/// Web `inset-ring-longan-700/50` on bruh bubbles and settings sections.
pub(super) const SOFT_RING_OPACITY: f32 = 0.5;
/// Web `bg-longan-950/60` on settings sections.
const SECTION_FILL_OPACITY: f32 = 0.6;
/// Web `py-1.5` around the tabs.
const TABS_Y_PADDING_PX: f32 = 6.0;
/// Web `Textarea rows=2` and `rows=5`: 21px lines, `py-1.5` and the ring.
const TWO_ROWS_PX: f32 = 55.0;
const FIVE_ROWS_PX: f32 = 118.0;
const EFFORT_DROPDOWN: &str = "desktop-bruh-effort";
const DELIVER_NEEDS_FULL: &str = "Needs Full access.";

/// The page's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BruhTab {
    Chat,
    Computer,
    Memory,
    Routines,
    Settings,
}

impl BruhTab {
    const ALL: [BruhTab; 5] = [
        BruhTab::Chat,
        BruhTab::Computer,
        BruhTab::Memory,
        BruhTab::Routines,
        BruhTab::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            BruhTab::Chat => "Chat",
            BruhTab::Computer => COMPUTER_TAB,
            BruhTab::Memory => "Memory",
            BruhTab::Routines => "Routines",
            BruhTab::Settings => "Settings",
        }
    }

    fn key(self) -> &'static str {
        match self {
            BruhTab::Chat => "chat",
            BruhTab::Computer => "computer",
            BruhTab::Memory => "memory",
            BruhTab::Routines => "routines",
            BruhTab::Settings => "settings",
        }
    }
}

/// "Open Agent workflows" on the page of a bruh that no longer exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReactiveOpenAutomations;

/// An open question card waits for a typed reply.
fn open_question(item: &OutboxItem, agent_id: &str) -> bool {
    item.agent_id == agent_id
        && item.kind == OutboxKind::Ask
        && item.approval.is_none()
        && item.resolved_at.is_none()
}

/// The runs the chat shows, newest page first, then older pages.
#[derive(Default)]
struct RunsPage {
    runs: Vec<ReactiveRun>,
    /// The last run shown; older pages start after it.
    oldest: Option<String>,
    more: bool,
    error: Option<String>,
    /// Bumped whenever `runs` changes, so the transcript is built again.
    version: u64,
}

impl RunsPage {
    /// The newest page, read again after a change.
    fn take_newest(&mut self, page: Vec<ReactiveRun>) {
        if self.oldest.is_none() {
            self.more = may_have_more(page.len());
            self.oldest = page.last().map(|run| run.id.clone());
        }
        merge_runs(&mut self.runs, page);
        self.error = None;
        self.version = self.version.wrapping_add(1);
    }

    /// An older page, from Load earlier.
    fn take_earlier(&mut self, page: Vec<ReactiveRun>) {
        self.more = may_have_more(page.len());
        if let Some(last) = page.last() {
            self.oldest = Some(last.id.clone());
        }
        merge_runs(&mut self.runs, page);
        self.version = self.version.wrapping_add(1);
    }
}

/// The settings form, filled from the service unless the owner has unsaved
/// edits.
struct SettingsForm {
    /// What the form was last filled from.
    shown: BruhSettings,
    name: Entity<InputState>,
    job: Entity<TextareaState>,
    model: Entity<InputState>,
    effort: Option<String>,
    effort_open: bool,
    level: AccessLevel,
    send_as_me: bool,
    can_deliver: bool,
    computer: bool,
    /// The Vault section's picks. Save sends SetVault only when they
    /// differ from the stored grants ([`Self::sync_vault`]).
    vault: Vec<String>,
    look: BruhLook,
    invalid: Option<String>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl SettingsForm {
    fn new(
        settings: &BruhSettings,
        window: &mut Window,
        cx: &mut Context<'_, ReactiveAutomations>,
    ) -> Self {
        let name = edit_input(&settings.name, window, cx);
        let job = edit_area(&settings.instructions, window, cx);
        let model = edit_input(&settings.model, window, cx);
        let redraw = |event: &InputEvent, cx: &mut Context<'_, ReactiveAutomations>| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        };
        let subscriptions = vec![
            cx.subscribe_in(&name, window, move |_, _, event, _, cx| redraw(event, cx)),
            cx.subscribe_in(&job, window, move |_, _, event, _, cx| redraw(event, cx)),
            // The model is committed when the field loses focus: a model
            // that can't run the chosen level drops it to Read only, which
            // the service would otherwise refuse.
            cx.subscribe_in(
                &model,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::Blur => {
                        if let Some(form) = this.bruh_settings_mut() {
                            form.clamp(cx);
                        }
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        Self {
            shown: settings.clone(),
            name,
            job,
            model,
            effort: settings.effort.clone(),
            effort_open: false,
            level: settings.access.level,
            send_as_me: settings.access.send_as_me,
            can_deliver: settings.access.can_deliver,
            computer: settings.computer,
            vault: settings.vault.clone(),
            look: settings.look.clone(),
            invalid: None,
            _subscriptions: subscriptions,
        }
    }

    fn edited(&self, cx: &App) -> BruhSettings {
        BruhSettings {
            name: value(&self.name, cx),
            instructions: value(&self.job, cx),
            model: value(&self.model, cx),
            effort: self.effort.clone(),
            look: self.look.clone(),
            access: BruhAccess {
                level: self.level,
                send_as_me: self.send_as_me,
                can_deliver: self.can_deliver,
            },
            computer: self.computer,
            vault: self.vault.clone(),
        }
    }

    fn fill(&mut self, settings: &BruhSettings, window: &mut Window, cx: &mut App) {
        let fields: [(&dyn TextInput, &String); 3] = [
            (&self.name, &settings.name),
            (&self.job, &settings.instructions),
            (&self.model, &settings.model),
        ];
        for (input, text) in fields {
            if *input.text_value(cx) != **text {
                input.set_text_value(text.clone().into(), window, cx);
            }
        }
        self.effort.clone_from(&settings.effort);
        self.level = settings.access.level;
        self.send_as_me = settings.access.send_as_me;
        self.can_deliver = settings.access.can_deliver;
        self.computer = settings.computer;
        self.vault.clone_from(&settings.vault);
        self.look = settings.look.clone();
        self.shown = settings.clone();
    }

    /// Access the model can run; delivery needs Full.
    fn clamp(&mut self, cx: &App) {
        self.level = clamp_level(self.level, &value(&self.model, cx));
        if self.level != AccessLevel::Full {
            self.can_deliver = false;
        }
    }

    /// Why the Computer switch can't work, and whether it is off: the
    /// shared reason and rule (`computer_switch_reason`,
    /// `computer_switch_off`).
    fn computer_block(
        &self,
        protocol: Option<u32>,
        unsupported: bool,
        cx: &App,
    ) -> (Option<&'static str>, bool) {
        let provider = AgentProvider::for_model(&value(&self.model, cx));
        (
            computer_switch_reason(self.level, provider, protocol, unsupported),
            computer_switch_off(self.level, provider, protocol),
        )
    }

    /// The switch follows the stored value where the owner can't or didn't
    /// change it (`computer_switch_follows`).
    fn sync_computer(&mut self, stored: bool, protocol: Option<u32>, cx: &App) {
        let (_, off) = self.computer_block(protocol, false, cx);
        if let Some(stored) =
            computer_switch_follows(self.computer, self.shown.computer, stored, off)
        {
            self.computer = stored;
            self.shown.computer = stored;
        }
    }

    /// Why the Vault section is off: the model and level first, then the
    /// service's `reason` (web `vault_block`).
    fn vault_block(&self, reason: Option<&'static str>, cx: &App) -> Option<&'static str> {
        let provider = AgentProvider::for_model(&value(&self.model, cx));
        vault_unavailable(self.level, provider).or(reason)
    }

    /// The grants follow the stored ones while the section is `off`, while
    /// the owner hasn't changed them since the fill, and once the picks
    /// match them (`vault_grants_follow`), so Save never puts back grants
    /// another app replaced or sends a pick the section no longer offers.
    fn sync_vault(&mut self, stored: &[String], off: bool) {
        if let Some(stored) = vault_grants_follow(&self.vault, &self.shown.vault, stored, off) {
            self.vault.clone_from(&stored);
            self.shown.vault = stored;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct TaskThreadLocation {
    pub task_id: String,
    pub agent_id: String,
    pub thread_id: bruhs_models::ids::ThreadId,
    pub title: String,
}

/// The bruh page while it is on screen.
pub(super) struct BruhPage {
    agent_id: String,
    task_thread: Option<TaskThreadLocation>,
    thread_menu: Option<TaskThreadMenu>,
    tab: BruhTab,
    message: Option<Entity<TextareaState>>,
    runs: RunsPage,
    runs_requested: bool,
    runs_revision: u64,
    loading_earlier: bool,
    newest_request: Option<Task<()>>,
    earlier_request: Option<Task<()>>,
    /// Reply fields of open question cards, by outbox id.
    replies: HashMap<String, (Entity<TextareaState>, gpui::Subscription)>,
    settings: Option<SettingsForm>,
    list: TranscriptList,
    /// What the transcript last followed (`chat_follow_key`); a new line
    /// scrolls into view.
    followed: (Option<String>, Option<String>),
    /// The conversation, built when the snapshot or the runs change rather
    /// than on every frame (a sweeping face redraws the page often).
    lines: Rc<Vec<TranscriptItem>>,
    /// Each answer's Markdown by run id, ready to draw, built with `lines`.
    prose: HashMap<String, SharedString>,
    /// The snapshot revision and runs version `lines` was built from.
    built_for: Option<(u64, u64)>,
    /// The page's width, measured as it is drawn.
    width: Rc<Cell<f32>>,
    /// The Computer tab, while it shows: its live view watches the
    /// browser only then.
    computer: Option<Entity<ComputerView>>,
    /// The Computer tab takes control once it can (a smoke scene).
    hold_computer: bool,
    /// The vault listing behind Settings' Vault section, while it shows.
    vault: VaultGrantsState,
    /// The Apps listing behind Settings' Apps section, while it shows.
    apps: AppGrantsState,
    _subscriptions: Vec<gpui::Subscription>,
}

impl BruhPage {
    fn new(agent_id: String) -> Self {
        Self {
            agent_id,
            task_thread: None,
            thread_menu: None,
            tab: BruhTab::Chat,
            message: None,
            runs: RunsPage::default(),
            runs_requested: false,
            runs_revision: 0,
            loading_earlier: false,
            newest_request: None,
            earlier_request: None,
            replies: HashMap::new(),
            settings: None,
            list: TranscriptList::new(),
            followed: (None, None),
            lines: Rc::new(Vec::new()),
            prose: HashMap::new(),
            built_for: None,
            width: Rc::new(Cell::new(0.0)),
            computer: None,
            hold_computer: false,
            vault: VaultGrantsState::default(),
            apps: AppGrantsState::default(),
            _subscriptions: Vec::new(),
        }
    }
}

/// A web `Button`: handlers only while enabled.
pub(super) fn page_button(
    id: impl Into<SharedString>,
    text: &'static str,
    variant: WebButtonVariant,
    disabled: bool,
    cx: &Context<'_, ReactiveAutomations>,
    action: impl Fn(&mut ReactiveAutomations, &mut Window, &mut Context<'_, ReactiveAutomations>)
        + 'static,
) -> bruhs_ui::press::Control {
    let id: SharedString = id.into();
    let selector = id.clone();
    let button = web_button(
        id,
        variant,
        WebButtonSize::Small,
        ButtonState::disabled_if(disabled),
    )
    .debug_selector(move || selector.to_string())
    .aria_label(text)
    .child(text);
    if disabled {
        button.cursor_not_allowed()
    } else {
        on_press_view(button, cx, action)
    }
}

/// Web `Switch`: persimmon track when on, longan with a white/10 ring off.
pub(super) fn page_switch(
    id: &'static str,
    text: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    cx: &Context<'_, ReactiveAutomations>,
    action: impl Fn(&mut ReactiveAutomations, &mut Window, &mut Context<'_, ReactiveAutomations>)
        + 'static,
) -> bruhs_ui::press::Control {
    let switch = switch(id, text, checked, Interactivity::disabled_if(disabled));
    if disabled {
        switch
    } else {
        on_press_view(switch, cx, action)
    }
}

/// An open question card's reply field, which redraws the page as it
/// changes so Reply turns on and off. A bruh's chat and a room keep one per
/// open card.
pub(super) fn reply_field(
    window: &mut Window,
    cx: &mut Context<'_, ReactiveAutomations>,
) -> (Entity<TextareaState>, gpui::Subscription) {
    let input = cx.new(|cx| TextareaState::new(window, cx));
    let watch = cx.subscribe_in(&input, window, |_, _, event: &InputEvent, _, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    });
    (input, watch)
}

pub(super) fn small_text(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .min_w_0()
        .text_size(px(LABEL_TEXT_PX))
        .font_family(theme::UI_SMALL_FONT_FAMILY)
        .text_color(color)
        .child(text.into())
}

pub(super) fn alert(id: &'static str, message: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .role(Role::Alert)
        .min_w_0()
        .p_3()
        .rounded(px(FIELD_RADIUS_PX))
        .bg(theme::lychee_500().opacity(ERROR_FILL_OPACITY))
        .font_family(theme::CODE_FONT_FAMILY)
        .text_size(px(SMALL_TEXT_PX))
        .text_color(theme::lychee_200())
        .child(message.into())
}

pub(super) fn bubble(max_width: f32) -> Div {
    div()
        .min_w_0()
        .max_w(px(max_width))
        .rounded(px(RADIUS_GRAPE_PX))
        .px_3()
        .py_2()
        .font_family(theme::CODE_FONT_FAMILY)
        .text_size(px(BODY_TEXT_PX))
        .line_height(relative(1.5))
}

/// A bruh's words as the thread chat draws a reply: Markdown without raw
/// HTML, and a remote image as a link to it rather than loaded. Its links
/// follow [`untrusted_markdown`].
pub(super) fn crew_markdown(text: &str) -> SharedString {
    markdown_with_allowed_images(text, &std::collections::BTreeSet::new()).into()
}

/// A bruh's bubble holding [`crew_markdown`] in the thread chat's
/// Markdown style. `id` names it, so its parsed text survives redraws.
pub(super) fn prose_bubble(
    id: String,
    markdown: SharedString,
    layout: Layout,
    cx: &App,
) -> AnyElement {
    let selector = id.clone();
    bubble(layout.bubble())
        .debug_selector(move || selector)
        .bg(theme::longan_900())
        .border_1()
        .border_color(theme::longan_700().opacity(SOFT_RING_OPACITY))
        .text_color(theme::rambutan_200())
        .child(
            untrusted_markdown(SharedString::from(id), markdown)
                .style(desktop_markdown_style(cx))
                .selectable(true),
        )
        .into_any_element()
}

/// The page's measured layout: the centred column and its padding.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    column: f32,
    pub(super) padding: f32,
    /// Web `sm:`, a media query: the window, not the page, is 640px or wider.
    wide: bool,
}

impl Layout {
    pub(super) fn of(width: f32, viewport: f32) -> Self {
        let wide = viewport >= SM_BREAKPOINT_PX;
        Self {
            column: width.min(COLUMN_MAX_PX),
            padding: if wide {
                PAGE_WIDE_PADDING_PX
            } else {
                PAGE_PADDING_PX
            },
            wide,
        }
    }

    /// The layout of a page last measured at `measured` CSS px wide (0
    /// before its first frame, when the window's width stands in).
    pub(super) fn measured(measured: f32, window: &Window) -> Self {
        let viewport = bruhs_ui::zoom::css_px(window.viewport_size().width);
        let width = if measured > 0.0 { measured } else { viewport };
        Self::of(width, viewport)
    }

    /// The content width inside the column's padding.
    fn inner(self) -> f32 {
        (self.column - self.padding * 2.0).max(0.0)
    }

    pub(super) fn bubble(self) -> f32 {
        self.inner() * BUBBLE_SHARE
    }

    /// One row of a transcript: the column's width and side padding.
    pub(super) fn row(self) -> Div {
        div()
            .w(px(self.column))
            .min_w_0()
            .flex_shrink_0()
            .px(px(self.padding))
            .flex()
            .flex_col()
    }

    /// Web `mx-auto w-full max-w-3xl min-w-0 p-4 sm:px-6`. A px width,
    /// because percentages inside a scroll container measure as indefinite.
    pub(super) fn column(self) -> Div {
        div()
            .w(px(self.column))
            .min_w_0()
            .flex_shrink_0()
            .px(px(self.padding))
            .py(px(PAGE_PADDING_PX))
            .flex()
            .flex_col()
    }
}

/// Measures the page it fills into `width` as it is drawn, redrawing the
/// panel when the width changes.
pub(super) fn measure_width(
    width: Rc<Cell<f32>>,
    cx: &Context<'_, ReactiveAutomations>,
) -> impl IntoElement {
    let entity = cx.entity_id();
    canvas(
        move |bounds, _, cx| {
            let measured = bruhs_ui::zoom::css_px(bounds.size.width);
            if (width.get() - measured).abs() > 0.5 {
                width.set(measured);
                cx.notify(entity);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl ReactiveAutomations {
    /// The bruh whose page is open.
    pub(crate) fn bruh_page_agent(&self) -> Option<&str> {
        self.bruh.as_ref().map(|page| page.agent_id.as_str())
    }

    pub(crate) fn task_thread(&self) -> Option<&TaskThreadLocation> {
        self.bruh.as_ref()?.task_thread.as_ref()
    }

    pub(crate) fn show_task_thread(
        &mut self,
        location: TaskThreadLocation,
        cx: &mut Context<'_, Self>,
    ) {
        let mut page = BruhPage::new(location.agent_id.clone());
        page.task_thread = Some(location);
        page.thread_menu = Some(TaskThreadMenu::new(cx));
        self.bruh = Some(page);
        cx.notify();
    }

    /// Show `agent_id`'s page, or none. Another bruh starts on its Chat tab.
    pub(crate) fn show_bruh(&mut self, agent_id: Option<String>, cx: &mut Context<'_, Self>) {
        if self.bruh_page_agent() == agent_id.as_deref() && self.task_thread().is_none() {
            return;
        }
        self.bruh = agent_id.map(BruhPage::new);
        cx.notify();
    }

    /// `BRUHS_DESKTOP_SMOKE_SCENE=bruh-settings:<id>`: the Settings tab.
    #[cfg(debug_assertions)]
    pub(crate) fn smoke_show_bruh_settings(&mut self, agent_id: &str, cx: &mut Context<'_, Self>) {
        self.show_bruh(Some(agent_id.to_string()), cx);
        self.set_bruh_tab(BruhTab::Settings, cx);
    }

    /// `BRUHS_DESKTOP_SMOKE_SCENE=bruh-computer:<id>`: the Computer tab;
    /// `bruh-computer-held:<id>` also takes control.
    #[cfg(debug_assertions)]
    pub(crate) fn smoke_show_bruh_computer(
        &mut self,
        agent_id: &str,
        take_control: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_bruh(Some(agent_id.to_string()), cx);
        self.set_bruh_tab(BruhTab::Computer, cx);
        if let Some(page) = self.bruh.as_mut() {
            page.hold_computer = take_control;
        }
    }

    /// `BRUHS_DESKTOP_SMOKE_SCENE=bruh-routine:<agent>:<subscription>`: the
    /// Routines tab with that routine's editor open, as Edit automation
    /// opens it. False when the snapshot has no such routine.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn smoke_edit_routine(
        &mut self,
        agent_id: &str,
        subscription_id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.show_bruh(Some(agent_id.to_string()), cx);
        self.set_bruh_tab(BruhTab::Routines, cx);
        let Some(setup) = self.snapshot.as_ref().and_then(|snapshot| {
            snapshot
                .subscriptions
                .iter()
                .find(|subscription| {
                    subscription.id == subscription_id && subscription.agent_id == agent_id
                })
                .and_then(|subscription| AutomationSetup::from_subscription(snapshot, subscription))
        }) else {
            return false;
        };
        self.open_routine(Some(setup), agent_id, window, cx);
        matches!(self.editor, Some(Editor::Automation(_)))
    }

    /// The open page's bruh name, as the snapshot has it.
    #[cfg(debug_assertions)]
    pub(crate) fn smoke_bruh_name(&self) -> Option<String> {
        let agent_id = self.bruh_page_agent()?;
        let snapshot = self.snapshot.as_ref()?;
        let state = snapshot
            .bruhs
            .iter()
            .find(|bruh| bruh.agent_id == agent_id)?;
        Some(state.name.clone())
    }

    #[cfg(test)]
    pub(super) fn computer_view_for_test(&self) -> Option<Entity<ComputerView>> {
        self.bruh.as_ref()?.computer.clone()
    }

    #[cfg(test)]
    pub(crate) fn open_bruh_for_test(
        &mut self,
        agent_id: &str,
        tab: BruhTab,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_bruh(Some(agent_id.to_string()), cx);
        self.set_bruh_tab(tab, cx);
    }

    pub(super) fn set_bruh_tab(&mut self, tab: BruhTab, cx: &mut Context<'_, Self>) {
        if let Some(page) = self.bruh.as_mut() {
            page.tab = tab;
            cx.notify();
        }
    }

    pub(super) fn bruh_settings_look_mut(&mut self) -> Option<&mut BruhLook> {
        self.bruh_settings_mut().map(|form| &mut form.look)
    }

    fn bruh_settings_mut(&mut self) -> Option<&mut SettingsForm> {
        self.bruh.as_mut()?.settings.as_mut()
    }

    /// Keep the open settings' Computer switch and vault grants on the
    /// stored values where the owner can't or didn't change them.
    pub(super) fn sync_bruh_stored(&mut self, cx: &App) {
        let protocol = self.crew.protocol;
        let vault_reason = self.vault_reason();
        let Some(agent_id) = self.bruh_page_agent() else {
            return;
        };
        let Some((stored, vault)) = self
            .bruh_state(agent_id)
            .map(|state| (state.computer, state.vault.clone()))
        else {
            return;
        };
        if let Some(form) = self.bruh_settings_mut() {
            form.sync_computer(stored, protocol, cx);
            let off = form.vault_block(vault_reason, cx).is_some();
            form.sync_vault(&vault, off);
        }
    }

    #[cfg(test)]
    pub(super) fn bruh_vault(&self) -> Option<&VaultGrantsState> {
        self.bruh.as_ref().map(|page| &page.vault)
    }

    pub(super) fn bruh_vault_mut(&mut self) -> Option<&mut VaultGrantsState> {
        self.bruh.as_mut().map(|page| &mut page.vault)
    }

    pub(super) fn bruh_apps(&self) -> Option<&AppGrantsState> {
        self.bruh.as_ref().map(|page| &page.apps)
    }

    pub(super) fn bruh_apps_mut(&mut self) -> Option<&mut AppGrantsState> {
        self.bruh.as_mut().map(|page| &mut page.apps)
    }

    /// Grant entry `id` to the open bruh, or take it back, in the form.
    pub(super) fn toggle_bruh_grant(&mut self, id: &str, on: bool, cx: &mut Context<'_, Self>) {
        self.edit_bruh_settings(
            |form| bruhs_models::crew::toggle_vault_grant(&mut form.vault, id, on),
            cx,
        );
    }

    fn bruh_state(&self, agent_id: &str) -> Option<&BruhState> {
        self.snapshot
            .as_ref()?
            .bruhs
            .iter()
            .find(|bruh| bruh.agent_id == agent_id)
    }

    /// Why crew commands are off, once the service is known to be older.
    pub(crate) fn crew_reason(&self) -> Option<&'static str> {
        if self.crew_ready() {
            return None;
        }
        self.crew
            .protocol
            .and_then(|protocol| service_notice(protocol, None))
            .map(ServiceNotice::message)
    }

    /// Stop, Save and the approval buttons wait for a current service.
    fn crew_disabled(&self) -> bool {
        self.busy || !self.crew_ready()
    }

    /// Read the open page's newest runs again.
    pub(super) fn reload_bruh_runs(&mut self, cx: &mut Context<'_, Self>) {
        let client = self.client.clone();
        let Some(page) = self.bruh.as_mut() else {
            return;
        };
        page.runs_requested = true;
        // Tests never reach a server.
        if cfg!(test) {
            return;
        }
        page.runs_revision = page.runs_revision.wrapping_add(1);
        let revision = page.runs_revision;
        let agent_id = page.agent_id.clone();
        let requested = agent_id.clone();
        let destination = page.task_thread.clone();
        let filter = destination.as_ref().map(|d| d.thread_id.to_string());
        let operation = spawn_tokio(cx, async move {
            client
                .agent_thread_runs(&requested, None, filter.as_deref())
                .await
        });
        page.newest_request = Some(cx.spawn(async move |this, cx| {
            let result = operation.await;
            let _ = this.update(cx, |this, cx| {
                let Some(page) = this.bruh.as_mut().filter(|page| {
                    page.agent_id == agent_id
                        && page.runs_revision == revision
                        && page.task_thread == destination
                }) else {
                    return;
                };
                match result {
                    Ok(runs) => page.runs.take_newest(runs),
                    Err(error) => page.runs.error = Some(reactive_error(error)),
                }
                cx.notify();
            });
        }));
    }

    /// Load earlier: the page of runs before the oldest shown.
    fn load_earlier_bruh_runs(&mut self, cx: &mut Context<'_, Self>) {
        let client = self.client.clone();
        let Some(page) = self.bruh.as_mut() else {
            return;
        };
        let Some(before) = page.runs.oldest.clone() else {
            return;
        };
        if page.loading_earlier || cfg!(test) {
            return;
        }
        page.loading_earlier = true;
        let agent_id = page.agent_id.clone();
        let requested = agent_id.clone();
        let destination = page.task_thread.clone();
        let filter = destination.as_ref().map(|d| d.thread_id.to_string());
        let operation = spawn_tokio(cx, async move {
            client
                .agent_thread_runs(&requested, Some(&before), filter.as_deref())
                .await
        });
        page.earlier_request = Some(cx.spawn(async move |this, cx| {
            let result = operation.await;
            let _ =
                this.update(cx, |this, cx| {
                    let Some(page) = this.bruh.as_mut().filter(|page| {
                        page.agent_id == agent_id && page.task_thread == destination
                    }) else {
                        return;
                    };
                    page.loading_earlier = false;
                    match result {
                        Ok(runs) => page.runs.take_earlier(runs),
                        Err(error) => page.runs.error = Some(reactive_error(error)),
                    }
                    cx.notify();
                });
        }));
        cx.notify();
    }

    #[cfg(test)]
    pub(super) fn show_bruh_runs_for_test(&mut self, runs: Vec<ReactiveRun>) {
        if let Some(page) = self.bruh.as_mut() {
            page.runs.take_newest(runs);
        }
    }

    /// The page's inputs and data, made before it draws. The work runs only
    /// when the snapshot or the runs changed since the last frame.
    pub(super) fn ensure_bruh_page(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.settle_memory_decision(window, cx);
        // Settings reads the vault listing as it opens and forgets it as
        // it closes, as the web's section does.
        match self.bruh.as_mut() {
            Some(page) if page.tab != BruhTab::Settings => page.vault.reset(),
            Some(page) if page.vault.idle() => self.load_bruh_vault(cx),
            _ => {}
        }
        match self.bruh.as_mut() {
            Some(page) if page.tab != BruhTab::Settings => page.apps.reset(),
            Some(page) if page.apps.idle() => self.load_bruh_apps(cx),
            _ => {}
        }
        let client = self.client.clone();
        let panel = cx.weak_entity();
        let Some(page) = self.bruh.as_mut() else {
            return;
        };
        if page.tab != BruhTab::Computer {
            page.computer = None;
        } else if page.computer.is_none() {
            let agent_id = page.agent_id.clone();
            let hold = std::mem::take(&mut page.hold_computer);
            page.computer = Some(cx.new(|cx| {
                let mut view = ComputerView::new(agent_id, client, panel, window, cx);
                if hold {
                    view.take_control_when_ready();
                }
                view
            }));
        }
        page.list.sync_header(format!(
            "{}:{}:{}",
            page.runs.more,
            page.runs.error.is_some(),
            page.lines.is_empty()
        ));
        let stamp = (self.snapshot_rev, page.runs.version);
        let current = page.built_for == Some(stamp) && page.message.is_some();
        let requested = page.runs_requested;
        if current {
            if !requested {
                self.reload_bruh_runs(cx);
            }
            return;
        }
        let saved = self
            .bruh_page_agent()
            .and_then(|agent_id| current_settings(self.snapshot.as_ref()?, agent_id));
        let outbox = self
            .snapshot
            .as_ref()
            .map_or(&[][..], |snapshot| snapshot.outbox.as_slice());
        let Some(page) = self.bruh.as_mut() else {
            return;
        };
        // Outbox events belong to an agent. In a task thread, show only events for this transcript.
        let scoped_outbox;
        let outbox = if page.task_thread.is_some() {
            let ids: HashSet<_> = page.runs.runs.iter().map(|run| run.id.as_str()).collect();
            scoped_outbox = outbox
                .iter()
                .filter(|item| ids.contains(item.run_id.as_str()))
                .cloned()
                .collect::<Vec<_>>();
            scoped_outbox.as_slice()
        } else {
            outbox
        };
        page.built_for = Some(stamp);
        if page.message.is_none() {
            let message = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .submit_on_enter(true)
                    .placeholder("Message")
            });
            page._subscriptions.push(cx.subscribe_in(
                &message,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } => this.send_bruh_chat(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ));
            if page.task_thread.is_some() {
                message.update(cx, |input, cx| input.focus(window, cx));
            }
            page.message = Some(message);
        }
        if let Some(saved) = saved {
            match page.settings.as_mut() {
                None => page.settings = Some(SettingsForm::new(&saved, window, cx)),
                Some(form) if form.shown != saved => {
                    let current = form.edited(cx);
                    if current == form.shown || current == saved {
                        form.fill(&saved, window, cx);
                    }
                }
                Some(_) => {}
            }
        }
        let agent_id = page.agent_id.clone();
        page.replies.retain(|id, _| {
            outbox
                .iter()
                .any(|item| item.id == *id && open_question(item, &agent_id))
        });
        for item in outbox.iter().filter(|item| open_question(item, &agent_id)) {
            if !page.replies.contains_key(&item.id) {
                page.replies
                    .insert(item.id.clone(), reply_field(window, cx));
            }
        }
        page.lines = Rc::new(if page.task_thread.is_some() {
            bruhs_models::crew::task_transcript(&agent_id, &page.runs.runs, outbox)
        } else {
            transcript(&agent_id, &page.runs.runs, outbox)
        });
        page.prose = page
            .lines
            .iter()
            .filter_map(|line| match line {
                TranscriptItem::Bruh { run_id, .. } => {
                    Some((run_id.clone(), crew_markdown(chat_markdown(line)?)))
                }
                _ => None,
            })
            .collect();
        page.list.sync(page.lines.iter().map(line_key).collect());
        let shown = chat_follow_key(&page.lines);
        if shown != page.followed {
            page.list.follow();
            page.followed = shown;
        }
        if !page.runs_requested {
            self.reload_bruh_runs(cx);
        }
    }

    fn task_thread_block(&self) -> Option<&'static str> {
        let location = self.task_thread()?;
        let snapshot = self.snapshot.as_ref()?;
        (snapshot.task_threads.get(&location.task_id) != Some(&location.thread_id))
            .then_some("This task no longer uses this thread.")
    }

    fn send_bruh_chat(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(page) = self.bruh.as_ref() else {
            return;
        };
        let Some(message) = page.message.clone() else {
            return;
        };
        let agent_id = page.agent_id.clone();
        let text = value(&message, cx);
        let blocked = self
            .task_thread_block()
            .or_else(|| composer_block(self.bruh_state(&agent_id).map(|state| state.status)));
        if text.trim().is_empty() || blocked.is_some() {
            return;
        }
        let command = match &page.task_thread {
            Some(location) => ReactiveCommand::ChatInTaskThread {
                task_id: location.task_id.clone(),
                thread_id: location.thread_id.clone(),
                message: text,
            },
            None => ReactiveCommand::Chat {
                agent_id,
                message: text,
                run_id: None,
            },
        };
        self.send_all(vec![command], Scope::General, cx);
        message.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// Reply to question `id` with what `input` holds, from a bruh's chat
    /// or a room.
    pub(super) fn answer_question(
        &mut self,
        id: &str,
        input: Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let text = value(&input, cx);
        if text.trim().is_empty() || self.busy {
            return;
        }
        self.send_all(
            vec![ReactiveCommand::AnswerOutbox {
                id: id.to_string(),
                message: text,
            }],
            Scope::General,
            cx,
        );
        input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// Stop this bruh, or resume it when it is paused.
    fn stop_or_resume_bruh(&mut self, cx: &mut Context<'_, Self>) {
        if self.crew_disabled() {
            return;
        }
        let Some(agent_id) = self.bruh_page_agent().map(str::to_string) else {
            return;
        };
        let paused = self
            .bruh_state(&agent_id)
            .is_some_and(|state| state.status == BruhStatus::Paused);
        let command = if paused {
            ReactiveCommand::ResumeBruh { agent_id }
        } else {
            ReactiveCommand::StopBruh { agent_id }
        };
        self.send_all(vec![command], Scope::General, cx);
    }

    fn decide_bruh_approval(&mut self, id: &str, approve: bool, cx: &mut Context<'_, Self>) {
        if self.crew_disabled() {
            return;
        }
        self.send_all(
            vec![ReactiveCommand::DecideApproval {
                id: id.to_string(),
                approve,
            }],
            Scope::General,
            cx,
        );
    }

    fn edit_bruh_settings(
        &mut self,
        change: impl FnOnce(&mut SettingsForm),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(form) = self.bruh_settings_mut() {
            change(form);
            cx.notify();
        }
    }

    /// Save: the agent when its fields changed, then the bruh.
    fn save_bruh_settings(&mut self, cx: &mut Context<'_, Self>) {
        if self.crew_disabled() {
            return;
        }
        let Some(page) = self.bruh.as_mut() else {
            return;
        };
        let Some(form) = page.settings.as_mut() else {
            return;
        };
        form.clamp(cx);
        // A level the clamp lowered can turn the Computer switch and the
        // Vault section off.
        self.sync_bruh_stored(cx);
        let Some(page) = self.bruh.as_mut() else {
            return;
        };
        let Some(form) = page.settings.as_mut() else {
            return;
        };
        let edited = form.edited(cx);
        if edited.name.trim().is_empty() {
            form.invalid = Some("Give the bruh a name.".into());
            cx.notify();
            return;
        }
        if let Err(error) = ModelId::try_from(edited.model.clone()) {
            form.invalid = Some(error.to_string());
            cx.notify();
            return;
        }
        form.invalid = None;
        let agent_id = page.agent_id.clone();
        let commands = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| {
                let agent = snapshot.agents.iter().find(|agent| agent.id == agent_id)?;
                let state = snapshot
                    .bruhs
                    .iter()
                    .find(|bruh| bruh.agent_id == agent_id)?;
                Some(settings_commands_for(
                    self.crew.protocol,
                    agent,
                    state,
                    &edited,
                ))
            })
            .unwrap_or_default();
        self.send_all(commands, Scope::General, cx);
        cx.notify();
    }

    /// The bruh page: header, tabs and the open tab, or why it can't show.
    pub(crate) fn render_bruh_page(
        &self,
        agent_id: &str,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let layout = Layout::measured(
            self.bruh.as_ref().map_or(0.0, |page| page.width.get()),
            window,
        );
        let root = div()
            .debug_selector(|| "desktop-bruh-page".to_string())
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme::longan_950())
            .text_color(theme::rambutan_300())
            .line_height(relative(1.5))
            .when_some(self.bruh.as_ref(), |root, page| {
                root.child(measure_width(page.width.clone(), cx))
            });
        let Some(snapshot) = &self.snapshot else {
            let pending = match &self.load_error {
                Some(message) => div()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .child(alert("desktop-bruh-load-error", message.clone()))
                    .child(page_button(
                        "desktop-bruh-retry",
                        "Retry",
                        WebButtonVariant::Outline,
                        self.reading,
                        cx,
                        |this, _, cx| this.refresh_snapshot(cx),
                    )),
                None => div().p_6().child(
                    div()
                        .id("desktop-bruh-loading")
                        .debug_selector(|| "desktop-bruh-loading".to_string())
                        .role(Role::Status)
                        .font_family(theme::CODE_FONT_FAMILY)
                        .text_size(px(SMALL_TEXT_PX))
                        .text_color(theme::rambutan_400())
                        .child("Loading this bruh…"),
                ),
            };
            return root.child(pending);
        };
        let Some(state) = snapshot.bruhs.iter().find(|bruh| bruh.agent_id == agent_id) else {
            return root.child(
                div()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .id("desktop-bruh-gone")
                            .role(Role::Heading)
                            .font_family(theme::HEADING_FONT_FAMILY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(TITLE_TEXT_PX))
                            .text_color(theme::rambutan_100())
                            .child("This bruh no longer exists."),
                    )
                    .child(on_press_view(
                        div()
                            .id("desktop-bruh-open-workflows")
                            .debug_selector(|| "desktop-bruh-open-workflows".to_string())
                            .role(Role::Link)
                            .aria_label("Open Agent workflows")
                            .tab_index(0)
                            .cursor_pointer()
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .focus_visible(|el| el.border_color(theme::persimmon_400()))
                            .font_family(theme::UI_FONT_FAMILY)
                            .text_size(px(SMALL_TEXT_PX))
                            .text_color(theme::blueberry_300())
                            .underline()
                            .hover(|el| el.text_color(theme::blueberry_200()))
                            .child("Open Agent workflows"),
                        cx,
                        |_, _, cx| cx.emit(ReactiveOpenAutomations),
                    )),
            );
        };
        let tab = self.bruh.as_ref().map_or(BruhTab::Chat, |page| page.tab);
        let job = snapshot
            .agents
            .iter()
            .find(|agent| agent.id == agent_id)
            .map(|agent| job_line(&agent.instructions).to_string())
            .unwrap_or_default();
        let body = match tab {
            BruhTab::Chat => self.render_bruh_chat(state, layout, cx),
            BruhTab::Computer => div().flex_1().min_h_0().flex().flex_col().when_some(
                self.bruh.as_ref().and_then(|page| page.computer.clone()),
                |body, view| body.child(view),
            ),
            BruhTab::Memory => self.render_bruh_scroll(
                "desktop-bruh-memory",
                layout
                    .column()
                    .children(self.render_proposed_memory(agent_id, cx))
                    .child(self.render_agent_records(agent_id, cx)),
            ),
            BruhTab::Routines => self.render_bruh_scroll(
                "desktop-bruh-routines",
                layout
                    .column()
                    .gap_3()
                    .child(self.render_bruh_routines(agent_id, cx)),
            ),
            BruhTab::Settings => self.render_bruh_scroll(
                "desktop-bruh-settings",
                layout.column().child(self.render_bruh_settings(layout, cx)),
            ),
        };
        let error = self.error.clone().or_else(|| self.load_error.clone());
        let header = if let Some(location) = self.task_thread() {
            let title = snapshot
                .selected_task_threads
                .as_ref()
                .and_then(|all| all.get(&location.task_id))
                .filter(|c| c.thread_id == location.thread_id)
                .map(|c| c.title.clone())
                .or_else(|| {
                    snapshot
                        .subscriptions
                        .iter()
                        .find(|sub| {
                            sub.id == location.task_id
                                && snapshot.task_threads.get(&sub.id) == Some(&location.thread_id)
                        })
                        .and_then(|sub| sub.task_title.clone())
                })
                .unwrap_or_else(|| location.title.clone());
            let heading = div()
                .id("task-thread-header")
                .debug_selector(|| "task-thread-header".into())
                .role(Role::Heading)
                .aria_label(title.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme::rambutan_100())
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.clone());
            div()
                .flex()
                .items_center()
                .gap_2()
                .px(px(layout.padding))
                .py_2()
                .border_b_1()
                .border_color(theme::ring_modal())
                .child(heading)
                .when(snapshot.can_delete_task_threads, |el| {
                    el.child(self.thread_actions(location, &title, snapshot, cx))
                })
                .into_any_element()
        } else {
            self.render_bruh_header(state, &job, layout, cx)
                .into_any_element()
        };
        root.child(header)
            .when(self.task_thread().is_none(), |root| {
                root.child(self.render_bruh_tabs(tab, layout, cx))
            })
            .child(
                div()
                    .id("desktop-bruh-tabpanel")
                    .role(Role::TabPanel)
                    .aria_label(tab.label())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .when_some(
                error.filter(|_| tab != BruhTab::Routines),
                |root, message| {
                    root.child(
                        div()
                            .flex_shrink_0()
                            .mx(px(layout.padding))
                            .mb_3()
                            .child(alert("desktop-bruh-error", message)),
                    )
                },
            )
    }

    fn render_bruh_scroll(&self, id: &'static str, column: Div) -> Div {
        div().flex_1().min_h_0().flex().flex_col().child(
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .overflow_y_scrollbar()
                .child(column),
        )
    }

    fn render_bruh_header(
        &self,
        state: &BruhState,
        job: &str,
        layout: Layout,
        cx: &Context<'_, Self>,
    ) -> Div {
        let paused = state.status == BruhStatus::Paused;
        let wake = state.next_wake_ms.map(local_time);
        div()
            .debug_selector(|| "desktop-bruh-header".to_string())
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .border_b_1()
            .border_color(theme::longan_800().opacity(HAIRLINE_OPACITY))
            .px(px(layout.padding))
            .py_3()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(bruh_face(
                        SharedString::from(format!("page-{}", state.agent_id)),
                        PAGE_FACE_PX,
                        state.look.clone(),
                        state.status,
                        cx,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("desktop-bruh-name")
                                    .debug_selector(|| "desktop-bruh-name".to_string())
                                    .role(Role::Heading)
                                    .font_family(theme::HEADING_FONT_FAMILY)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(TITLE_TEXT_PX))
                                    .text_color(theme::rambutan_100())
                                    .child(state.name.clone()),
                            )
                            .when(!job.is_empty(), |el| {
                                el.child(
                                    div()
                                        .debug_selector(|| "desktop-bruh-job".to_string())
                                        .min_w_0()
                                        .truncate()
                                        .font_family(theme::CODE_FONT_FAMILY)
                                        .text_size(px(SMALL_TEXT_PX))
                                        .text_color(theme::rambutan_400())
                                        .child(job.to_string()),
                                )
                            })
                            .child(small_text(
                                status_line(state.status, wake.as_deref()),
                                theme::rambutan_500(),
                            )),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .when_some(self.crew_reason(), |el, reason| {
                        el.child(small_text(reason, theme::rambutan_400()))
                    })
                    .child(page_button(
                        "desktop-bruh-stop",
                        if paused { "Resume" } else { "Stop" },
                        WebButtonVariant::Outline,
                        self.crew_disabled(),
                        cx,
                        |this, _, cx| this.stop_or_resume_bruh(cx),
                    )),
            )
    }

    fn render_bruh_tabs(&self, tab: BruhTab, layout: Layout, cx: &Context<'_, Self>) -> Div {
        let view = cx.entity().downgrade();
        div()
            .flex_shrink_0()
            .flex()
            .border_b_1()
            .border_color(theme::longan_800().opacity(HAIRLINE_OPACITY))
            .px(px(layout.padding))
            .py(px(TABS_Y_PADDING_PX))
            .child(
                bruhs_ui::tabs::Tabs::new(
                    "desktop-bruh-tabs",
                    "Bruh sections",
                    bruhs_ui::tabs::TabStyle::Segmented,
                    BruhTab::ALL
                        .iter()
                        .position(|option| *option == tab)
                        .unwrap_or(0),
                )
                .items(BruhTab::ALL.into_iter().map(|option| {
                    let selector = format!("desktop-bruh-tab-{}", option.key());
                    bruhs_ui::tabs::TabItem::new(
                        SharedString::from(selector.clone()),
                        option.label(),
                    )
                    .debug_selector(selector)
                    .child(option.label())
                }))
                .on_select(move |index, _, cx| {
                    if let Some(&option) = BruhTab::ALL.get(index) {
                        view.update(cx, |this, cx| this.set_bruh_tab(option, cx))
                            .ok();
                    }
                }),
            )
    }

    fn render_bruh_chat(&self, state: &BruhState, layout: Layout, cx: &Context<'_, Self>) -> Div {
        let Some(page) = self.bruh.as_ref() else {
            return div();
        };
        let blocked = self
            .task_thread_block()
            .or_else(|| composer_block(Some(state.status)));
        let empty = page
            .message
            .as_ref()
            .is_none_or(|message| value(message, cx).trim().is_empty());
        let composer = layout
            .column()
            .gap_2()
            .when_some(blocked, |el, reason| {
                el.child(small_text(reason, theme::rambutan_400()))
            })
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_end()
                    .gap_2()
                    .when_some(page.message.as_ref(), |el, message| {
                        el.child(
                            div()
                                .debug_selector(|| "desktop-bruh-message".to_string())
                                .min_w_0()
                                .flex_1()
                                .child(
                                    Textarea::new(message)
                                        .aria_label("Message")
                                        .disabled(blocked.is_some())
                                        .h(px(TWO_ROWS_PX))
                                        .px(px(FIELD_X_PADDING_PX))
                                        .font_family(theme::CODE_FONT_FAMILY)
                                        .text_size(px(FIELD_TEXT_PX)),
                                ),
                        )
                    })
                    .child(page_button(
                        "desktop-bruh-send",
                        "Send",
                        WebButtonVariant::Primary,
                        blocked.is_some() || empty,
                        cx,
                        |this, window, cx| this.send_bruh_chat(window, cx),
                    )),
            );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(transcript_view(
                "desktop-bruh-transcript",
                "Conversation",
                &page.list,
                layout,
                cx,
                move |this, index, cx| {
                    let page = this.bruh.as_ref()?;
                    Some(match index.checked_sub(1) {
                        None => this.render_bruh_head(page, cx),
                        Some(at) => {
                            let look = this
                                .bruh_state(&page.agent_id)
                                .map(|state| state.look.clone())
                                .unwrap_or_default();
                            this.render_bruh_line(page.lines.get(at)?.clone(), &look, layout, cx)
                        }
                    })
                },
            ))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .border_t_1()
                    .border_color(theme::longan_800().opacity(HAIRLINE_OPACITY))
                    .child(composer),
            )
    }

    /// What sits above the chat's lines: Load earlier, the error and the
    /// empty line.
    fn render_bruh_head(&self, page: &BruhPage, cx: &Context<'_, Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(page.runs.more, |el| {
                el.child(div().flex().justify_center().child(page_button(
                    "desktop-bruh-load-earlier",
                    LOAD_EARLIER,
                    WebButtonVariant::Ghost,
                    page.loading_earlier,
                    cx,
                    |this, _, cx| this.load_earlier_bruh_runs(cx),
                )))
            })
            .when_some(page.runs.error.clone(), |el, message| {
                el.child(alert("desktop-bruh-runs-error", message))
            })
            .when(page.lines.is_empty() && page.runs.error.is_none(), |el| {
                el.child(
                    div()
                        .font_family(theme::CODE_FONT_FAMILY)
                        .text_size(px(SMALL_TEXT_PX))
                        .text_color(theme::rambutan_500())
                        .child("Nothing here yet. Say hi."),
                )
            })
            .into_any_element()
    }

    fn render_bruh_line(
        &self,
        line: TranscriptItem,
        look: &BruhLook,
        layout: Layout,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        match line {
            // A message from a thread's agent names its sender, as thread
            // chats do.
            TranscriptItem::Owner {
                text,
                pending,
                caption,
                ..
            } => div()
                .min_w_0()
                .flex()
                .flex_col()
                .items_end()
                .gap_1()
                .when_some(caption, |el, caption| {
                    el.child(small_text(caption, theme::blueberry_400()))
                })
                .child(
                    bubble(layout.bubble())
                        .bg(theme::longan_800())
                        .text_color(theme::rambutan_100())
                        .child(text),
                )
                .when(pending, |el| {
                    el.child(small_text("Waiting for a reply", theme::rambutan_500()))
                })
                .into_any_element(),
            TranscriptItem::Bruh {
                run_id,
                text,
                trigger,
                failed,
                ..
            } => div()
                .min_w_0()
                .flex()
                .items_start()
                .gap_2()
                .child(div().flex_none().child(braille_face(
                    RAIL_FACE_PX,
                    &still_view(look, BruhStatus::Working),
                )))
                .child(
                    div()
                        .min_w_0()
                        .max_w(px(layout.bubble()))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when_some(trigger, |el, trigger| {
                            el.child(small_text(trigger, theme::rambutan_500()))
                        })
                        .child(
                            match self
                                .bruh
                                .as_ref()
                                .and_then(|page| page.prose.get(&run_id))
                                .filter(|_| !failed)
                            {
                                Some(markdown) => prose_bubble(
                                    format!("bruh-md-{run_id}"),
                                    markdown.clone(),
                                    layout,
                                    cx,
                                ),
                                None => bubble(layout.bubble())
                                    .bg(theme::lychee_500().opacity(ERROR_FILL_OPACITY))
                                    .text_color(theme::lychee_200())
                                    .child(text)
                                    .into_any_element(),
                            },
                        ),
                )
                .into_any_element(),
            TranscriptItem::Card { item } if item.approval.is_some() => {
                self.render_bruh_approval(&item, layout, cx)
            }
            TranscriptItem::Card { item } => {
                let reply = self
                    .bruh
                    .as_ref()
                    .and_then(|page| page.replies.get(&item.id))
                    .map(|(input, _)| input);
                self.render_bruh_question(&item, reply, layout, cx)
            }
            TranscriptItem::Review {
                run_id,
                trigger,
                prompt,
                ..
            } => self.render_bruh_review(&run_id, trigger, prompt, layout, cx),
        }
    }

    /// A run waiting for review (web `review_card`): Run starts it, Dismiss
    /// cancels it. Every service knows both commands.
    fn render_bruh_review(
        &self,
        run_id: &str,
        trigger: &'static str,
        prompt: String,
        layout: Layout,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let (run, dismiss) = (run_id.to_string(), run_id.to_string());
        let prompt_id = format!("desktop-bruh-review-prompt-{run_id}");
        self.render_bruh_card(run_id, "Run waiting for review", layout)
            .child(small_text(
                format!("{trigger}: waiting for your review"),
                theme::rambutan_400(),
            ))
            .child(
                div()
                    .id(SharedString::from(prompt_id))
                    .max_h(px(DETAIL_MAX_PX))
                    .overflow_y_scroll()
                    .p_2()
                    .rounded(px(RADIUS_GRAPE_PX))
                    .bg(theme::longan_950())
                    .font_family(theme::CODE_FONT_FAMILY)
                    .text_size(px(LABEL_TEXT_PX))
                    .text_color(theme::rambutan_300())
                    .child(prompt),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(page_button(
                        format!("desktop-bruh-run-{run_id}"),
                        "Run",
                        WebButtonVariant::Primary,
                        self.busy,
                        cx,
                        move |this, _, cx| {
                            this.send_all(
                                vec![ReactiveCommand::ApproveRun { id: run.clone() }],
                                Scope::General,
                                cx,
                            );
                        },
                    ))
                    .child(page_button(
                        format!("desktop-bruh-dismiss-{run_id}"),
                        "Dismiss",
                        WebButtonVariant::Outline,
                        self.busy,
                        cx,
                        move |this, _, cx| {
                            this.send_all(
                                vec![ReactiveCommand::CancelRun {
                                    id: dismiss.clone(),
                                }],
                                Scope::General,
                                cx,
                            );
                        },
                    )),
            )
            .into_any_element()
    }

    /// A question, approval or review card at the chat's card width.
    pub(super) fn render_bruh_card(
        &self,
        id: &str,
        aria: &'static str,
        layout: Layout,
    ) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("desktop-bruh-card-{id}")))
            .role(Role::Article)
            .aria_label(aria)
            .min_w_0()
            .max_w(px(layout.bubble()))
            .p_3()
            .rounded(px(RADIUS_GRAPE_PX))
            .bg(theme::longan_900())
            .border_1()
            .border_color(theme::longan_700())
            .flex()
            .flex_col()
            .gap_2()
    }

    /// An approval card (web `approval_card`), decided inline.
    pub(super) fn render_bruh_approval(
        &self,
        item: &OutboxItem,
        layout: Layout,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let (summary, detail) = item
            .approval
            .as_ref()
            .map(|approval| (approval.summary.clone(), approval.detail.clone()))
            .unwrap_or_default();
        let card = self
            .render_bruh_card(&item.id, "Approval", layout)
            .child(small_text(APPROVAL_WANTS, theme::rambutan_400()))
            .child(
                div()
                    .font_family(theme::CODE_FONT_FAMILY)
                    .text_size(px(BODY_TEXT_PX))
                    .text_color(theme::rambutan_100())
                    .child(summary),
            )
            .when_some(detail, |card, detail| {
                let id = format!("desktop-bruh-detail-{}", item.id);
                card.child(
                    div()
                        .id(SharedString::from(id.clone()))
                        .debug_selector(move || id)
                        .aria_label("Full request")
                        .max_h(px(DETAIL_MAX_PX))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded(px(RADIUS_GRAPE_PX))
                        .bg(theme::longan_950())
                        .font_family(theme::CODE_FONT_FAMILY)
                        .text_size(px(LABEL_TEXT_PX))
                        .text_color(theme::rambutan_300())
                        .child(detail),
                )
            });
        let card = match approval_outcome(item) {
            Some(outcome) => card.child(small_text(outcome, theme::rambutan_400())),
            None => {
                // Only the owner's own app may decide an app, mail or vault
                // key card (fix wave B).
                let locked = locks_card(self.owner_only(), item.approval.as_ref());
                let disabled = self.crew_disabled() || locked;
                let (approve, deny) = (item.id.clone(), item.id.clone());
                card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(page_button(
                            format!("desktop-bruh-approve-{}", item.id),
                            "Approve",
                            WebButtonVariant::Primary,
                            disabled,
                            cx,
                            move |this, _, cx| this.decide_bruh_approval(&approve, true, cx),
                        ))
                        .child(page_button(
                            format!("desktop-bruh-deny-{}", item.id),
                            "Deny",
                            WebButtonVariant::Outline,
                            disabled,
                            cx,
                            move |this, _, cx| this.decide_bruh_approval(&deny, false, cx),
                        ))
                        .when_some(self.crew_reason(), |el, reason| {
                            el.child(small_text(reason, theme::rambutan_400()))
                        })
                        .when(locked, |el| {
                            let id = format!("desktop-bruh-owner-card-{}", item.id);
                            el.child(div().debug_selector(move || id).child(small_text(
                                at_own_address(OWNER_ONLY_CARD, self.client.base_url()),
                                theme::durian_300(),
                            )))
                        }),
                )
            }
        };
        card.into_any_element()
    }

    /// A question card (web `question_card`): the reply field is `reply`,
    /// which the page showing the card keeps.
    pub(super) fn render_bruh_question(
        &self,
        item: &OutboxItem,
        reply: Option<&Entity<TextareaState>>,
        layout: Layout,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let card = self
            .render_bruh_card(&item.id, "Question", layout)
            .child(
                div()
                    .font_family(theme::UI_FONT_FAMILY)
                    .text_size(px(SMALL_TEXT_PX))
                    .text_color(theme::rambutan_100())
                    .child(item.title.clone()),
            )
            .when(!item.message.trim().is_empty(), |el| {
                el.child(
                    div()
                        .font_family(theme::CODE_FONT_FAMILY)
                        .text_size(px(SMALL_TEXT_PX))
                        .text_color(theme::rambutan_300())
                        .child(item.message.clone()),
                )
            });
        if item.resolved_at.is_some() {
            return match &item.answer {
                Some(answer) => card.child(
                    div()
                        .font_family(theme::CODE_FONT_FAMILY)
                        .text_size(px(SMALL_TEXT_PX))
                        .text_color(theme::rambutan_400())
                        .child(format!("You answered: {answer}")),
                ),
                None => card.child(small_text("Dismissed", theme::rambutan_400())),
            }
            .into_any_element();
        }
        let Some(input) = reply else {
            return card.into_any_element();
        };
        let empty = value(input, cx).trim().is_empty();
        let id = item.id.clone();
        let answer = input.clone();
        card.child(
            Textarea::new(input)
                .aria_label(format!("Reply to {}", item.title))
                .h(px(TWO_ROWS_PX))
                .px(px(FIELD_X_PADDING_PX))
                .font_family(theme::CODE_FONT_FAMILY)
                .text_size(px(FIELD_TEXT_PX)),
        )
        .child(div().flex().child(page_button(
            format!("desktop-bruh-reply-{}", item.id),
            "Reply",
            WebButtonVariant::Primary,
            self.busy || empty,
            cx,
            move |this, window, cx| this.answer_question(&id, answer.clone(), window, cx),
        )))
        .into_any_element()
    }

    /// Routines: this bruh's automations, and new ones that run as it.
    fn render_bruh_routines(&self, agent_id: &str, cx: &Context<'_, Self>) -> Div {
        let disabled = self.busy || self.snapshot.is_none();
        let editor = match &self.editor {
            Some(Editor::Automation(editor)) if editor.locked_agent() == Some(agent_id) => {
                self.render_editor(cx)
            }
            _ => None,
        };
        let new_for = agent_id.to_string();
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(self.error.clone(), |el, message| {
                el.child(alert("desktop-bruh-error", message))
            })
            .child(
                div().flex().child(
                    control("desktop-bruh-new-routine", "New automation", disabled)
                        .on_activate(cx, move |this, window, cx| {
                            this.open_routine(None, &new_for, window, cx)
                        }),
                ),
            )
            .children(editor)
            .child(self.render_automation_cards_for(Some(agent_id), cx))
    }

    fn render_bruh_settings(&self, layout: Layout, cx: &Context<'_, Self>) -> Div {
        let Some(page) = self.bruh.as_ref() else {
            return div();
        };
        let Some(form) = page.settings.as_ref() else {
            return div();
        };
        let saved = self
            .bruh_page_agent()
            .and_then(|agent_id| current_settings(self.snapshot.as_ref()?, agent_id));
        // The stored level and model decide the Apps section's notice,
        // since its switches save at once.
        let apps_need_ask = saved.as_ref().and_then(|saved| {
            apps_unavailable(saved.access.level, AgentProvider::for_model(&saved.model))
        });
        // A client the service refused can lower the bruh but never raise
        // it (fix wave B): the controls that would raise it lock.
        let locks = match &saved {
            Some(saved) => RaiseLocks::new(self.owner_only(), &saved.access, saved.computer),
            None => RaiseLocks::new(false, &BruhAccess::default(), false),
        };
        let edited = form.edited(cx);
        let dirty = saved.is_some_and(|saved| saved != edited);
        let section = |heading_text: &'static str| {
            let heading_id = SharedString::from(format!("desktop-bruh-section-{heading_text}"));
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_3()
                .p_3()
                .rounded(px(RADIUS_GRAPE_PX))
                .bg(theme::longan_950().opacity(SECTION_FILL_OPACITY))
                .border_1()
                .border_color(theme::longan_700().opacity(SOFT_RING_OPACITY))
                .child(
                    div()
                        .id(heading_id)
                        .role(Role::Heading)
                        .font_family(theme::UI_FONT_FAMILY)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(SMALL_TEXT_PX))
                        .text_color(theme::rambutan_100())
                        .child(heading_text),
                )
        };
        let who = section("Who it is")
            .child(labelled(
                "Name",
                div()
                    .debug_selector(|| "desktop-bruh-settings-name".to_string())
                    .child(text_field(&form.name, "Name", false)),
            ))
            .child(labelled(
                "Job",
                Textarea::new(&form.job)
                    .aria_label("Job")
                    .h(px(FIVE_ROWS_PX))
                    .px(px(FIELD_X_PADDING_PX))
                    .font_family(theme::CODE_FONT_FAMILY)
                    .text_size(px(FIELD_TEXT_PX)),
            ));
        let model = labelled(
            "Model",
            div()
                .debug_selector(|| "desktop-bruh-settings-model".to_string())
                .child(text_field(&form.model, "Model", false)),
        );
        let effort = labelled("Effort", self.render_effort_dropdown(form, cx));
        // Web `sm:grid-cols-2`.
        let run = section("How it runs").child(if layout.wide {
            div()
                .min_w_0()
                .flex()
                .gap_3()
                .child(div().min_w_0().flex_1().child(model))
                .child(div().min_w_0().flex_1().child(effort))
        } else {
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_3()
                .child(model)
                .child(effort)
        });
        let options = access_options(&edited.model);
        let mut reasons: Vec<&'static str> =
            options.iter().filter_map(|(_, reason)| *reason).collect();
        reasons.dedup();
        let full = form.level == AccessLevel::Full;
        let (computer_reason, computer_off) =
            form.computer_block(self.crew.protocol, self.computer_unsupported(), cx);
        let vault_block = form.vault_block(self.vault_reason(), cx);
        let access = section("What it may do")
            .when(locks.any(), |el| {
                el.child(
                    div()
                        .debug_selector(|| "desktop-bruh-owner-notice".to_string())
                        .child(small_text(
                            at_own_address(OWNER_ONLY_ACCESS, self.client.base_url()),
                            theme::durian_300(),
                        )),
                )
            })
            .child({
                let view = cx.entity().downgrade();
                let level = form.level;
                let levels: Vec<AccessLevel> = options.iter().map(|(option, _)| *option).collect();
                bruhs_ui::tabs::Tabs::new(
                    "desktop-bruh-access",
                    "Access",
                    bruhs_ui::tabs::TabStyle::Segmented,
                    levels
                        .iter()
                        .position(|option| *option == level)
                        .unwrap_or(usize::MAX),
                )
                .radio()
                .fill()
                .min_w_0()
                .items(options.iter().map(|(option, reason)| {
                    let selector = format!(
                        "desktop-bruh-access-{}",
                        option.label().to_lowercase().replace(' ', "-")
                    );
                    bruhs_ui::tabs::TabItem::new(
                        SharedString::from(selector.clone()),
                        option.label(),
                    )
                    .debug_selector(selector)
                    .disabled(reason.is_some() || locks.level(*option, level))
                    .child(option.label())
                }))
                .on_select(move |index, _, cx| {
                    let Some(&option) = levels.get(index) else {
                        return;
                    };
                    view.update(cx, |this, cx| {
                        this.edit_bruh_settings(
                            |form| {
                                form.level = option;
                                if option != AccessLevel::Full {
                                    form.can_deliver = false;
                                }
                            },
                            cx,
                        )
                    })
                    .ok();
                })
            })
            .children(reasons.into_iter().map(hint))
            .child(
                div()
                    .min_h(px(theme::CONTROL_PX))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(small_text("Send as me", theme::rambutan_300()))
                            .child(
                                div()
                                    .debug_selector(|| "desktop-bruh-send-as-me-hint".to_string())
                                    .child(hint(SEND_AS_ME_HINT)),
                            ),
                    )
                    .child(page_switch(
                        "desktop-bruh-send-as-me",
                        "Send as me",
                        form.send_as_me,
                        locks.send_as_me(form.send_as_me),
                        cx,
                        |this, _, cx| {
                            this.edit_bruh_settings(|form| form.send_as_me = !form.send_as_me, cx)
                        },
                    )),
            )
            .child(
                div()
                    .min_h(px(theme::CONTROL_PX))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(small_text("Can deliver", theme::rambutan_300()))
                            .when(!full, |el| el.child(hint(DELIVER_NEEDS_FULL))),
                    )
                    .child(page_switch(
                        "desktop-bruh-can-deliver",
                        "Can deliver",
                        form.can_deliver,
                        !full || locks.can_deliver(form.can_deliver),
                        cx,
                        |this, _, cx| {
                            this.edit_bruh_settings(|form| form.can_deliver = !form.can_deliver, cx)
                        },
                    )),
            )
            .child(
                div()
                    .min_h(px(theme::CONTROL_PX))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(small_text(COMPUTER_SWITCH, theme::rambutan_300()))
                            .child(
                                div()
                                    .debug_selector(|| "desktop-bruh-computer-hint".to_string())
                                    .child(hint(COMPUTER_HINT)),
                            )
                            .when_some(computer_reason, |el, reason| {
                                el.child(
                                    div()
                                        .debug_selector(|| {
                                            "desktop-bruh-computer-reason".to_string()
                                        })
                                        .child(hint(reason)),
                                )
                            }),
                    )
                    .child(page_switch(
                        "desktop-bruh-computer",
                        COMPUTER_SWITCH,
                        form.computer,
                        computer_off || locks.computer(form.computer),
                        cx,
                        |this, _, cx| {
                            this.edit_bruh_settings(|form| form.computer = !form.computer, cx)
                        },
                    )),
            )
            .child(vault_grants(
                &page.vault,
                &page.agent_id,
                &form.vault,
                vault_block,
                self.client.base_url(),
                cx,
            ))
            .child(app_grants(
                &page.apps,
                &page.agent_id,
                self.apps_reason(),
                apps_need_ask,
                self.client.base_url(),
                cx,
            ));
        let face = section("Face").child(self.render_face_editor(&form.look, cx));
        div()
            .debug_selector(|| "desktop-bruh-settings-form".to_string())
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .child(who)
            .child(run)
            .child(access)
            .child(face)
            .when_some(form.invalid.clone(), |el, message| {
                el.child(alert("desktop-bruh-settings-error", message))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(page_button(
                        "desktop-bruh-save",
                        "Save",
                        WebButtonVariant::Primary,
                        !dirty || self.crew_disabled(),
                        cx,
                        |this, _, cx| this.save_bruh_settings(cx),
                    ))
                    .when_some(self.crew_reason(), |el, reason| {
                        el.child(small_text(reason, theme::rambutan_400()))
                    }),
            )
    }

    fn render_effort_dropdown(&self, form: &SettingsForm, cx: &Context<'_, Self>) -> AnyElement {
        let entity = cx.entity().downgrade();
        let toggle = entity.clone();
        let on_toggle: ToggleHandler = Rc::new(move |_, cx| {
            let _ = toggle.update(cx, |this, cx| {
                this.edit_bruh_settings(|form| form.effort_open = !form.effort_open, cx);
            });
        });
        let on_select: SelectHandler = Rc::new(move |choice, _, cx| {
            let _ = entity.update(cx, |this, cx| {
                this.edit_bruh_settings(
                    |form| {
                        form.effort = Some(choice.to_string()).filter(|choice| !choice.is_empty());
                        form.effort_open = false;
                    },
                    cx,
                );
            });
        });
        let options = std::iter::once(DropdownOption {
            value: "".into(),
            label: "Default".into(),
            description: None,
        })
        .chain(CLAUDE_EFFORTS.iter().map(|&level| DropdownOption {
            value: level.into(),
            label: level.to_string(),
            description: None,
        }))
        .collect();
        dropdown(
            EFFORT_DROPDOWN,
            "Effort",
            form.effort.as_deref().unwrap_or_default(),
            vec![DropdownGroup {
                label: None,
                mark: None,
                options,
            }],
            Listbox::open_if(form.effort_open),
            on_toggle,
            on_select,
        )
    }
}

#[cfg(test)]
mod tests;
