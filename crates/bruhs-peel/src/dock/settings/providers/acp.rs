mod dialog;
mod environment;
mod registry;
pub use registry::{RegistryAgent, RegistryCatalog};
type Parts = (Vec<View<Action>>, Vec<View<Action>>);
mod modes;
use super::*;
use bruhs_ui::controls::ButtonStyle;

fn hint(key: Key, message: &str) -> View<Action> {
    label(key, message).height(46).control_style(ControlStyle {
        wrap_label: true,
        text: TextStyle {
            foreground: Some(Rgb::from_hex(appearance::prose().palette.text[1])),
            ..appearance::theme().body
        },
        ..Default::default()
    })
}

/// The settings and most recent local check for one configured ACP instance.
#[derive(Clone)]
pub struct CustomRuntime {
    pub instance: AcpInstance,
    pub status: Option<RuntimeState>,
}

/// One provider probe. A host without an instance editor omits custom runtimes.
#[derive(Default)]
pub struct RuntimeInventory {
    pub builtin: Vec<RuntimeCheck>,
    pub custom: Option<Result<Vec<CustomRuntime>, &'static str>>,
}

const ADD: Key = "acp-add-provider";
const LIST: Key = "acp-providers";
const COMMAND: Key = "acp-command";
const ERROR: Key = "acp-error";
const DETAIL_ROW: u16 = 70;

#[derive(Default)]
pub(super) struct Catalog {
    entries: Vec<(u64, CustomRuntime)>,
    available: bool,
    error: Option<&'static str>,
    serial: u64,
    pub(super) saving: Option<u64>,
}

fn action(event: Event) -> Action {
    change(Change::Custom(event))
}

