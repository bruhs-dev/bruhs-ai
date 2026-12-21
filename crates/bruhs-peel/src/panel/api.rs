use super::{Action, Backend, Context, Event, Sidebar, Tool};
use bruhs_models::{api_client::*, secrets::review_text, Uuid};
use peel::{Item, Key, Rows, SecretText, TextBuffer, TextSnapshot};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

mod draft;
mod view;
use draft::{Draft, Plan};

const READ: Key = "api-read";
const WRITE: Key = "api-save";
const CANCEL: Key = "api-cancel";
const STALE: &str = "The request or project changed. Refresh before trying again.";
const UNCERTAIN: &str =
    "Cancelled locally. The remote service may already have received this request.";
const LIST: Key = "api-list";

pub enum Command {
    Load,
    Proposals,
    Save(SaveApiCollection),
    Credential { name: String, value: SecretText },
    Execute(ApiExecution),
    Decide(ApiProposalDecision),
    Cancel(Uuid),
}
#[derive(Clone)]
pub enum Reply {
    Loaded(ApiCollectionSnapshot, Vec<ApiProposal>),
    Proposals(Vec<ApiProposal>),
    Saved(ApiCollectionSnapshot),
    CredentialSaved,
    Sent(ApiResponse),
    Decided(Box<ApiProposal>),
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Tab {
    #[default]
    Request,
    Saved,
    Approvals,
    Response,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Part {
    #[default]
    Headers,
    Body,
    Values,
    Secrets,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Display {
    #[cfg_attr(target_os = "macos", default)]
    Json,
    #[cfg_attr(not(target_os = "macos"), default)]
    Body,
    Headers,
}

#[derive(Clone, Copy)]
pub(crate) enum Field {
    Name,
    Method,
    Url,
    Content,
    Curl,
    Credential,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Open,
    Files,
    Refresh,
    Poll,
    New,
    Tab(Tab),
    Part(Part),
    Display(Display),
    Select(u64),
    Text(Field, String),
    Secret(SecretText),
    Save,
    Send,
    Credential,
    Import,
    Attach,
    Confirm,
    Decline,
    Dismiss,
    Cancel,
    Cancelled,
    AttachChecked(u64, Result<String, String>),
    Loaded(u64, Result<Arc<Reply>, String>),
}
pub(super) fn edit(e: Edit) -> Action {
    Action::Panel(Event::Api(e))
}

#[derive(Default)]
pub(super) struct Client {
    pub(super) active: bool,
    project: String,
    thread: u64,
    revision: u64,
    tab: Tab,
    part: Part,
    display: Display,
    draft: Draft,
    snapshot: Option<ApiCollectionSnapshot>,
    proposals: Vec<ApiProposal>,
    response: Option<ApiResponse>,
    expanded: BTreeSet<String>,
    lines: Vec<JsonTreeLine>,
    detail: Option<TextSnapshot>,
    rows: Rows,
    first: u64,
    plan: Option<Plan>,
    pending: Option<Arc<()>>,
    in_flight: Option<Uuid>,
    error: Option<String>,
    notice: Option<String>,
    editor_id: u64,
}
impl Client {
    pub(super) fn editing(&self) -> bool {
        self.plan.is_some()
    }
    fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn cancel(&mut self, service: &Arc<dyn Backend>, cx: &mut Context<Action>) {
        cx.cancel(READ);
        self.pending = None;
        if let Some(id) = self.in_flight.take() {
            self.notice = Some(UNCERTAIN.into());
            let project = self.project.clone();
            let service = service.clone();
            cx.latest(CANCEL, move || {
                let _ = service.api(&project, Command::Cancel(id));
                edit(Edit::Cancelled)
            });
        }
    }
    pub(super) fn hide(&mut self, service: Option<&Arc<dyn Backend>>, cx: &mut Context<Action>) {
        if !self.active {
            return;
        }
        if let Some(service) = service {
            self.cancel(service, cx);
        }
        self.plan = None;
        self.active = false;
    }
    fn show(&mut self, project: &str, thread: u64, cx: &mut Context<Action>) -> Option<Command> {
        if self.project != project || self.thread != thread {
            *self = Self {
                project: project.to_owned(),
                thread,
                revision: self.revision + 1,
                editor_id: self.editor_id + 1,
                first: self.first + self.rows.items().len() as u64 + 1,
                ..Self::default()
            };
        }
        self.active = true;
        if self.snapshot.is_none() && !self.draft.dirty {
            Some(Command::Load)
        } else {
            self.navigate(self.tab, cx);
            Some(Command::Proposals)
        }
    }
    fn choose(&mut self, request: ApiRequest, dirty: bool, cx: &mut Context<Action>) {
        if !dirty {
            let environment = self.snapshot.as_ref().map(|s| &s.collection.environment);
            self.draft.values = environment
                .map(|e| format_values(&e.values))
                .unwrap_or_default();
            self.draft.secrets = environment
                .map(|e| format_values(&e.secrets))
                .unwrap_or_default();
        }
        self.draft.headers = format_headers(&request.headers);
        self.draft.request = request;
        self.draft.dirty = dirty;
        self.part = Part::Headers;
        self.editor_id += 1;
        self.response = None;
        self.detail = None;
        self.navigate(Tab::Request, cx);
    }
    fn navigate(&mut self, tab: Tab, cx: &mut Context<Action>) {
        self.tab = tab;
        self.error = None;
        self.rebuild();
        cx.focus(match tab {
            Tab::Request => "api-url",
            Tab::Response if self.display != Display::Json => "api-response",
            Tab::Response if self.rows.items().is_empty() => "api-response-body",
            Tab::Saved if self.rows.items().is_empty() => "api-collection",
            Tab::Approvals if self.rows.items().is_empty() => "api-poll",
            _ => LIST,
        });
    }
    fn rebuild(&mut self) {
        self.first += self.rows.items().len() as u64 + 1;
        self.lines.clear();
        let mut items = Vec::new();
        match self.tab {
            Tab::Request => {}
            Tab::Saved => {
                if let Some(snapshot) = &self.snapshot {
                    for (i, r) in snapshot.collection.requests.iter().enumerate() {
                        items.push(
                            Item::new(self.first + i as u64, r.name.as_str())
                                .detail(r.url.as_str())
                                .trailing(r.method.as_str()),
                        );
                    }
                }
            }
            Tab::Approvals => {
                for (i, p) in self.proposals.iter().enumerate() {
                    let status = match p.state {
                        ApiProposalState::Pending => "Review",
                        ApiProposalState::Running => "Running",
                        ApiProposalState::Finished { .. } => "Finished",
                        ApiProposalState::Declined => "Declined",
                        ApiProposalState::Failed { .. } => "Failed",
                    };
                    items.push(
                        Item::new(
                            self.first + i as u64,
                            format!("{} {}", p.request.method, p.request.name),
                        )
                        .detail(p.destination.as_str())
                        .trailing(status),
                    );
                }
            }
            Tab::Response => {
                if let Some(response) = &self.response {
                    match self.display {
                        Display::Json => match json_tree_lines(&response.body, &self.expanded) {
                            Ok(lines) => {
                                for (i, line) in lines.iter().enumerate() {
                                    let prefix = if !line.expandable {
                                        "  ".to_string()
                                    } else if line.expanded {
                                        "▾ ".into()
                                    } else {
                                        "▸ ".into()
                                    };
                                    let item = Item::new(
                                        self.first + i as u64,
                                        format!(
                                            "{}{prefix}{}",
                                            "  ".repeat(line.depth.min(12)),
                                            line.text
                                        ),
                                    )
                                    .tooltip(line.text.as_str());
                                    items.push(if cfg!(target_os = "macos") && line.expandable {
                                        item.trailing(if line.expanded {
                                            "Expanded"
                                        } else {
                                            "Collapsed"
                                        })
                                    } else {
                                        item
                                    });
                                }
                                self.lines = lines;
                            }
                            Err(e) => self.error = Some(e),
                        },
                        Display::Body | Display::Headers => {
                            let mut text = TextBuffer::default();
                            if self.display == Display::Body {
                                text.push(&response.body);
                            } else {
                                text.push(&format_headers(&response.headers));
                            }
                            self.detail = Some(text.snapshot().start_at_top(true));
                        }
                    }
                }
            }
        }
        let rows = Rows::new(items).expect("unique project API rows");
        self.rows = if self.tab == Tab::Response {
            rows.with_tooltips().with_cells(
                if cfg!(target_os = "macos") { 28 } else { 32 },
                |item, theme| {
                    peel::label("api-json-row", item.label.as_ref())
                        .control_style(peel::ControlStyle {
                            text: theme.body,
                            ..Default::default()
                        })
                        .padding_xy(10, 6)
                },
            )
        } else {
            super::file::data_rows(rows)
        };
    }
    fn replace(&mut self, next: Option<ApiRequest>, cx: &mut Context<Action>) -> Option<Command> {
        if self.draft.dirty {
            self.plan = Some(Plan::Replace(next));
            cx.focus("api-dismiss");
        } else if let Some(request) = next {
            self.choose(request, false, cx);
        } else {
            return Some(Command::Load);
        }
        None
    }
    fn select(&mut self, key: u64, cx: &mut Context<Action>) -> Option<Command> {
        let i = usize::try_from(key.checked_sub(self.first)?).ok()?;
        match self.tab {
            Tab::Saved => {
                let request = self.snapshot.as_ref()?.collection.requests.get(i)?.clone();
                return self.replace(Some(request), cx);
            }
            Tab::Approvals => {
                let p = self.proposals.get(i)?;
                match &p.state {
                    ApiProposalState::Pending => {
                        self.plan = Some(Plan::Decision(Box::new(p.clone())));
                        cx.focus("api-dismiss");
                    }
                    ApiProposalState::Finished { response } if response.request_id == p.id => {
                        self.display(response.clone(), cx)
                    }
                    ApiProposalState::Running => {
                        self.notice = Some("Request in progress. Refresh to check again.".into())
                    }
                    ApiProposalState::Declined => self.notice = Some("Request declined.".into()),
                    _ => self.error = Some("Request failed. Review the originating thread.".into()),
                }
            }
            Tab::Response if self.display == Display::Json => {
                let line = self.lines.get(i)?;
                if line.expandable {
                    if !self.expanded.remove(&line.pointer) {
                        self.expanded.insert(line.pointer.clone());
                    }
                    self.rebuild();
                    cx.select(LIST, self.first + i as u64);
                }
            }
            _ => {}
        }
        None
    }
    fn display(&mut self, response: ApiResponse, cx: &mut Context<Action>) {
        self.response = Some(response);
        self.expanded = BTreeSet::from([String::new()]);
        if !cfg!(target_os = "macos") {
            self.display = Display::Body;
        }
        self.navigate(Tab::Response, cx);
    }
    fn proposals(&mut self, list: Vec<ApiProposal>) -> Result<(), String> {
        let mut ids = HashSet::new();
        if list
            .iter()
            .any(|p| p.project_path != self.project || !ids.insert(p.id))
        {
            return Err(STALE.into());
        }
        self.proposals = list;
        Ok(())
    }
    fn apply(&mut self, response: Reply, cx: &mut Context<Action>) -> Result<(), String> {
        match response {
            Reply::Loaded(snapshot, list) => {
                self.proposals(list)?;
                let mut ids = HashSet::new();
                if snapshot.collection.version != 1
                    || snapshot
                        .collection
                        .requests
                        .iter()
                        .any(|r| !ids.insert(r.id))
                {
                    return Err("Invalid or unsupported API collection.".into());
                }
                let first = snapshot
                    .collection
                    .requests
                    .first()
                    .cloned()
                    .unwrap_or_default();
                self.snapshot = Some(snapshot);
                self.choose(first, false, cx);
            }
            Reply::Proposals(list) => {
                self.proposals(list)?;
                if self.tab == Tab::Approvals {
                    self.navigate(Tab::Approvals, cx);
                }
            }
            Reply::Saved(snapshot) => {
                if Some(&snapshot.collection)
                    != self.draft.collection(self.snapshot.as_ref()).ok().as_ref()
                {
                    return Err(STALE.into());
                }
                self.snapshot = Some(snapshot);
                self.draft.dirty = false;
                self.notice = Some(format!("Saved {COLLECTION_FILE}. Review the project diff."));
                cx.focus("api-save");
            }
            Reply::CredentialSaved => {
                self.notice =
                    Some("Credential saved. Add its name under Keychain references.".into());
                cx.focus("api-credential");
            }
            Reply::Sent(response) if Some(response.request_id) == self.in_flight => {
                self.display(response, cx)
            }
            Reply::Decided(proposal) => {
                let existing = self
                    .proposals
                    .iter_mut()
                    .find(|p| p.id == proposal.id)
                    .ok_or(STALE)?;
                if existing.project_path != proposal.project_path
                    || existing.request != proposal.request
                    || existing.destination != proposal.destination
                    || existing.environment != proposal.environment
                    || existing.thread_id != proposal.thread_id
                {
                    return Err(STALE.into());
                }
                *existing = *proposal.clone();
                self.rebuild();
                match proposal.state {
                    ApiProposalState::Finished { response }
                        if Some(response.request_id) == self.in_flight
                            && response.request_id == proposal.id =>
                    {
                        self.display(response, cx);
                        self.notice =
                            Some("Approved response is available to the requesting turn.".into());
                    }
                    ApiProposalState::Declined => {
                        self.notice = Some("Declined. Nothing sent.".into())
                    }
                    _ => {
                        return Err(
                            "Couldn’t confirm completion. Refresh approvals before retrying."
                                .into(),
                        )
                    }
                }
            }
            _ => return Err(STALE.into()),
        }
        Ok(())
    }
    fn input(&mut self, event: Edit, writable: bool, cx: &mut Context<Action>) -> Option<Command> {
        if self.plan.is_some() {
            return self.modal(event, writable, cx);
        }
        self.notice = None;
        self.error = None;
        match event {
            Edit::Tab(tab) if tab != Tab::Response || self.response.is_some() => {
                self.navigate(tab, cx);
                if tab == Tab::Approvals {
                    return Some(Command::Proposals);
                }
            }
            Edit::Part(part) => {
                self.part = part;
                self.editor_id += 1;
                cx.focus("api-content");
            }
            Edit::Display(display) if self.response.is_some() => {
                self.display = display;
                if cfg!(target_os = "macos") && self.tab == Tab::Response {
                    self.rebuild();
                    cx.focus(match display {
                        Display::Json => "api-json",
                        Display::Body => "api-response-body",
                        Display::Headers => "api-response-headers",
                    });
                } else {
                    self.navigate(Tab::Response, cx);
                }
            }
            Edit::Select(key) => return self.select(key, cx),
            Edit::Poll => return Some(Command::Proposals),
            Edit::Refresh => return self.replace(None, cx),
            _ if !writable => {}
            Edit::Text(field, text) if self.tab == Tab::Request => {
                self.draft.change(self.part, field, text)
            }
            Edit::New => return self.replace(Some(ApiRequest::default()), cx),
            Edit::Import => {
                self.plan = Some(Plan::Import(String::new()));
                self.editor_id += 1;
                cx.focus("api-curl");
            }
            Edit::Credential => {
                self.plan = Some(Plan::Credential {
                    key: String::new(),
                    value: SecretText::default(),
                    review: false,
                });
                cx.focus("api-credential-name");
            }
            Edit::Save | Edit::Send | Edit::Attach => match self.prepare(event) {
                Ok(plan) => {
                    self.plan = Some(plan);
                    cx.focus("api-dismiss");
                }
                Err(e) => self.error = Some(e),
            },
            _ => {}
        }
        None
    }
}

impl Sidebar {
    pub(super) fn api_event(
        &mut self,
        event: Edit,
        backend: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        if !self.panel.open
            || self.panel.active != Tool::Files
            || self.panel.root.is_none()
            || !backend.supports_api()
        {
            return;
        }
        let project = self.panel.checkout.clone();
        let thread = self.threads[&self.current].key;
        let writable = self.project_data_writable();
        let p = &mut self.panel;
        let api = &mut p.api;
        let command = if matches!(event, Edit::Open) && !api.active {
            cx.cancel(super::READ);
            p.database.reset(Some(&backend), cx);
            api.show(&project, thread, cx)
        } else {
            if !api.active || api.thread != thread || api.project != project {
                return;
            }
            match event {
                Edit::Files if !api.editing() => {
                    self.read_panel(cx);
                    return;
                }
                Edit::Loaded(seq, result) if api.busy() && api.revision == seq => {
                    api.pending = None;
                    if let Err(error) =
                        result.and_then(|reply| api.apply(Arc::unwrap_or_clone(reply), cx))
                    {
                        api.error = Some(error);
                    }
                    api.in_flight = None;
                    return;
                }
                Edit::AttachChecked(seq, result) if api.busy() && api.revision == seq => {
                    api.pending = None;
                    let Ok(text) = result else {
                        api.error = result.err();
                        return;
                    };
                    if !writable {
                        api.error = Some("The workspace is now read-only.".into());
                        return;
                    }
                    let mut message = self.threads[&self.current].draft.clone();
                    if !message.is_empty() {
                        message.push_str("\n\n");
                    }
                    message.push_str(&text);
                    api.notice = Some("API response added to the unsent draft.".into());
                    self.edit_draft(message, None, cx);
                    if self.panel.overlay {
                        self.close_panel(cx);
                    }
                    cx.focus("draft");
                    return;
                }
                Edit::Loaded(..) | Edit::Cancelled | Edit::AttachChecked(..) => return,
                Edit::Cancel if api.in_flight.is_some() => {
                    api.cancel(&backend, cx);
                    return;
                }
                _ if api.busy() => return,
                Edit::Confirm if writable && matches!(api.plan, Some(Plan::Attach(_))) => {
                    let Some(Plan::Attach(text)) = api.plan.take() else {
                        return;
                    };
                    api.pending = Some(Arc::new(()));
                    api.revision += 1;
                    let sequence = api.revision;
                    let checkout = self.file_checkout();
                    cx.latest(READ, move || {
                        let result = checkout.and_then(|checkout| {
                            if checkout.trusted_root()? != project {
                                return Err(STALE.into());
                            }
                            Ok(text)
                        });
                        edit(Edit::AttachChecked(sequence, result))
                    });
                    return;
                }
                _ => api.input(event, writable, cx),
            }
        };
        let Some(command) = command else { return };
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        api.pending = Some(owner);
        api.revision += 1;
        let rev = api.revision;
        let write = matches!(command, Command::Save(_) | Command::Credential { .. });
        let original = if let Command::Decide(ref decision) = command {
            api.proposals.iter().find(|p| p.id == decision.id).cloned()
        } else {
            None
        };
        api.in_flight = match &command {
            Command::Execute(e) => Some(e.request_id),
            Command::Decide(d) if d.approve => Some(d.id),
            _ => None,
        };
        if api.in_flight.is_some() {
            api.response = None;
            api.detail = None;
        }
        let checkout = self.file_checkout();
        let work = move || {
            let response = checkout.and_then(|checkout| {
                let root = checkout.trusted_root()?;
                if pending.upgrade().is_none() || project != root {
                    return Err(STALE.into());
                }
                if let Command::Decide(d) = &command {
                    let Reply::Proposals(list) = backend.api(root, Command::Proposals)? else {
                        return Err(STALE.into());
                    };
                    let mut matching = list.iter().filter(|p| p.id == d.id);
                    let Some(proposal) = matching.next() else {
                        return Err(STALE.into());
                    };
                    if Some(proposal) != original.as_ref()
                        || matching.next().is_some()
                        || proposal.project_path != root
                        || proposal.state != ApiProposalState::Pending
                        || checkout.trusted_root()? != root
                        || pending.upgrade().is_none()
                    {
                        return Err(STALE.into());
                    }
                }
                backend.api(root, command)
            });
            edit(Edit::Loaded(rev, response.map(Arc::new)))
        };
        if write {
            if !cx.submit(WRITE, work) {
                self.panel.api.pending = None;
                self.panel.api.error = Some("A change is still being saved.".into());
            }
        } else {
            cx.latest(READ, work);
        }
    }
}
