use super::{appearance, Action, Sidebar};
use bruhs_models::{
    agent::{model_label, AgentProvider, DEFAULT_AGENT_MODEL},
    delivery::{
        generation::{GenerationOptions, OptionKind},
        writer_catalog::{WriterCatalog, WriterCliModel, WriterOption},
    },
    runtime_models::{
        custom_model_match, favorite_key, provider_label, rank_model_matches, ModelChoice,
    },
};
use peel::{
    button, column, input, label, list_box, row, Context, ControlStyle, Dialog, Item, Rect, Rows,
    Shortcut, ShortcutKey, View,
};
use std::{
    collections::BTreeSet,
    io,
    path::Path,
    sync::{Arc, LazyLock},
};

mod access;
mod phone;
mod runtime;
mod view;
pub(crate) use access::{Access, Choice};
pub(crate) use runtime::extend_catalog;
pub use runtime::RuntimeModelHost;

const LIST: &str = "model-catalog";
static SAVED: LazyLock<WriterCatalog> = LazyLock::new(WriterCatalog::saved_model_metadata);

#[derive(Clone)]
pub(super) struct Selection {
    pub id: String,
    pub options: GenerationOptions,
    pub(super) metadata: Option<Arc<WriterCliModel>>,
}

impl Default for Selection {
    fn default() -> Self {
        Self::new(DEFAULT_AGENT_MODEL.to_owned())
    }
}

impl Selection {
    pub fn new(id: String) -> Self {
        Self {
            id,
            options: GenerationOptions::default(),
            metadata: None,
        }
    }

    pub fn restored(
        id: String,
        saved: &std::collections::HashMap<String, Box<serde_json::value::RawValue>>,
    ) -> Self {
        let mut selection = Self::new(id);
        if let Some(model) = SAVED.model(&selection.id) {
            for option in &model.options {
                let Some(raw) = saved.get(option.kind.key()) else {
                    continue;
                };
                if let Ok(value) = serde_json::from_str::<String>(raw.get()) {
                    selection.options.set_choice(option, &value);
                }
            }
        }
        selection
    }

    fn spec(&self) -> Option<&WriterCliModel> {
        self.metadata.as_deref().or_else(|| SAVED.model(&self.id))
    }

    pub fn label(&self) -> String {
        self.spec()
            .map_or_else(|| model_label(&self.id), |m| m.label.clone())
    }

    fn value<'a>(&'a self, spec: &'a WriterOption) -> &'a str {
        self.options
            .configured(spec.kind)
            .filter(|v| spec.accepts(v))
            .unwrap_or(&spec.default)
    }

    fn effort(&self) -> Option<&str> {
        let spec = self
            .spec()?
            .options
            .iter()
            .find(|o| o.kind == OptionKind::Effort)?;
        spec.choices
            .iter()
            .find(|c| c.value == self.value(spec))
            .map(|c| c.label.as_str())
    }
}

type Load = Arc<dyn Fn(&Path) -> io::Result<WriterCatalog> + Send + Sync>;

#[derive(Default)]
pub(super) struct Models {
    pub initial: Selection,
    pub favorites: BTreeSet<String>,
    pub load: Option<Load>,
    pub runtimes: Option<runtime::Host>,
    picker: Option<Picker>,
}

#[derive(Clone)]
pub(super) enum Event {
    Open(bool),
    Listed(Result<Arc<WriterCatalog>, Arc<io::Error>>),
    Available(runtime::Availability),
    Runtime(
        AgentProvider,
        Arc<bruhs_models::runtime_models::RuntimeModels>,
    ),
    Query(String),
    Pick(u64),
    Set(u64),
    Favorite,
    Close,
}