#[derive(Clone)]
pub(crate) enum Event {
    New,
    Registry(registry::Choice),
    Source(bool),
    Edit(u64),
    Toggle(u64, bool),
    Command(String),
    Args(String),
    Variable(environment::Edit),
    Mapping(modes::Mapping),
    Name(String),
    Id(String),
    Color(String),
    Models(String),
    Next,
    Back,
    Cancel,
    Remove,
    Submit(u64, bool),
    Done(u64, Result<(), &'static str>),
}

fn small(key: Key, text: &str, event: Event, style: ButtonStyle) -> View<Action> {
    appearance::controls().small_button(
        key,
        text,
        None,
        action(event),
        style,
        appearance::theme().window,
    )
}

impl Catalog {
    fn ticket(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
    pub(super) fn update(&mut self, result: &Option<Result<Vec<CustomRuntime>, &'static str>>) {
        self.available = matches!(result, Some(Ok(_)));
        self.error = result.as_ref().and_then(|r| r.as_ref().err().copied());
        let old = std::mem::take(&mut self.entries);
        if let Some(Ok(rows)) = result {
            for row in rows {
                let key = old
                    .iter()
                    .find(|(_, r)| {
                        r.instance == row.instance
                            && r.instance.environment.as_slice()
                                == row.instance.environment.as_slice()
                    })
                    .map_or_else(|| self.ticket(), |(id, _)| *id);
                self.entries.push((key, row.clone()));
            }
        }
    }
    pub(super) fn add_button(&self, actions: &mut Vec<View<Action>>, r: &Runtimes) {
        if self.error.is_none() && r.read_error.is_none() {
            actions.push(
                small(ADD, "Add provider", Event::New, ButtonStyle::Outline)
                    .enabled(self.available && !r.saving && self.saving.is_none()),
            );
        }
    }
    pub(super) fn append(&self, page: &mut Vec<View<Action>>, editable: bool) {
        if let Some(message) = self.error {
            page.push(
                label("acp-catalog-error", message)
                    .height(40)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        if self.entries.is_empty() {
            return;
        }
        if !editable {
            page.push(label("acp-readonly", "Custom providers are read-only.").height(30));
            return;
        }
        let rows = Rows::new(self.entries.iter().map(|(key, row)| {
            let config = &row.instance;
            let state = row.status.map_or("Not checked", RuntimeState::label);
            Item::new(*key, config.name.as_str())
                .detail(format!("{}  ·  {state}", config.id))
                .switch(config.enabled)
                .check_label(format!("Enable {} ({})", config.name, config.id))
        }))
        .expect("distinct provider row keys");
        page.push(label("acp-heading", "Custom providers").height(26));
        let height = u16::try_from(self.entries.len().min(5)).unwrap_or(5) * DETAIL_ROW;
        page.push(
            list_box(
                LIST,
                "Custom providers. Open a provider to edit it.",
                rows,
                |key| action(Event::Edit(key)),
            )
            .on_check(|key, on| action(Event::Toggle(key, on)))
            .without_default_selection()
            .height(height),
        );
    }
}

#[derive(PartialEq, Eq)]
enum Step {
    Command,
    Details,
    Remove,
}
pub(in crate::dock::settings) struct Editor {
    session: u64,
    other: Option<Box<Self>>,
    original: Option<AcpInstance>,
    step: Step,
    draft: AcpInstance,
    registry_enabled: bool,
    picker: Option<Box<registry::Picker>>,
    manual: Option<Box<Editor>>,
    device_values: bool,
    variables: environment::Variables,
    show_modes: bool,
    args: String,
    models: String,
    color: String,
    error: Option<String>,
    busy: bool,
}

impl Editor {
    fn new(session: u64, original: Option<AcpInstance>, device_values: bool) -> Self {
        let draft = original.clone().unwrap_or_else(|| AcpInstance {
            driver: None,
            id: String::new(),
            name: String::new(),
            registry: None,
            accent_color: None,
            command: String::new(),
            args: vec![],
            environment: Default::default(),
            models: vec![],
            modes: Default::default(),
            mode_config_id: None,
            model_config_id: None,
            enabled: true,
        });
        Self {
            session,
            other: None,
            original,
            step: Step::Command,
            registry_enabled: false,
            picker: None,
            manual: None,
            device_values,
            variables: Default::default(),
            show_modes: false,
            args: draft.args.join("\n"),
            models: draft.models.join("\n"),
            color: draft.accent_color.clone().unwrap_or_default(),
            draft,
            error: None,
            busy: false,
        }
    }
    pub(in crate::dock::settings) fn back(&self) -> Action {
        action(
            if self.step == Step::Command
                && !self.variables.editing()
                && self.manual.is_none()
                && self.picker.is_none()
            {
                Event::Cancel
            } else {
                Event::Back
            },
        )
    }
    fn kiro(&self) -> bool {
        self.draft.driver == Some(bruhs_models::agent_extensions::AcpDriver::Kiro)
    }

    fn source(&mut self, kiro: bool, session: u64) {
        if self.kiro() == kiro || self.original.is_some() {
            return;
        }
        let mut other = self.other.take().unwrap_or_else(|| {
            let mut initial = Self::new(
                session,
                Some(AcpInstance::kiro("kiro".into(), "Kiro".into(), "")),
                self.device_values,
            );
            initial.original = None;
            Box::new(initial)
        });
        std::mem::swap(self, &mut other);
        self.session = session;
        self.registry_enabled = other.registry_enabled;
        self.other = Some(other);
    }

    fn suggested_id(&self) -> String {
        let id = registry::suggested(
            self.draft
                .registry
                .as_ref()
                .map_or(&self.draft.name, |o| &o.agent_id),
        );
        if !self.kiro() {
            id
        } else if id == "kiro" || id.is_empty() {
            "kiro".to_owned()
        } else {
            format!("kiro_{id}")
        }
    }
    fn details(&mut self) -> Result<(), String> {
        if self.kiro() && self.draft.command.trim().is_empty() {
            self.draft.command = "kiro-cli".into();
        }
        if let Some(origin) = &mut self.draft.registry {
            Self::normalize_origin(origin)?;
        }
        let path = self.draft.command.trim();
        if path.is_empty() || path.starts_with('-') || path.chars().any(char::is_control) {
            return Err("Enter an executable name or path.".into());
        }
        if self.draft.name.trim().is_empty() {
            self.draft.name = std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path)
                .to_owned();
        }
        if self.original.is_none() && self.draft.id.is_empty() {
            self.draft.id = self.suggested_id();
        }
        self.step = Step::Details;
        Ok(())
    }
    fn value(&self) -> Result<AcpInstance, String> {
        let mut next = self.draft.clone();
        next.name = next.name.trim().to_owned();
        next.id = next.id.trim().to_owned();
        if self.original.is_none() && next.id.is_empty() {
            next.id = self.suggested_id();
        }
        if next.registry.is_none() {
            next.command = next.command.trim().to_owned();
        }
        next.accent_color = (!self.color.trim().is_empty()).then(|| self.color.trim().to_owned());
        if self.args != next.args.join("\n") {
            next.args = self.args.lines().map(String::from).collect();
        }
        if self.models != next.models.join("\n") {
            next.models = self.models.lines().map(|s| s.trim().to_owned()).collect();
        }
        if next.models.iter().any(String::is_empty) {
            return Err("Enter a model ID or remove its row.".into());
        }
        if self
            .original
            .as_ref()
            .is_some_and(|old| old.command != next.command)
        {
            next.registry = None;
        }
        if !self.kiro() {
            modes::normalize(&mut next);
        }
        next.validate()?;
        Ok(next)
    }
    fn field(
        &self,
        key: Key,
        name: &str,
        text: &str,
        edit: fn(String) -> Action,
        inline: bool,
    ) -> View<Action> {
        let multiline = matches!(key, "acp-args" | "acp-models");
        let area = if multiline {
            peel::editor(key, name, self.session, text, edit).height(84)
        } else {
            input(key, name, text, edit).height(34)
        };
        let area = area.control_style(ControlStyle {
            accessibility_label: Some(name.to_owned()),
            ..appearance::field_style(multiline, Some(appearance::floating()))
        });
        let title = label(
            match key {
                COMMAND => "acp-command-label",
                "acp-args" => "acp-args-label",
                "acp-name" => "acp-name-label",
                "acp-color" => "acp-color-label",
                "acp-id" => "acp-id-label",
                "acp-registry-executable" => "acp-registry-executable-label",
                "acp-registry-auth-method" => "acp-registry-auth-label",
                "acp-variable-name" => "acp-variable-name-label",
                "acp-variable-value" => "acp-variable-value-label",
                "acp-default" => "acp-default-label",
                "acp-plan" => "acp-plan-label",
                "acp-accept-edits" => "acp-accept-edits-label",
                "acp-bypass" => "acp-bypass-label",
                "acp-mode-option" => "acp-mode-option-label",
                "acp-model-option" => "acp-model-option-label",
                _ => "acp-models-label",
            },
            name,
        )
        .height(20);
        if inline {
            row([title, area.width(270)])
                .gap(16)
                .center_items()
                .height(if multiline { 84 } else { 34 })
        } else {
            column([title, area])
                .gap(4)
                .height(if multiline { 108 } else { 58 })
        }
    }
    fn parts(&self, width: f64) -> Parts {
        let inline = width >= 620.;
        if self.busy {
            return (
                vec![label("acp-write", "Saving provider settings…").height(32)],
                vec![],
            );
        }
        if let Some(p) = &self.picker {
            return p.body(inline);
        }
        if self.step == Step::Details {
            if let Some(form) = self.variable_form(inline) {
                return form;
            }
        }
        let mut items = Vec::new();
        let mut buttons = vec![
            small("acp-cancel", "Cancel", Event::Cancel, ButtonStyle::Ghost).enabled(!self.busy),
        ];
        if self.step != Step::Command {
            buttons.push(
                small("acp-back", "Back", Event::Back, ButtonStyle::Outline).enabled(!self.busy),
            );
        }
        match self.step {
            Step::Command => {
                if self.original.is_none()
                    && self.draft.registry.is_none()
                    && !self.variables.editing()
                {
                    let choice = |key, title, kiro: bool| {
                        small(
                            key,
                            title,
                            Event::Source(kiro),
                            if self.kiro() == kiro {
                                ButtonStyle::Soft
                            } else {
                                ButtonStyle::Ghost
                            },
                        )
                        .radio_group("acp-sources", self.kiro() == kiro)
                    };
                    let mut choices = vec![
                        choice("acp-source-command", "Local ACP command", false),
                        choice("acp-source-kiro", "Kiro", true),
                    ];
                    if self.registry_enabled {
                        choices.push(self.registry_button());
                    }
                    items.push(label("acp-source-title", "Provider").height(22));
                    items.push(hint("acp-source-desc",if self.registry_enabled{"Add a local ACP command, choose Kiro, or browse available providers."}else{"Add a local ACP command or choose Kiro."}).height(if inline{22}else{38}));
                    items.push(row(choices).height(32).gap(8));
                }
                if let Some(origin) = &self.draft.registry {
                    self.registry_fields(&mut items, origin, inline);
                    if self.manual.is_some() && !self.variables.editing() {
                        buttons.push(small(
                            "acp-back-registry",
                            "Back to registry",
                            Event::Back,
                            ButtonStyle::Ghost,
                        ));
                    }
                } else {
                    items.push(self.field(
                        COMMAND,
                        if self.kiro() {
                            "Kiro CLI executable"
                        } else {
                            "Executable"
                        },
                        &self.draft.command,
                        |v| action(Event::Command(v)),
                        inline,
                    ));
                }
                if self.draft.driver.is_none() {
                    items.push(self.field(
                        "acp-args",
                        "Arguments, one per line",
                        &self.args,
                        |v| action(Event::Args(v)),
                        inline,
                    ));
                }
                if let Some((form, actions)) = self.variable_form(inline) {
                    items.extend(form);
                    return (items, actions);
                }
                if !self.kiro() || self.original.is_some() {
                    self.environment(&mut items);
                }
                items.push(hint(
                    "acp-trust",
                    "Only use a program you trust. Enabled providers can run during status checks.",
                ));
                buttons.push(small("acp-next", "Next", Event::Next, ButtonStyle::Primary));
            }
            Step::Details => {
                items.push(self.field(
                    "acp-name",
                    "Display name",
                    &self.draft.name,
                    |v| action(Event::Name(v)),
                    inline,
                ));
                if self.original.is_none() {
                    items.push(self.field(
                        "acp-id",
                        "Provider ID",
                        &self.draft.id,
                        |v| action(Event::Id(v)),
                        inline,
                    ));
                } else {
                    items.push(
                        label("acp-identity", format!("Provider ID  {}", self.draft.id)).height(24),
                    );
                }
                if !self.kiro() || self.original.is_some() {
                    items.push(self.field(
                        "acp-models",
                        "Model IDs, one per line",
                        &self.models,
                        |v| action(Event::Models(v)),
                        inline,
                    ));
                }
                items.push(self.field(
                    "acp-color",
                    "Accent color (optional #RRGGBB)",
                    &self.color,
                    |v| action(Event::Color(v)),
                    inline,
                ));
                if !self.kiro() {
                    self.selectors(&mut items, inline);
                } else if self.original.is_none() {
                    self.environment(&mut items);
                }
                if self.original.is_some() {
                    buttons.push(
                        small("acp-remove", "Remove…", Event::Remove, ButtonStyle::Ghost)
                            .enabled(!self.busy),
                    );
                }
                buttons.push(
                    small(
                        "acp-save",
                        if self.original.is_none() {
                            "Add instance"
                        } else {
                            "Save"
                        },
                        Event::Submit(self.session, false),
                        ButtonStyle::Primary,
                    )
                    .enabled(!self.busy),
                );
            }
            Step::Remove => {
                items.push(
                    label(
                        "acp-confirm",
                        format!(
                            "Remove {} ({}) from this environment?",
                            self.draft.name, self.draft.id
                        ),
                    )
                    .height(58)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
                );
                buttons.push(
                    small(
                        "acp-confirm-remove",
                        "Remove",
                        Event::Submit(self.session, true),
                        ButtonStyle::Outline,
                    )
                    .enabled(!self.busy),
                );
            }
        }
        (items, buttons)
    }
}

impl Sidebar {
    pub(in crate::dock::settings) fn may_edit_custom_providers(&self) -> bool {
        !self
            .live
            .as_ref()
            .is_some_and(|live| live.read_only_store())
            && (!self.dock.library.available() || self.dock.library.writable)
    }
    pub(super) fn custom_provider(&mut self, event: Event, cx: &mut Context<Action>) {
        let editable = self.may_edit_custom_providers();
        let visible = matches!(self.dock.overlay, Overlay::Settings(_))
            && self.dock.settings.providers
            && self.dock.roles.choosing.is_none();
        let editor = &mut self.dock.settings.custom_provider;
        let r = &mut self.dock.runtimes;
        let Some(host) = r.host.clone() else { return };
        let catalog = &mut r.custom;
        if let Event::Done(session, result) = event {
            if catalog.saving != Some(session) {
                return;
            }
            catalog.saving = None;
            let current = editor.as_mut().filter(|e| e.session == session && e.busy);
            if let Err(message) = result {
                if let Some(e) = current {
                    e.busy = false;
                    e.error = Some(message.into());
                } else {
                    catalog.error = Some(message);
                }
                if visible {
                    cx.announce(message);
                }
                return;
            }
            let edited = current.is_some();
            if edited {
                *editor = None;
            }
            if visible && (edited || editor.is_none()) {
                cx.announce("Provider settings saved.");
                cx.focus(ADD);
            }
            r.check(cx);
            self.recheck_account(AgentProvider::Acp, cx);
            return;
        }
        if !visible || catalog.saving.is_some() {
            return;
        }
        let vault = self.dock.vault.host.clone();
        if (!catalog.available || r.read_error.is_some() || !editable)
            && !matches!(event, Event::Cancel | Event::Back)
        {
            if let Some(e) = editor {
                e.error = Some(
                    "Provider settings are unavailable. Reopen the editor after refreshing.".into(),
                );
            }
            return;
        }
        let mut staged = environment::Staged::default();
        let (ticket, before, after) = if let Some(e) = editor {
            if e.busy {
                return;
            }
            if let Event::Registry(choice) = event {
                e.registry(choice, catalog, host, cx);
                return;
            }
            if matches!(event, Event::Back)
                && !e.variables.editing()
                && (e.picker.is_some() || e.step == Step::Command && e.manual.is_some())
            {
                e.error = None;
                e.registry_back(catalog, cx);
                return;
            }
            if e.picker.is_some() && !matches!(event, Event::Cancel) {
                return;
            }
            if let Event::Variable(edit) = event {
                e.variable(edit, catalog, host.supports_device_values(), vault, cx);
                return;
            }
            if e.variables.editing()
                && !matches!(event, Event::Cancel | Event::Command(_) | Event::Args(_))
            {
                if matches!(event, Event::Back) {
                    e.variables.close(false, cx);
                }
                return;
            }
            e.error = None;
            let mut write = None;
            match event {
                Event::Source(kiro)
                    if e.step == Step::Command
                        && e.original.is_none()
                        && e.draft.registry.is_none() =>
                {
                    e.source(kiro, catalog.ticket());
                    cx.focus(e.command_focus());
                }
                Event::Command(v) if e.step == Step::Command && e.draft.registry.is_none() => {
                    e.draft.command = v
                }
                Event::Args(v) if e.step == Step::Command && e.draft.driver.is_none() => e.args = v,
                Event::Id(v) if e.step == Step::Details && e.original.is_none() => e.draft.id = v,
                Event::Name(v) if e.step == Step::Details => {
                    let follow = e.original.is_none()
                        && (e.draft.id.trim().is_empty() || e.draft.id == e.suggested_id());
                    e.draft.name = v;
                    if follow {
                        e.draft.id = e.suggested_id();
                    }
                }
                Event::Mapping(mapping) => e.map_access(mapping, cx),
                Event::Models(v)
                    if e.step == Step::Details && (!e.kiro() || e.original.is_some()) =>
                {
                    e.models = v
                }
                Event::Color(v) if e.step == Step::Details => e.color = v,
                Event::Next if e.step == Step::Command => match e.details() {
                    Ok(()) => cx.focus("acp-name"),
                    Err(error) => {
                        cx.announce(&error);
                        e.error = Some(error);
                        cx.focus(e.command_focus());
                    }
                },
                Event::Back if e.step == Step::Remove => {
                    e.step = Step::Details;
                    cx.focus("acp-remove");
                }
                Event::Back => {
                    e.step = Step::Command;
                    cx.focus(e.command_focus());
                }
                Event::Cancel => {
                    e.cancel_registry(cx);
                    cx.focus(if e.original.is_some() { LIST } else { ADD });
                    *editor = None;
                    return;
                }
                Event::Remove if e.step == Step::Details && e.original.is_some() => {
                    e.step = Step::Remove;
                    cx.focus("acp-back");
                }
                Event::Submit(session, remove) if session == e.session => {
                    if remove && e.step == Step::Remove && e.original.is_some() {
                        write = Some(None);
                    } else if !remove && e.step == Step::Details {
                        match e.value() {
                            Ok(next) => write = Some(Some(next)),
                            Err(error) => {
                                cx.announce(&error);
                                e.error = Some(error);
                            }
                        }
                    }
                }
                _ => return,
            }
            let Some(after) = write else { return };
            if after.is_some() {
                staged = e.variables.staged.clone();
            }
            e.busy = true;
            (e.session, e.original.clone(), after)
        } else {
            if !catalog.available || r.saving {
                return;
            }
            let original = match event {
                Event::New => None,
                Event::Edit(id) | Event::Toggle(id, _) => {
                    let Some((_, row)) = catalog.entries.iter().find(|(key, _)| *key == id) else {
                        return;
                    };
                    Some(row.instance.clone())
                }
                _ => return,
            };
            let session = catalog.ticket();
            if let (Some(before), Event::Toggle(_, enabled)) = (&original, event) {
                if before.enabled == enabled {
                    return;
                }
                let mut next = before.clone();
                next.enabled = enabled;
                (session, original, Some(next))
            } else {
                let mut opened = Editor::new(session, original, host.supports_device_values());
                opened.variables =
                    environment::Variables::new(opened.draft.environment.len(), catalog);
                opened.registry_enabled = host.offers_registry();
                cx.focus(opened.command_focus());
                *editor = Some(Box::new(opened));
                return;
            }
        };
        if r.checking {
            cx.cancel(CHECK);
            r.checking = false;
        }
        catalog.saving = Some(ticket);
        catalog.error = None;
        cx.latest("acp-save-instance", move || {
            if !staged.current(&vault) {
                let error =
                    "The 1Password account changed or is unavailable. Review the variable again.";
                return action(Event::Done(ticket, Err(error)));
            }
            let result = host
                .edit_instance_with_values(before.as_ref(), after.as_ref(), staged.values)
                .map_err(|_| {
                    "Could not save this provider. Check the ID and refresh before retrying."
                });
            action(Event::Done(ticket, result))
        });
    }
}
