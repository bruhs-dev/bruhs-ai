use super::*;
use crate::model_picker::provider_mark;
use bruhs_models::agent::AgentProvider;
use std::{collections::HashSet, time::Duration};

pub(super) const LINK: Key = "settings-providers";
pub(super) const TITLE: &str = "Providers";
pub(super) mod acp;
mod picker;
mod setup;
pub use acp::{CustomRuntime, RegistryAgent, RegistryCatalog, RuntimeInventory};
use bruhs_models::agent_extensions::AcpInstance;
/// Below this page width the runtime list becomes a menu above its details.
const COLUMNS_WIDTH: f64 = 600.;
const CHECK: Key = "providers-check";
const TIMER: Key = "providers-timer";
const SAVE: Key = "providers-save";
const REFRESH: Key = "provider-health-check";
const ADVANCED: Key = "provider-health-advanced";
pub(super) const INTERVAL: Key = "provider-health-interval";
const SWITCH: Key = "provider-enabled";
const GROUP: Key = "provider-runtimes";
pub(super) const INTERVAL_LABEL: &str = "Provider health check interval (seconds)";
const CARD_RADIUS: u16 = 14;
const LIST_WIDTH: u16 = 220;
const LIST_HEIGHT: u16 = 270;
const DETAIL_HEIGHT: u16 = 89;
const ITEM_HEIGHT: u16 = 39;
const ITEM_GAP: u16 = 4;
const INSET: u16 = 8;
const DETAIL_INSET: u16 = 16;
const HEADING_LINE: u16 = 28;
const FACTS_LINE: u16 = 20;
const SWITCH_ROW: u16 = 42;
const SWITCH_LINE: u16 = 32;
const SWITCH_TEXT_LINE: u16 = 18;
const SWITCH_INSET: u16 = 15;
const SWITCH_TRAIL: u16 = 1;
const ADVANCED_ROW: u16 = 40;
const INTERVAL_ROW: u16 = 72;
const TOOLBAR: u16 = 32;
const ICON: u16 = 12;
const MARK_OPACITY: &str = "0.6";
pub(crate) const DEFAULT_INTERVAL: u32 = 300;
const LAUNCH_DELAY: Duration = Duration::from_secs(3);
pub(super) const RUNTIMES: [AgentProvider; 6] = [
    AgentProvider::Claude,
    AgentProvider::Codex,
    AgentProvider::Cursor,
    AgentProvider::Antigravity,
    AgentProvider::Grok,
    AgentProvider::OpenCode,
];

/// What a local check found for one built-in runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeState {
    Ready,
    NeedsSetup,
    SignedOut,
    Installed,
    NotInstalled,
    Disabled,
    TimedOut,
    Failed,
}

impl RuntimeState {
    fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::NeedsSetup => "Needs setup",
            Self::SignedOut => "Signed out",
            Self::Installed => "Installed",
            Self::NotInstalled => "Not installed",
            Self::Disabled => "Disabled",
            Self::TimedOut => "Check timed out",
            Self::Failed => "Check failed",
        }
    }
}

/// One runtime's result from the desktop's local checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeCheck {
    pub provider: AgentProvider,
    pub state: RuntimeState,
    pub version: Option<String>,
    pub models: Option<usize>,
}

