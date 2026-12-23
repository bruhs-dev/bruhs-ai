use super::*;
use peel::{input, secure_input, SecretText};

/// A scoped management key for one usage hub.
pub enum UsageKey {
    Device(SecretText),
    Reference { source: String, reference: String },
}

/// A change against the exact saved entries shown when the user opened Sources.
pub enum HubEdit {
    Save {
        url: String,
        label: String,
        key: UsageKey,
    },
    Remove(usize),
}

/// The host retains revisions for conditional writes and never returns a saved key.
pub struct UsageSources {
    pub hubs: Vec<(String, String)>,
    pub sources: Vec<(String, String)>,
    pub valid_url: fn(&str) -> bool,
    pub valid_reference: fn(&str) -> bool,
    pub apply: Arc<dyn Fn(HubEdit) -> Result<(), String> + Send + Sync>,
}

const READ_HUBS: Key = "usage-hubs-read";
const WRITE: Key = "usage-hubs-write";
const ADD: Key = "usage-hub-add";
const LIST: Key = "usage-hubs";
const CHOOSER: Key = "usage-hub-choices";
const SOURCE: Key = "usage-hub-source";
const CANCEL: Key = "usage-hub-cancel";
const URL: Key = "usage-hub-url";
const BACK: Key = "usage-hub-back";

#[derive(Default)]
struct Form {
    url: String,
    label: String,
    token: SecretText,
    source: Option<usize>,
    reference: String,
    choices: Option<Rows>,
}
#[derive(Default)]
pub(super) struct Sources {
    pub(super) open: bool,
    loading: bool,
    pub(super) saving: bool,
    dirty: bool,
    catalog: Option<Arc<UsageSources>>,
    rows: Rows,
    form: Option<Form>,
    removal: Option<u64>,
    error: Option<String>,
    next: u64,
    clear: u64,
}
#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Back,
    Refresh,
    Add,
    Choose,
    Select(u64),
    Review(u64),
    Delete(u64),
    Save,
    Url(String),
    Label(String),
    Token(SecretText),
    Reference(String),
    Loaded(Result<Arc<UsageSources>, String>),
    Written(Result<(), String>),
}
fn send(e: Change) -> Action {
    edit(Edit::Sources(e))
}

