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
mod browse;
pub(crate) mod kiro;
mod marks;
mod phone;
mod runtime;
mod view;
pub(crate) use access::{Access, Choice};
pub(crate) use runtime::extend_catalog;
pub use runtime::RuntimeModelHost;

const LIST: &str = "model-catalog";
static SAVED: LazyLock<WriterCatalog> = LazyLock::new(WriterCatalog::saved_model_metadata);

#[derive(Clone, Copy)]
pub(crate) struct Effort<'a> {
    label: &'a str,
    count: usize,
    filled: usize,
}

#[derive(Clone)]
pub(super) struct Selection {
    pub id: String,
    pub options: GenerationOptions,
    pub(crate) kiro: bruhs_models::agent_extensions::KiroChoices,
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
            kiro: Default::default(),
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

    fn has_options(&self, live: Option<&crate::chat::Live>) -> bool {
        self.spec().is_some_and(|model| {
            model
                .options
                .iter()
                .any(|option| !option.choices.is_empty())
        }) || live.and_then(|chat| chat.kiro.shown_effort(self)).is_some()
    }

    fn effort(&self) -> Option<Effort<'_>> {
        let spec = self
            .spec()?
            .options
            .iter()
            .find(|o| o.kind == OptionKind::Effort)?;
        let value = self.value(spec);
        let index = spec.choices.iter().position(|c| c.value == value)?;
        Some(Effort {
            label: &spec.choices[index].label,
            count: spec.choices.len(),
            filled: index + 1,
        })
    }
}

type Load = Arc<dyn Fn(&Path) -> io::Result<WriterCatalog> + Send + Sync>;

#[derive(Default)]
pub(super) struct Models {
    pub initial: Selection,
    pub favorites: BTreeSet<String>,
    pub load: Option<Load>,
    pub runtimes: Option<runtime::Host>,
    accents: marks::Accents,
    opener: peel::ButtonBinding,
    picker: Option<Picker>,
}

#[derive(Clone)]
pub(super) enum Event {
    Open(bool),
    FocusOptions,
    Listed(Result<Arc<WriterCatalog>, Arc<io::Error>>),
    Available(runtime::Availability),
    Runtime(
        AgentProvider,
        Arc<bruhs_models::runtime_models::RuntimeModels>,
        Option<marks::Accents>,
    ),
    Query(String),
    Pick(u64),
    Variant(u64, peel::Key),
    Tab(u64),
    Cycle(bool),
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
    Model(String, Vec<(peel::Key, String)>),
    Older,
}

#[derive(Default)]
struct Picker {
    anchor: Option<Rect>,
    query: String,
    catalog: Option<Arc<WriterCatalog>>,
    error: Option<String>,
    expanded: std::collections::HashMap<String, bool>,
    opening: String,
    tab: Option<String>,
    active: Option<String>,
    tabs: Rows,
    tab_ids: Vec<String>,
    options_first: bool,
    models: Rows,
    inline: Option<marks::Inline>,
    targets: Vec<Entry>,
    numbered: Vec<Event>,
    options: Rows,
    efforts: Vec<String>,
    choices: Vec<(usize, usize)>,
    kiro: Vec<kiro::Row>,
    kiro_agents: Option<Arc<bruhs_models::agent_extensions::KiroAgents>>,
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
    fn number_model(&mut self, id: u64, model: &browse::Row) -> usize {
        let first = self.numbered.len() + 1;
        if first > 9 {
            return first;
        }
        if model.variants.is_empty() {
            self.numbered.push(Event::Pick(id));
            return first;
        }
        let mut shown = first;
        for (effort, variant) in &model.variants {
            if variant == &model.id {
                shown = self.numbered.len() + 1;
            }
            if self.numbered.len() < 9 {
                self.numbered.push(Event::Variant(id, effort));
            }
        }
        shown
    }

    fn row(&mut self, key: String) -> u64 {
        *self.ids.entry(key).or_insert_with(row_id)
    }