/// Desktop access to the runtime switches that new turns, model lists and
/// sign-in checks obey, and to the same local checks as the desktop.
pub trait RuntimeHost: Send + Sync {
    /// Built-in runtimes switched off for this environment.
    fn disabled(&self) -> std::io::Result<HashSet<AgentProvider>>;
    /// Switch a built-in runtime on or off for this environment.
    fn set_enabled(&self, provider: AgentProvider, enabled: bool) -> std::io::Result<()>;
    /// Probe every built-in runtime. Runs on a worker and may block.
    fn check(&self) -> Vec<RuntimeCheck>;
    /// Read built-in and custom providers together, without probing a CLI twice.
    fn inventory(&self) -> RuntimeInventory {
        RuntimeInventory {
            builtin: self.check(),
            custom: None,
        }
    }
    /// Apply a single reviewed edit if the saved instance still matches the original.
    fn edit_instance(
        &self,
        _before: Option<&AcpInstance>,
        _after: Option<&AcpInstance>,
    ) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Whether this deployment can browse and prepare official ACP Registry releases.
    fn offers_registry(&self) -> bool {
        false
    }
    /// List compatible releases on a worker. Only called after an explicit Registry action.
    fn registry(&self, _refresh: bool) -> std::io::Result<RegistryCatalog> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Whether this host can store protected, device-only environment variables.
    fn supports_device_values(&self) -> bool {
        false
    }
    /// Commit an edit and its new device values together against the reviewed revision.
    fn edit_instance_with_values(
        &self,
        before: Option<&AcpInstance>,
        after: Option<&AcpInstance>,
        values: std::collections::BTreeMap<bruhs_models::Uuid, peel::SecretText>,
    ) -> std::io::Result<()> {
        if !values.is_empty() {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        self.edit_instance(before, after)
    }
    /// Whether this host supports explicit local setup actions in Settings.
    fn offers_setup(&self) -> bool {
        false
    }
    /// Open the built-in install guide on a worker after an explicit request.
    fn open_guide(&self, _provider: AgentProvider) -> bool {
        false
    }
    /// Resolve a trusted command for a fresh terminal without executing it.
    fn setup_command(&self, _provider: AgentProvider, _login: bool) -> Option<String> {
        None
    }
    /// Run the built-in provider's interactive login on a worker and verify it.
    fn sign_in(&self, _provider: AgentProvider) -> bool {
        false
    }
}

impl crate::chat::DesktopServices {
    /// Show Providers in Settings and keep runtime checks on a schedule.
    #[must_use]
    pub fn with_runtimes(mut self, host: impl RuntimeHost + 'static) -> Self {
        self.runtimes = Some(Arc::new(host));
        self
    }
}

pub(crate) fn normalize(seconds: u32) -> u32 {
    if seconds == 0 {
        0
    } else {
        seconds.clamp(30, 86_400)
    }
}

pub(crate) struct Checked {
    disabled: Result<HashSet<AgentProvider>, String>,
    inventory: RuntimeInventory,
}

#[derive(Clone)]
pub(crate) enum Change {
    Setup(setup::Event),
    Custom(acp::Event),
    Check,
    Tick,
    Checked(Arc<Checked>),
    Pick,
    Select(AgentProvider),
    Toggle(Option<bool>),
    Saved(AgentProvider, bool, Result<(), String>),
    Advanced,
    Draft(String),
    Commit,
}

fn change(event: Change) -> Action {
    action(Event::Runtimes(event))
}

pub(crate) struct Runtimes {
    setup: setup::State,
    custom: acp::Catalog,
    pub(crate) host: Option<Arc<dyn RuntimeHost>>,
    pub(crate) disabled: HashSet<AgentProvider>,
    pub(crate) interval: u32,
    checks: Vec<RuntimeCheck>,
    checked: bool,
    checking: bool,
    saving: bool,
    read_error: Option<String>,
    write_error: Option<String>,
    selected: AgentProvider,
    picking: bool,
    advanced: bool,
    draft: String,
}

impl Default for Runtimes {
    fn default() -> Self {
        Self {
            host: None,
            setup: Default::default(),
            custom: Default::default(),
            disabled: HashSet::new(),
            interval: DEFAULT_INTERVAL,
            checks: Vec::new(),
            checked: false,
            checking: false,
            saving: false,
            read_error: None,
            write_error: None,
            selected: AgentProvider::Claude,
            picking: false,
            advanced: false,
            draft: DEFAULT_INTERVAL.to_string(),
        }
    }
}

pub(super) fn select_key(provider: AgentProvider) -> Key {
    match provider {
        AgentProvider::Claude => "provider-select-claude",
        AgentProvider::Codex => "provider-select-codex",
        AgentProvider::Cursor => "provider-select-cursor",
        AgentProvider::Antigravity => "provider-select-antigravity",
        AgentProvider::Grok => "provider-select-grok",
        AgentProvider::OpenCode => "provider-select-opencode",
        AgentProvider::Acp => "provider-select-acp",
    }
}

impl Runtimes {
    pub(in crate::dock) fn welcome_summary(&self) -> String {
        if !self.checked || self.read_error.is_some() {
            return "Check installed coding agents and available updates.".into();
        }
        let installed = self
            .checks
            .iter()
            .filter_map(|entry| {
                let version = entry.version.as_deref()?.trim();
                (!version.is_empty()).then(|| format!("{} {version}", entry.provider.label()))
            })
            .collect::<Vec<_>>();
        if installed.is_empty() {
            "Choose a coding agent for this machine.".into()
        } else {
            installed.join(", ")
        }
    }
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(super) fn expand(&mut self) {
        self.advanced = true;
    }