pub(super) fn button_view() -> View<Action> {
    button("usage-sources", "Sources", send(Change::Open)).accessibility("Usage sources")
}
impl Form {
    fn valid(&self, catalog: &UsageSources) -> bool {
        (catalog.valid_url)(self.url.trim())
            && match self.source {
                Some(i) => {
                    i < catalog.sources.len() && (catalog.valid_reference)(self.reference.trim())
                }
                None => !self.token.expose().trim().is_empty(),
            }
    }
}
impl Sources {
    pub(super) fn dismiss(&self) -> Action {
        send(Change::Back)
    }
    pub(super) fn close(&mut self, cx: &mut Context<Action>) {
        cx.cancel(READ_HUBS);
        *self = Self {
            next: self.next,
            clear: self.clear.wrapping_add(1),
            ..Default::default()
        };
    }
    fn load(&mut self, host: Arc<dyn LimitHost>, cx: &mut Context<Action>) {
        self.open = true;
        self.loading = true;
        self.error = None;
        self.catalog = None;
        self.rows = Rows::default();
        cx.latest(READ_HUBS, move || {
            send(Change::Loaded(host.sources().map(Arc::new)))
        });
        cx.focus(BACK);
    }
    fn write(&mut self, request: HubEdit, cx: &mut Context<Action>) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        self.saving = true;
        self.error = None;
        cx.latest(WRITE, move || {
            send(Change::Written((catalog.apply)(request)))
        });
    }
    fn complete(&mut self, data: Result<Arc<UsageSources>, String>, cx: &mut Context<Action>) {
        self.loading = false;
        match data {
            Ok(catalog) => {
                self.rows = Rows::new(catalog.hubs.iter().map(|(name, url)| {
                    self.next += 1;
                    Item::new(self.next, name.clone())
                        .detail(format!("CLI Proxy · {url}"))
                        .trailing("Remove…")
                }))
                .expect("unique usage sources");
                self.catalog = Some(catalog);
                cx.focus(ADD);
            }
            Err(error) => {
                cx.announce(&error);
                self.error = Some(error);
                cx.focus("usage-hub-refresh");
            }
        }
    }
    fn back(&mut self, cx: &mut Context<Action>) -> bool {
        if self
            .form
            .as_mut()
            .and_then(|form| form.choices.take())
            .is_some()
        {
            cx.focus(SOURCE);
        } else if self.form.take().is_some() {
            self.error = None;
            cx.focus(ADD);
        } else if let Some(id) = self.removal.take() {
            self.error = None;
            cx.select(LIST, id);
            cx.focus(LIST);
        } else {
            let refresh = self.dirty;
            self.close(cx);
            cx.focus("usage-sources");
            return refresh;
        }
        false
    }
    fn form_event(&mut self, event: Change, cx: &mut Context<Action>) {
        let (Some(catalog), Some(form)) = (&self.catalog, &mut self.form) else {
            return;
        };
        if let Some(choices) = &form.choices {
            if let Change::Select(id) = event {
                let Some(index) = choices.position(id) else {
                    return;
                };
                let source = index.checked_sub(1);
                if source != form.source {
                    self.clear = self.clear.wrapping_add(1);
                    form.token = SecretText::default();
                    form.reference.clear();
                    form.source = source;
                    self.error = None;
                }
                form.choices = None;
                cx.focus(SOURCE);
            }
            return;
        }
        match event {
            Change::Url(value) => form.url = value,
            Change::Label(value) => form.label = value,
            Change::Token(value) if form.source.is_none() => form.token = value,
            Change::Reference(value) if form.source.is_some() => form.reference = value,
            Change::Choose => {
                let names = std::iter::once("This device")
                    .chain(catalog.sources.iter().map(|(_, name)| name.as_str()));
                form.choices = Some(
                    Rows::new(names.enumerate().map(|(i, name)| {
                        self.next += 1;
                        Item::new(self.next, name.to_owned())
                            .checked(form.source == i.checked_sub(1))
                    }))
                    .expect("unique key sources"),
                );
                cx.focus(CHOOSER);
            }
            Change::Save if form.valid(catalog) => {
                let key = if let Some(i) = form.source {
                    UsageKey::Reference {
                        source: catalog.sources[i].0.clone(),
                        reference: form.reference.trim().into(),
                    }
                } else {
                    self.clear = self.clear.wrapping_add(1);
                    UsageKey::Device(std::mem::take(&mut form.token))
                };
                let request = HubEdit::Save {
                    url: form.url.trim().to_owned(),
                    label: form.label.trim().to_owned(),
                    key,
                };
                self.write(request, cx);
            }
            _ => return,
        }
        self.error = None;
    }
    fn update(
        &mut self,
        event: Change,
        host: Arc<dyn LimitHost>,
        cx: &mut Context<Action>,
    ) -> bool {
        if self.saving {
            if let Change::Written(result) = event {
                self.saving = false;
                match result {
                    Ok(()) => {
                        self.form = None;
                        self.removal = None;
                        self.dirty = true;
                        cx.announce("Usage sources updated.");
                        self.load(host, cx);
                    }
                    Err(error) => {
                        cx.announce(&error);
                        self.error = Some(error);
                        cx.focus(if self.form.is_some() { URL } else { CANCEL });
                    }
                }
            }
            return false;
        }
        match event {
            Change::Open if !self.open => self.load(host, cx),
            _ if !self.open => {}
            Change::Back => return self.back(cx),
            Change::Loaded(data) if self.loading => self.complete(data, cx),
            _ if self.loading => {}
            _ if self.form.is_some() => self.form_event(event, cx),
            Change::Delete(id) if self.removal == Some(id) => {
                if let Some(index) = self.rows.position(id) {
                    self.write(HubEdit::Remove(index), cx);
                }
            }
            _ if self.removal.is_some() => {}
            Change::Refresh => self.load(host, cx),
            Change::Add if self.catalog.is_some() => {
                self.clear = self.clear.wrapping_add(1);
                self.form = Some(Form::default());
                cx.focus(URL);
            }
            Change::Review(id) if self.rows.position(id).is_some() => {
                self.removal = Some(id);
                cx.focus(CANCEL);
            }
            _ => {}
        }
        false
    }
}

impl Usage {
    pub(super) fn source_event(&mut self, event: Change, cx: &mut Context<Action>) {
        let Some(host) = self.limits.host.clone() else {
            return;
        };
        if self.limits.nested() || self.filters.is_some() || self.history.nested() {
            return;
        }
        if self.sources.update(event, host, cx) {
            cx.cancel(READ);
            cx.cancel(super::history::LINKED);
            cx.cancel(super::limits::LOAD);
            self.limits.invalidate();
            self.history.clear();
            self.data = None;
            self.rendered = None;
            self.refresh(cx);
        }
    }
}