pub(super) fn provider_mark(provider: AgentProvider) -> &'static peel::SvgIcon {
    macro_rules! logo {
        ($file:literal, $alt:literal) => {{
            static MARK: peel::SvgIcon = peel::SvgIcon {
                bytes: include_bytes!(concat!("../../bruhs-desktop/assets/logos/", $file)),
                alt: $alt,
            };
            &MARK
        }};
    }
    static AGENT: LazyLock<peel::SvgIcon> =
        LazyLock::new(|| appearance::icon(bruhs_ui::icons::BOT, "Agent"));
    match provider {
        AgentProvider::Claude => logo!("claude.svg", "Claude"),
        AgentProvider::Codex => logo!("openai.svg", "Codex"),
        AgentProvider::Cursor => logo!("cursor.svg", "Cursor"),
        AgentProvider::Antigravity => logo!("antigravity.svg", "Antigravity"),
        AgentProvider::Grok => logo!("grok.svg", "Grok"),
        AgentProvider::OpenCode => logo!("opencode.svg", "OpenCode"),
        AgentProvider::Acp => &AGENT,
    }
}

pub(super) fn open(options: bool) -> Action {
    Action::Model(Event::Open(options))
}

enum Entry {
    Model(String),
    Older,
}

#[derive(Default)]
struct Picker {
    query: String,
    catalog: Option<Arc<WriterCatalog>>,
    error: Option<String>,
    expanded: bool,
    options_first: bool,
    models: Rows,
    targets: Vec<Entry>,
    options: Rows,
    choices: Vec<(usize, usize)>,
    access: Vec<Choice>,
    favorite: bool,
    current: String,
    runtimes: runtime::Runtimes,
    ids: std::collections::HashMap<String, u64>,
}

fn row_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Picker {
    fn row(&mut self, key: String) -> u64 {
        *self.ids.entry(key).or_insert_with(row_id)
    }

    fn access_row(&self, id: u64) -> Option<(usize, Choice)> {
        let i = self.options.position(id)?;
        let row = i.checked_sub(self.choices.len())?;
        self.access.get(row).map(|&choice| (i, choice))
    }

    fn refresh(
        &mut self,
        selection: &Selection,
        favorites: &BTreeSet<String>,
        fallback: &std::collections::HashSet<AgentProvider>,
        access: Option<Access>,
        keep: bool,
        cx: &mut Context<Action>,
    ) {
        let Some(catalog) = &self.catalog else { return };
        let favorite = |id: &str| favorites.contains(&favorite_key(id));
        let current = catalog
            .model(&selection.id)
            .map_or(&selection.id, |m| &m.id);
        self.current = selection.label();
        self.favorite = favorite(current);
        let enabled = |id: &str| self.runtimes.enabled(id, fallback);
        let mut seen = std::collections::HashSet::new();
        let mut models: Vec<_> = catalog
            .models
            .iter()
            .map(|m| ModelChoice {
                id: m.id.clone(),
                label: m.label.clone(),
                provider: m.provider,
            })
            .chain(self.runtimes.external())
            .filter(|m| enabled(&m.id))
            .filter(|m| seen.insert(m.id.clone()))
            .collect();
        let custom = custom_model_match(&self.query, current, &models).filter(|id| enabled(id));
        let mut disclosure = false;
        if self.query.trim().is_empty() {
            let legacy: std::collections::HashSet<_> = catalog
                .models
                .iter()
                .filter(|m| m.is_legacy)
                .map(|m| &m.id)
                .collect();
            let older = |m: &ModelChoice| !favorite(&m.id) && legacy.contains(&m.id);
            models.sort_by_key(|m| (older(m), !favorite(&m.id)));
            disclosure = models.iter().any(older);
            if !self.expanded {
                models.retain(|m| !older(m));
            }
        } else {
            models = rank_model_matches(&models, &self.query, favorites);
        }
        if let Some(id) = custom {
            models.push(ModelChoice {
                label: model_label(&id),
                provider: AgentProvider::for_model(&id),
                id,
            });
        }
        let mut rows = Vec::new();
        self.targets.clear();
        let current = current.clone();
        for m in models {
            let id = self.row(m.id.clone());
            let active = m.id == current;
            let mut item = Item::new(id, m.label).detail(provider_label(m.provider));
            if active || favorite(&m.id) {
                item = item.trailing(match (active, favorite(&m.id)) {
                    (true, true) => "★ ✓",
                    (true, _) => "✓",
                    _ => "★",
                });
            }
            if active && self.query.trim().is_empty() && !keep {
                cx.select("models", id);
            }
            rows.push(item);
            self.targets.push(Entry::Model(m.id));
        }
        if disclosure {
            rows.push(Item::new(
                self.row(" older".into()),
                if self.expanded {
                    "Hide older models"
                } else {
                    "Show older models"
                },
            ));
            self.targets.push(Entry::Older);
        }
        self.models = Rows::new(rows).expect("unique model rows");
        let mut rows = Vec::new();
        self.choices.clear();
        let mut selected = None;
        if let Some(model) = selection.spec() {
            for (s, spec) in model.options.iter().enumerate() {
                for (c, choice) in spec.choices.iter().enumerate() {
                    let id = self.row(format!(" option {s} {c}"));
                    let mut item = Item::new(id, choice.label.as_str()).detail(spec.label());
                    if choice.value == selection.value(spec) {
                        item = item.trailing("✓");
                        selected.get_or_insert(id);
                    }
                    rows.push(item);
                    self.choices.push((s, c));
                }
            }
        }
        self.access.clear();
        for choice in access
            .into_iter()
            .flat_map(|access| Choice::all().map(move |choice| (choice, access.selected(choice))))
        {
            let id = self.row(format!(" access {}", self.access.len()));
            let detail = match choice.0 {
                Choice::Mode(mode) => {
                    mode.description(Some(AgentProvider::for_model(&selection.id)))
                }
                Choice::Plan(_) => choice.0.group(),
            };
            let mut item = Item::new(id, choice.0.label()).detail(detail);
            if choice.1 {
                item = item.trailing("✓");
                selected.get_or_insert(id);
            }
            rows.push(item);
            self.access.push(choice.0);
        }
        if keep {
            cx.keep_selection("models");
            cx.keep_selection("model-options");
        } else if let Some(id) = selected {
            cx.select("model-options", id);
        }
        self.options = Rows::new(rows).expect("unique option rows");
    }
}