    pub(crate) fn set_interval(&mut self, seconds: u32) {
        self.interval = normalize(seconds);
        self.draft = self.interval.to_string();
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn seed(&mut self, host: Arc<dyn RuntimeHost>) {
        self.disabled = host.disabled().unwrap_or_default();
        self.checks = host.check();
        self.checked = true;
        self.host = Some(host);
    }

    pub(crate) fn enabled(&self, provider: AgentProvider) -> bool {
        !self.disabled.contains(&provider)
    }

    pub(crate) fn ready(&self, provider: AgentProvider) -> bool {
        self.state(provider) == Some(RuntimeState::Ready)
    }

    fn state(&self, provider: AgentProvider) -> Option<RuntimeState> {
        if !self.enabled(provider) {
            return Some(RuntimeState::Disabled);
        }
        self.checks
            .iter()
            .find(|row| row.provider == provider && row.state != RuntimeState::Disabled)
            .map(|row| row.state)
    }

    pub(super) fn check(&mut self, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if self.checking
            || self.saving
            || self.custom.saving.is_some()
            || self.setup.busy(self.selected)
        {
            return;
        }
        self.checking = true;
        cx.latest(CHECK, move || {
            let disabled = host.disabled().map_err(|error| error.to_string());
            change(Change::Checked(Arc::new(Checked {
                disabled,
                inventory: host.inventory(),
            })))
        });
    }

    pub(crate) fn arm(&self, cx: &mut Context<Action>) {
        cx.cancel(TIMER);
        if self.host.is_some() && self.interval > 0 {
            cx.after(
                TIMER,
                Duration::from_secs(u64::from(self.interval)),
                change(Change::Tick),
            );
        }
    }

    fn facts(&self, provider: AgentProvider) -> Vec<(String, Option<Rgb>)> {
        let dark = appearance::theme().dark;
        let mut facts = Vec::new();
        let state = self
            .state(provider)
            .or_else(|| (!self.checking && self.checked).then_some(RuntimeState::Failed));
        if let Some(state) = state {
            let tone = match state {
                RuntimeState::Failed => Some(if dark {
                    bruhs_ui::tokens::LYCHEE_300_DARK
                } else {
                    0xa3261f
                }),
                RuntimeState::TimedOut | RuntimeState::SignedOut => Some(if dark {
                    bruhs_ui::tokens::DURIAN_300_DARK
                } else {
                    0x7f5707
                }),
                _ => None,
            };
            facts.push((state.label().to_owned(), tone.map(Rgb::from_hex)));
        } else if !self.checked && !self.checking {
            facts.push(("Not checked".to_owned(), None));
        }
        let row = self.checks.iter().find(|row| row.provider == provider);
        if let Some(version) = row.and_then(|row| row.version.as_deref()) {
            facts.push((format!("Version {version}"), None));
        }
        if let Some(count) = row
            .filter(|_| self.enabled(provider))
            .and_then(|row| row.models)
        {
            let noun = if count == 1 { "model" } else { "models" };
            facts.push((format!("{count} {noun}"), None));
        }
        facts
    }

    pub(super) fn view(&self, width: f64, terminal: bool, custom_editable: bool) -> View<Action> {
        let theme = appearance::theme();
        let palette = appearance::prose().palette;
        let controls = appearance::controls();
        let surface = theme.window;
        let ink = |step: usize| Rgb::from_hex(palette.text[step]);
        let title = if self.checking {
            "Checking…"
        } else {
            "Refresh"
        };
        let refresh = controls
            .small_button_with_icon(
                REFRESH,
                title,
                (appearance::icon(icons::REFRESH, "").bytes, 14),
                change(Change::Check),
                bruhs_ui::controls::ButtonStyle::Outline,
                surface,
            )
            .enabled(!self.checking && !self.saving);
        let scope = label("providers-scope", "This environment").control_style(ControlStyle {
            text: TextStyle {
                size: 14,
                foreground: Some(ink(0)),
                ..theme.body
            },
            ..Default::default()
        });
        let compact = cfg!(target_os = "macos") && width < COLUMNS_WIDTH;
        let scope = column([spacer().height(8), scope]).gap(0).padding_xy(9, 0);
        let mut actions = vec![refresh];
        if custom_editable {
            self.custom.add_button(&mut actions, self);
        }
        let toolbar = if compact {
            actions.push(spacer());
            column([
                scope.height(TOOLBAR),
                row(actions).gap(8).height(TOOLBAR - 4),
            ])
            .gap(8)
            .height(2 * TOOLBAR + 4)
        } else {
            actions.insert(0, scope);
            row(actions).center_items().gap(8).height(TOOLBAR)
        };
        let fill = Rgb::from_hex(palette.surface[1]);
        let white = if theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let ring = bruhs_ui::controls::overlay(fill, white, 5);
        let rule = bruhs_ui::controls::overlay(fill, Rgb::from_hex(palette.surface[2]), 70);
        let items = RUNTIMES.map(|provider| {
            let name = provider.label();
            let selected = provider == self.selected;
            let spoken = match self.state(provider) {
                Some(state) => format!("{name}, {}", state.label()),
                None => name.to_owned(),
            };
            let item = button(select_key(provider), name, change(Change::Select(provider)))
                .height(ITEM_HEIGHT)
                .focus_group(GROUP)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 14,
                        foreground: Some(ink(0)),
                        ..appearance::small_action()
                    },
                    leading: true,
                    svg: Some(muted_mark(provider, ink(0))),
                    preserve_svg_color: true,
                    svg_size: Some(ICON),
                    svg_spacing: 10,
                    text_padding: Some((9, 0)),
                    accessibility_label: Some(spoken),
                    ..Default::default()
                });
            if selected {
                item.background(theme.selection).corner_radius(8)
            } else {
                item
            }
        });
        let provider = self.selected;
        let enabled = self.enabled(provider);
        let heading = label("provider-title", provider.label())
            .height(HEADING_LINE)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    size: 18,
                    foreground: Some(ink(0)),
                    ..theme.body
                },
                ..Default::default()
            });
        let facts = self.facts(provider);
        let mut detail = if compact {
            vec![spacer().height(DETAIL_INSET + 6)]
        } else {
            vec![spacer().height(DETAIL_INSET + 3), heading]
        };
        if !facts.is_empty() {
            let small = TextStyle {
                size: 14,
                foreground: Some(ink(3)),
                ..theme.body
            };
            detail.push(spacer().height(4));
            detail.push(
                row(facts.into_iter().zip(FACT_KEYS).map(|((text, tone), key)| {
                    let width = u16::try_from(text.chars().count())
                        .unwrap_or(u16::MAX / 9)
                        .saturating_mul(9)
                        .saturating_add(8);
                    label(key, text)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                foreground: tone.or(small.foreground),
                                ..small
                            },
                            ..Default::default()
                        })
                        .width(width)
                }))
                .gap(12)
                .height(FACTS_LINE),
            );
        }
        let switch = Rows::new([Item::new(0, "Enabled")
            .switch(enabled)
            .check_label(format!("Enable {}", provider.label()))])
        .expect("one switch row")
        .with_cells(SWITCH_LINE, |item, theme| {
            let name = label("provider-enabled-label", item.label.as_ref())
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 14,
                        foreground: theme.heading.foreground,
                        ..theme.body
                    },
                    line_height: Some(f64::from(SWITCH_TEXT_LINE)),
                    ..Default::default()
                })
                .height(SWITCH_TEXT_LINE);
            row([spacer().width(SWITCH_INSET), name])
                .gap(0)
                .center_items()
        })
        .with_plain_checks();
        detail.push(spacer().exact_height(if compact { 11.5 } else { 13.5 }));
        let switch_height = if compact { SWITCH_ROW - 3 } else { SWITCH_ROW };
        detail.push(
            row([
                list_box(SWITCH, "Enabled", switch, |_| change(Change::Toggle(None)))
                    .on_check(|_, on| change(Change::Toggle(Some(on))))
                    .without_default_selection()
                    .background(fill),
                spacer().width(SWITCH_TRAIL),
            ])
            .gap(0)
            .exact_height(f64::from(switch_height) + 0.5),
        );
        self.setup_controls(&mut detail, width, terminal);
        detail.push(spacer());
        let detail = column(detail).gap(0).padding_xy(DETAIL_INSET - 2, 0);
        let name = if self.advanced {
            "Hide advanced provider settings"
        } else {
            "Show advanced provider settings"
        };
        let advanced = parts::caret_button(
            (ADVANCED, "Advanced"),
            (self.advanced, name),
            parts::ROW_INSET,
            change(Change::Advanced),
            &parts::style(),
        )
        .height(ADVANCED_ROW);
        let (body, body_height) = if compact {
            self.compact_body(items, detail, (fill, rule))
        } else {
            let list = column(items)
                .gap(ITEM_GAP)
                .padding(INSET)
                .width(LIST_WIDTH - 1);
            let divider = spacer().width(1).background(rule);
            (row([list, divider, detail]).gap(0), LIST_HEIGHT)
        };
        let mut card = vec![
            body.height(body_height),
            spacer().height(1).background(rule),
            advanced,
        ];
        let mut height = body_height + 1 + ADVANCED_ROW;
        if self.advanced {
            let field = input(INTERVAL, INTERVAL_LABEL, &self.draft, |text| {
                change(Change::Draft(text))
            })
            .on_submit(change(Change::Commit))
            .on_blur(change(Change::Commit))
            .height(32)
            .width(96)
            .control_style(ControlStyle {
                text_padding: Some((appearance::FIELD_TEXT_INSET, 8)),
                ..appearance::field_style(false, Some(fill))
            });
            let narrow = width < 520.;
            let hint = label(
                "provider-health-interval-hint",
                "Enter 30 to 86400 seconds between checks. Set 0 to turn off scheduled checks.",
            )
            .control_style(ControlStyle {
                wrap_label: true,
                text: TextStyle {
                    size: 12,
                    foreground: Some(ink(3)),
                    ..theme.body
                },
                ..Default::default()
            })
            .height(if narrow { 48 } else { 32 });
            let text = column([
                label("provider-health-interval-label", INTERVAL_LABEL)
                    .height(20)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(ink(0)),
                            ..theme.body
                        },
                        ..Default::default()
                    }),
                hint,
            ])
            .gap(2);
            card.push(spacer().height(1).background(rule));
            card.push(
                row([text, column([spacer().height(4), field]).gap(0).width(96)])
                    .gap(12)
                    .padding_xy(16, 8)
                    .height(INTERVAL_ROW + if narrow { 16 } else { 0 }),
            );
            height += 1 + INTERVAL_ROW + if narrow { 16 } else { 0 };
        }
        let card = column([column(card)
            .gap(0)
            .background(fill)
            .corner_radius(CARD_RADIUS - 1)])
        .gap(0)
        .padding(1)
        .background(ring)
        .corner_radius(CARD_RADIUS)
        .height(height + 2);
        let mut page = vec![toolbar];
        if let Some(error) = self
            .write_error
            .as_deref()
            .or(self.read_error.as_deref())
            .or(self.setup.notice)
        {
            let dark = theme.dark;
            page.push(
                label("provider-error", error)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        text: TextStyle {
                            size: 13,
                            foreground: Some(Rgb::from_hex(if dark {
                                bruhs_ui::tokens::LYCHEE_300_DARK
                            } else {
                                0xa3261f
                            })),
                            ..theme.body
                        },
                        ..Default::default()
                    })
                    .height(36),
            );
        }
        page.push(card);
        self.custom
            .append(&mut page, custom_editable && self.read_error.is_none());
        page.push(spacer());
        column(page).gap(8)
    }
}