    fn access_row(&self, id: u64) -> Option<(usize, Choice)> {
        let i = self.options.position(id)?;
        let row = i.checked_sub(self.efforts.len() + self.choices.len() + self.kiro.len())?;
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
        let browsing = self.query.trim().is_empty();
        let browser = browsing.then(|| {
            browse::Browser::new(
                models
                    .iter()
                    .map(|m| m.id.as_str())
                    .chain(enabled(current).then_some(current.as_str())),
                self.tab.as_deref(),
                current,
                favorites,
            )
        });
        let custom = custom_model_match(&self.query, current, &models)
            .filter(|id| enabled(id))
            .filter(|id| browser.as_ref().is_none_or(|b| b.includes(id, favorites)));
        let listed = models.clone();
        let mut disclosure = None;
        if let Some(browser) = &browser {
            models.retain(|m| browser.includes(&m.id, favorites));
            if browser.active != browse::FAVORITES {
                let legacy: std::collections::HashSet<_> = catalog
                    .models
                    .iter()
                    .filter(|m| m.is_legacy)
                    .map(|m| &m.id)
                    .collect();
                let older = |m: &ModelChoice| !favorite(&m.id) && legacy.contains(&m.id);
                models.sort_by_key(|m| (older(m), !favorite(&m.id)));
                if models.iter().any(older) {
                    let open = *self
                        .expanded
                        .entry(browser.active.clone())
                        .or_insert_with(|| models.iter().any(|m| older(m) && m.id == self.opening));
                    if !open {
                        models.retain(|m| !older(m));
                    }
                    disclosure = Some(open);
                }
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
        let mut looks = std::collections::HashMap::new();
        self.targets.clear();
        self.numbered.clear();
        let current = current.clone();
        for m in browse::grouped(models, &current) {
            let id = self.row(m.id.clone());
            let active = m.id == current;
            let number = self.number_model(id, &m);
            looks.insert(
                id,
                marks::Look {
                    mark: marks::model(&m.id, &self.runtimes.accents),
                    effort: m.effort,
                    current: active,
                    number,
                    favorite: favorite(&m.id),
                },
            );
            let mut item = Item::new(id, m.label).detail(m.description);
            if !m.variants.is_empty() {
                item = marks::effort_menu(item, &m.variants, &current);
            }
            let marks = match (active, favorite(&m.id)) {
                (true, true) => "★ ✓",
                (true, _) => "✓",
                (_, true) => "★",
                _ => "",
            };
            let trailing = match m.effort.filter(|_| m.variants.is_empty()) {
                Some(effort) if marks.is_empty() => effort.to_owned(),
                Some(effort) => format!("{effort}  {marks}"),
                None => marks.to_owned(),
            };
            item = item.trailing(trailing);
            if active && browsing && !keep {
                cx.select("models", id);
            }
            rows.push(item);
            self.targets.push(Entry::Model(m.id, m.variants));
        }
        if let Some(open) = disclosure {
            rows.push(Item::new(
                self.row(" older".into()),
                if open { "Show less" } else { "Show more" },
            ));
            self.targets.push(Entry::Older);
        }
        self.tab_ids.clear();
        let mut tabs = Vec::new();
        let mut tab_marks = std::collections::HashMap::new();
        if let Some(browser) = &browser {
            for tab in &browser.tabs {
                let id = self.row(format!(" tab {tab}"));
                let selected = *tab == browser.active;
                tab_marks.insert(id, marks::tab(tab, selected, &self.runtimes.accents));
                tabs.push(Item::new(id, browse::tab_label(tab, &listed)).emphasized(selected));
                if selected && !keep {
                    cx.select(browse::RAIL, id);
                }
                self.tab_ids.push(tab.clone());
            }
        }
        self.tabs = marks::rail(Rows::new(tabs).expect("unique provider tabs"), tab_marks);
        self.active = browser.map(|b| b.active);
        let looks = Arc::new(looks);
        self.inline = marks::Inline::new(&rows, &looks);
        self.models = marks::models(Rows::new(rows).expect("unique model rows"), looks);
        let mut rows = Vec::new();
        self.choices.clear();
        self.efforts.clear();
        let mut selected = None;
        for (model, effort) in browse::effort_choices(&listed, &current) {
            let id = self.row(format!(" effort {model}"));
            let mut item = Item::new(id, effort).detail("Effort");
            if model == current {
                item = item.trailing("✓");
                selected.get_or_insert(id);
            }
            rows.push(item);
            self.efforts.push(model);
        }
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
        self.kiro.clear();
        for (row, title, detail, chosen) in self
            .kiro_agents
            .clone()
            .map(|agents| kiro::rows(selection, &agents))
            .unwrap_or_default()
        {
            let id = self.row(format!(" kiro {}", self.kiro.len()));
            let mut item = Item::new(id, title).detail(detail);
            if chosen {
                item = item.trailing("✓");
                selected.get_or_insert(id);
            }
            rows.push(item);
            self.kiro.push(row);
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
        if key.primary && key.shift && !key.alt && !picker.tabs.items().is_empty() {
            match key.key {
                ShortcutKey::Up => return Some(Action::Model(Event::Cycle(false))),
                ShortcutKey::Down => return Some(Action::Model(Event::Cycle(true))),
                _ => {}
            }
        }
        if !key.shift && !key.alt {
            if let ShortcutKey::Character(digit @ '1'..='9') = key.key {
                let i = digit as usize - '1' as usize;
                return picker.numbered.get(i).cloned().map(Action::Model);
            }
        }
        matches!(command, Some("model.picker" | "command.palette"))
            .then_some(Action::Model(Event::Close))
    }
}

impl Sidebar {
    pub(crate) fn effort_shortcut(&self, focus: Option<peel::Key>) -> Option<Action> {
        let selection = &self.threads[&self.current].model;
        if !selection.has_options(self.live.as_ref()) {
            return None;
        }
        Some(Action::Model(if !self.models.is_open() {
            Event::Open(true)
        } else if focus == Some("model-options") {
            Event::Close
        } else {
            Event::FocusOptions
        }))
    }

    pub(crate) fn switch_thread_model(&mut self, model: String, cx: &mut Context<Action>) {
        let thread = self.threads.get_mut(&self.current).expect("current thread");
        if favorite_key(&thread.model.id) == favorite_key(&model) {
            return;
        }
        if let Some(writer) = &mut self.workspace_copy {
            writer.switch_model(thread.key, &self.current, &model, cx);
        }
        let kiro = std::mem::take(&mut thread.model.kiro);
        thread.model = Selection::new(model);
        thread.model.kiro = kiro;
        if let Some(live) = &self.live {
            live.kiro.forget();
        }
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
            if let Some(live) = &self.live {
                live.kiro.forget();
            }
            cx.cancel(LIST);
            let mut picker = Picker {
                anchor: cx.button_anchor().filter(|_| cfg!(target_os = "macos")),
                options_first,
                opening: thread.model.id.clone(),
                ..Picker::default()
            };
            picker.runtimes.accents = models.accents.clone();
            models.picker = Some(picker);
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
        if matches!(event, Event::FocusOptions) {
            if picker.catalog.is_none() {
                picker.options_first = true;
            } else if !picker.options.items().is_empty() {
                cx.focus("model-options");
            }
            return;
        }
        let mut focus_options = false;
        let editing = matches!(event, Event::Query(_));
        let picking_variant = matches!(event, Event::Variant(..));
        let keep = matches!(event, Event::Available(_) | Event::Runtime(..));
        if !keep {
            picker.ids.clear();
        }
        let mut chosen = None;
        let mut switch = None;
        match event {
            Event::Open(_) | Event::FocusOptions | Event::Close => unreachable!(),
            Event::Available(availability) => picker.runtimes.available(
                availability,
                models.runtimes.as_ref(),
                thread.reply.project_path(),
                cx,
            ),
            Event::Runtime(provider, listing, accents) => {
                let recoloured = accents.is_some_and(|accents| {
                    models.accents.clone_from(&accents);
                    picker.runtimes.recolour(accents)
                });
                if !picker.runtimes.listed(provider, &listing) && !recoloured {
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
                selection.metadata = meta.cloned().map(Arc::new);
                picker.catalog = Some(catalog);
                focus_options = picker.options_first && selection.has_options(self.live.as_ref());
            }
            Event::Query(q) => {
                picker.options_first = false;
                picker.query = q;
            }
            Event::Pick(id) => {
                let Some(i) = picker.models.position(id) else {
                    return;
                };
                match &picker.targets[i] {
                    Entry::Older => {
                        if let Some(tab) = &picker.active {
                            let open = picker.expanded.entry(tab.clone()).or_default();
                            *open = !*open;
                        }
                    }
                    Entry::Model(id, _) => {
                        switch = Some(id.clone());
                        focus_options = true;
                    }
                }
            }
            Event::Variant(id, key) => {
                let Some(i) = picker.models.position(id) else {
                    return;
                };
                let Entry::Model(_, variants) = &picker.targets[i] else {
                    return;
                };
                let Some((_, model)) = variants.iter().find(|(effort, _)| *effort == key) else {
                    return;
                };
                switch = Some(model.clone());
                focus_options = true;
            }
            Event::Tab(id) => {
                let Some(i) = picker.tabs.position(id) else {
                    return;
                };
                picker.tab = picker.tab_ids.get(i).cloned();
            }
            Event::Cycle(forward) => {
                let Some(next) = picker.active.as_deref().and_then(|active| {
                    bruhs_models::runtime_models::adjacent_tab(&picker.tab_ids, active, forward)
                }) else {
                    return;
                };
                picker.tab = Some(next);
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
                } else if let Some(model) = picker.efforts.get(i) {
                    switch = Some(model.clone());
                    chosen = Some(i);
                    focus_options = true;
                } else if let Some(row) = (i - picker.efforts.len())
                    .checked_sub(picker.choices.len())
                    .and_then(|k| picker.kiro.get(k))
                {
                    if !kiro::choose(selection, row) {
                        return;
                    }
                    chosen = Some(i);
                    focus_options = true;
                } else {
                    let (s, c) = picker.choices[i - picker.efforts.len()];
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
        if let Some(id) = switch.filter(|id| favorite_key(&selection.id) != favorite_key(id)) {
            if let Some(writer) = &mut self.workspace_copy {
                writer.switch_model(thread.key, &self.current, &id, cx);
            }
            selection.metadata = picker
                .catalog
                .as_ref()
                .and_then(|c| c.model(&id))
                .cloned()
                .map(Arc::new);
            selection.id = id;
            selection.options = GenerationOptions::default();
            if let Some(live) = &self.live {
                live.kiro.forget();
            }
            cx.emit(crate::chat::account_model_changed());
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
        picker.kiro_agents = self
            .live
            .as_ref()
            .and_then(|live| live.kiro.of(&selection.id));
        picker.refresh(selection, &models.favorites, fallback, access, keep, cx);
        if picking_variant {
            if let Some(&id) = picker.ids.get(&selection.id) {
                cx.select("models", id);
            }
        }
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