impl Models {
    pub fn is_open(&self) -> bool {
        self.picker.is_some()
    }

    pub fn shortcut(&self, key: Shortcut, command: Option<&str>) -> Option<Action> {
        let picker = self.picker.as_ref()?;
        if !key.shift && !key.alt {
            if let ShortcutKey::Character(digit @ '1'..='9') = key.key {
                let i = digit as usize - '1' as usize;
                return picker
                    .models
                    .items()
                    .get(i)
                    .map(|item| Action::Model(Event::Pick(item.id)));
            }
        }
        matches!(
            command,
            Some("model.picker" | "effort.menu" | "command.palette")
        )
        .then_some(Action::Model(Event::Close))
    }
}

impl Sidebar {
    pub(crate) fn switch_thread_model(&mut self, model: String, cx: &mut Context<Action>) {
        let thread = self.threads.get_mut(&self.current).expect("current thread");
        if favorite_key(&thread.model.id) == favorite_key(&model) {
            return;
        }
        if let Some(writer) = &mut self.workspace_copy {
            writer.switch_model(thread.key, &self.current, &model, cx);
        }
        thread.model = Selection::new(model);
        thread.model.metadata = SAVED.model(&thread.model.id).cloned().map(Arc::new);
        cx.emit(crate::chat::account_model_changed());
    }