const FACT_KEYS: [Key; 3] = ["provider-state", "provider-version", "provider-models"];

fn muted_mark(provider: AgentProvider, ink: Rgb) -> &'static [u8] {
    use std::cell::RefCell;
    thread_local! {
        static MARKS: RefCell<Vec<(AgentProvider, Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    MARKS.with_borrow_mut(|cache| {
        if let Some(&(_, _, bytes)) = cache
            .iter()
            .find(|(mark, color, _)| *mark == provider && *color == ink)
        {
            return bytes;
        }
        let bytes: &'static [u8] = Box::leak(
            tint(provider_mark(provider).bytes, ink)
                .into_bytes()
                .into_boxed_slice(),
        );
        cache.push((provider, ink, bytes));
        bytes
    })
}

fn tint(svg: &[u8], ink: Rgb) -> String {
    let Rgb(r, g, b) = ink;
    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    let source = String::from_utf8_lossy(svg);
    let mut out = String::with_capacity(source.len() + 32);
    let mut rest = source.as_ref();
    while let Some(at) = rest.find("fill=\"") {
        let (head, tail) = rest.split_at(at + 6);
        out.push_str(head);
        let end = tail.find('"').unwrap_or(tail.len());
        let value = &tail[..end];
        out.push_str(if value == "none" { value } else { &hex });
        rest = &tail[end..];
    }
    out.push_str(rest);
    out.replacen("<g ", &format!("<g opacity=\"{MARK_OPACITY}\" "), 1)
}