impl Sources {
    pub(super) fn page(&self) -> View<Action> {
        let mut content = vec![];
        let button_back =
            |key, title: &'static str| button(key, title, self.dismiss()).enabled(!self.saving);
        if let Some(error) = &self.error {
            content.push(
                label("usage-hub-error", error.clone())
                    .height(44)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        if let (Some(form), Some(catalog)) = (&self.form, &self.catalog) {
            if let Some(choices) = &form.choices {
                content.push(
                    list_box(CHOOSER, "Management key source", choices.clone(), |id| {
                        send(Change::Select(id))
                    })
                    .on_check(|id, _| send(Change::Select(id))),
                );
                content.push(button_back(BACK, "Back").height(34));
                return column(content);
            }
            let mut fields = vec![heading("usage-hub-title", "Add hub").height(32)];
            let mut field = |key, title: &'static str, view: View<Action>| {
                fields.push(label(key, title).height(20));
                fields.push(view.height(34).enabled(!self.saving));
            };
            field(
                "usage-hub-url-label",
                "Hub URL",
                input(URL, "Hub URL", form.url.clone(), |v| send(Change::Url(v))),
            );
            field(
                "usage-hub-label-label",
                "Label (optional)",
                input("usage-hub-label", "Label", form.label.clone(), |v| {
                    send(Change::Label(v))
                }),
            );
            if !catalog.sources.is_empty() {
                let current = form
                    .source
                    .map_or("This device", |i| catalog.sources[i].1.as_str());
                field(
                    "usage-hub-source-label",
                    "Management key source",
                    button(SOURCE, current.to_owned(), send(Change::Choose))
                        .accessibility(format!("Management key source · {current}")),
                );
            }
            if form.source.is_some() {
                field(
                    "usage-hub-key-label",
                    "1Password reference",
                    input(
                        "usage-hub-reference",
                        "1Password reference",
                        form.reference.clone(),
                        |v| send(Change::Reference(v)),
                    ),
                );
            } else {
                field(
                    "usage-hub-key-label",
                    "Management key",
                    secure_input("usage-hub-key", "Management key", self.clear, |v| {
                        send(Change::Token(v))
                    }),
                );
            }
            if !form.url.is_empty() && !(catalog.valid_url)(form.url.trim()) {
                fields.push(
                    label(
                        "usage-hub-hint",
                        "Enter a hub URL without credentials, a query or a fragment.",
                    )
                    .height(44)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
                );
            } else if form.source.is_some() && !(catalog.valid_reference)(form.reference.trim()) {
                fields.push(label("usage-hub-hint", "Use op://vault/item/field").height(24));
            }
            content.push(
                column(fields)
                    .gap(6)
                    .scroll_y_fit("usage-hub-form")
                    .scroll_label("Add hub"),
            );
            content.push(
                row([
                    button_back(CANCEL, "Cancel"),
                    button(
                        "usage-hub-save",
                        if self.saving { "Saving…" } else { "Add hub" },
                        send(Change::Save),
                    )
                    .enabled(!self.saving && form.valid(catalog)),
                ])
                .height(36),
            );
        } else if let Some(id) = self.removal {
            let item = &self.rows.items()[self.rows.position(id).expect("reviewed usage source")];
            let mut text = TextBuffer::default();
            text.push_styled(
                &format!("Remove {}?\n", item.label),
                appearance::theme().heading,
            );
            text.push(item.detail.as_deref().unwrap_or_default());
            text.push("\n\nThis removes the hub and its management key from this computer.");
            content.push(document(
                "usage-hub-review",
                "Review hub removal",
                text.snapshot().start_at_top(true),
            ));
            content.push(
                row([
                    button_back(CANCEL, "Cancel"),
                    button(
                        "usage-hub-remove",
                        if self.saving { "Removing…" } else { "Remove" },
                        send(Change::Delete(id)),
                    )
                    .enabled(!self.saving),
                ])
                .height(36),
            );
        } else {
            content.push(heading("usage-hub-title", "Usage sources").height(32));
            if self.loading {
                content.push(label("usage-hub-progress", "Reading hubs…"));
            } else if self.rows.items().is_empty() {
                content.push(label(
                    "usage-hub-empty",
                    if self.catalog.is_some() {
                        "No usage hubs connected."
                    } else {
                        "Usage hubs unavailable."
                    },
                ));
            } else {
                content.push(
                    list_box(LIST, "Usage hubs", self.rows.clone(), |id| {
                        send(Change::Review(id))
                    })
                    .without_default_selection(),
                );
            }
            content.push(
                row([
                    button_back(BACK, "Back to usage").width(138),
                    button("usage-hub-refresh", "Refresh", send(Change::Refresh))
                        .enabled(!self.loading),
                    button(ADD, "Add hub", send(Change::Add)).enabled(self.catalog.is_some()),
                ])
                .height(36),
            );
        }
        column(content)
    }
}