    pub(super) fn model_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let access_row = match event {
            Event::Set(id) => self.models.picker.as_ref().and_then(|p| p.access_row(id)),
            _ => None,
        };
        if let Some((_, choice)) = access_row {
            if self.choose_access(choice).is_none() {
                return;
            }
        }
        let thread = self.threads.get_mut(&self.current).expect("current thread");
        let models = &mut self.models;
        let selection = &mut thread.model;
        if matches!(event, Event::Close) {
            cx.cancel(LIST);
            runtime::cancel(cx);
            models.picker = None;
            cx.focus("draft");
            return;
        }
        if let Event::Open(options_first) = event {
            if self
                .live
                .as_ref()
                .is_some_and(|l| l.missing_project(thread))
            {
                return;
            }
            self.prompts.close();
            cx.cancel(LIST);
            models.picker = Some(Picker {
                options_first,
                ..Picker::default()
            });
            cx.focus("model-query");
            runtime::start(models.runtimes.as_ref(), thread.reply.project_path(), cx);
            if let Some(load) = models.load.clone() {
                let path = thread.reply.project_path().to_owned();
                cx.latest(LIST, move || {
                    Action::Model(Event::Listed(
                        load(Path::new(&path)).map(Arc::new).map_err(Arc::new),
                    ))
                });
            } else {
                cx.emit(Action::Model(Event::Listed(Ok(Arc::new(SAVED.clone())))));
            }
            return;
        }
        let Some(picker) = &mut models.picker else {
            return;
        };
        let mut focus_options = false;
        let editing = matches!(event, Event::Query(_));
        let keep = matches!(event, Event::Available(_) | Event::Runtime(..));
        if !keep {
            picker.ids.clear();
        }
        let mut chosen = None;
        match event {
            Event::Open(_) | Event::Close => unreachable!(),
            Event::Available(availability) => picker.runtimes.available(
                availability,
                models.runtimes.as_ref(),
                thread.reply.project_path(),
                cx,
            ),
            Event::Runtime(provider, listing) => {
                if !picker.runtimes.listed(provider, &listing) {
                    return;
                }
            }
            Event::Listed(Err(error)) => {
                picker.error = Some(error.to_string());
                if error.kind() != io::ErrorKind::Other {
                    return;
                }
                picker.catalog = Some(Arc::default());
            }
            Event::Listed(Ok(catalog)) => {
                let meta = catalog.model(&selection.id);
                picker.expanded = meta.is_some_and(|m| m.is_legacy);
                selection.metadata = meta.cloned().map(Arc::new);
                picker.catalog = Some(catalog);
                focus_options = picker.options_first && picker.query.is_empty();
            }
            Event::Query(q) => picker.query = q,
            Event::Pick(id) => {
                let Some(i) = picker.models.position(id) else {
                    return;
                };
                match &picker.targets[i] {
                    Entry::Older => picker.expanded = !picker.expanded,
                    Entry::Model(id) => {
                        if favorite_key(&selection.id) != favorite_key(id) {
                            if let Some(writer) = &mut self.workspace_copy {
                                writer.switch_model(thread.key, &self.current, id, cx);
                            }
                            *selection = Selection::new(id.clone());
                            cx.emit(crate::chat::account_model_changed());
                            selection.metadata = picker
                                .catalog
                                .as_ref()
                                .and_then(|c| c.model(id))
                                .cloned()
                                .map(Arc::new);
                        }
                        focus_options = true;
                    }
                }
            }
            Event::Favorite => {
                let key = favorite_key(&selection.id);
                if !models.favorites.remove(&key) {
                    models.favorites.insert(key);
                }
                if let Some(writer) = &mut self.workspace_copy {
                    writer.save_favorites(&models.favorites, cx);
                }
            }
            Event::Set(id) => {
                let Some(i) = picker.options.position(id) else {
                    return;
                };
                if access_row.is_some() {
                    chosen = Some(i);
                    focus_options = true;
                } else {
                    let (s, c) = picker.choices[i];
                    let Some(spec) = selection.spec().and_then(|m| m.options.get(s)).cloned()
                    else {
                        return;
                    };
                    if !selection.options.set_choice(&spec, &spec.choices[c].value) {
                        return;
                    }
                    if let Some(writer) = &mut self.workspace_copy {
                        writer.save_option(
                            thread.key,
                            &self.current,
                            spec.kind.key(),
                            &spec.choices[c].value,
                            cx,
                        );
                    }
                    chosen = Some(i);
                    focus_options = true;
                }
            }
        }
        let fallback = if models.load.is_some() {
            &std::collections::HashSet::new()
        } else {
            &self.dock.runtimes.disabled
        };
        let access = self
            .live
            .as_ref()
            .map(|live| thread.access_override.unwrap_or(live.access));
        picker.refresh(selection, &models.favorites, fallback, access, keep, cx);
        if let Some(i) = chosen {
            cx.select("model-options", picker.options.items()[i].id);
        }
        if keep {
            return;
        }
        if focus_options && !picker.options.items().is_empty() {
            cx.focus("model-options");
        } else if !editing {
            cx.focus("model-query");
        }
    }
}