impl Sidebar {
    pub(super) fn open_providers(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings {
            providers: true,
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        self.dock.roles.reopen();
        self.dock.runtimes.setup.leave();
        self.dock.runtimes.picking = false;
        self.dock.runtimes.check(cx);
        cx.focus(LINK);
    }

    pub(crate) fn open_runtime_settings(&mut self, cx: &mut Context<Action>) {
        self.open_providers("setup-configure", cx);
    }

    pub(crate) fn start_runtime_checks(&mut self, cx: &mut Context<Action>) {
        if self.dock.runtimes.host.is_some() && self.dock.runtimes.interval > 0 {
            cx.after(TIMER, LAUNCH_DELAY, change(Change::Tick));
        }
    }

    fn recheck_account(&mut self, provider: AgentProvider, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if let Some(account) = live.account.as_mut() {
            account.forget(provider);
        }
        if AgentProvider::for_model(&self.threads[&self.current].model.id) == provider {
            self.setup_event(
                crate::chat::SetupEvent::Start(crate::chat::AccountOperation::Recheck),
                cx,
            );
        }
    }

    pub(crate) fn runtime_event(&mut self, event: Change, cx: &mut Context<Action>) {
        let runtimes = &mut self.dock.runtimes;
        let Some(host) = runtimes.host.clone() else {
            return;
        };
        match event {
            Change::Custom(event) => self.custom_provider(event, cx),
            Change::Setup(event) => self.provider_setup(event, cx),
            Change::Check => runtimes.check(cx),
            Change::Tick => {
                runtimes.check(cx);
                runtimes.arm(cx);
            }
            Change::Checked(result) => {
                if !runtimes.checking {
                    return;
                }
                runtimes.checking = false;
                runtimes.checked = true;
                runtimes.checks.clone_from(&result.inventory.builtin);
                runtimes.custom.update(&result.inventory.custom);
                match &result.disabled {
                    Ok(disabled) => {
                        let changed: Vec<_> = runtimes
                            .disabled
                            .symmetric_difference(disabled)
                            .copied()
                            .collect();
                        runtimes.disabled.clone_from(disabled);
                        runtimes.read_error = None;
                        if matches!(
                            runtimes.state(runtimes.selected),
                            Some(RuntimeState::Ready | RuntimeState::Disabled)
                        ) {
                            runtimes.setup.leave();
                        }
                        for provider in changed {
                            self.recheck_account(provider, cx);
                        }
                    }
                    Err(error) => {
                        runtimes.read_error =
                            Some(format!("Could not read provider settings: {error}"));
                    }
                }
            }
            Change::Pick => {
                runtimes.picking = !runtimes.picking;
                if runtimes.picking {
                    runtimes.focus_selected(cx);
                } else {
                    cx.focus(picker::KEY);
                }
            }
            Change::Select(provider) => {
                if std::mem::take(&mut runtimes.picking) {
                    cx.focus(picker::KEY);
                }
                if RUNTIMES.contains(&provider) && runtimes.selected != provider {
                    runtimes.setup.leave();
                    runtimes.selected = provider;
                }
            }
            Change::Toggle(desired) => {
                let provider = runtimes.selected;
                let enabled = runtimes.enabled(provider);
                let next = desired.unwrap_or(!enabled);
                if runtimes.saving || runtimes.setup.busy(provider) || next == enabled {
                    return;
                }
                runtimes.saving = true;
                runtimes.checking = false;
                cx.cancel(CHECK);
                cx.latest(SAVE, move || {
                    let result = host
                        .set_enabled(provider, next)
                        .map_err(|error| format!("Could not change provider settings: {error}"));
                    change(Change::Saved(provider, next, result))
                });
            }
            Change::Saved(provider, enabled, result) => {
                if !runtimes.saving {
                    return;
                }
                runtimes.saving = false;
                match result {
                    Ok(()) => {
                        if enabled {
                            runtimes.disabled.remove(&provider);
                        } else {
                            runtimes.disabled.insert(provider);
                        }
                        runtimes.write_error = None;
                    }
                    Err(error) => runtimes.write_error = Some(error),
                }
                runtimes.check(cx);
                self.recheck_account(provider, cx);
            }
            Change::Advanced => runtimes.advanced = !runtimes.advanced,
            Change::Draft(text) => runtimes.draft = text,
            Change::Commit => {
                let next = runtimes
                    .draft
                    .trim()
                    .parse::<u32>()
                    .map_or(runtimes.interval, normalize);
                runtimes.draft = next.to_string();
                if next != runtimes.interval {
                    runtimes.interval = next;
                    runtimes.arm(cx);
                    self.schedule_checkpoint(cx, false);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "providers_tests.rs"]
mod tests;
