use super::{Action, Backend, Context, Event, Sidebar, Tool};
use bruhs_models::{database::*, Uuid};
use peel::{Item, Key, Rows};
use std::{collections::BTreeSet, sync::Arc};

mod form;
mod view;
use form::{Form, Review};

const READ: Key = "database-read";
const SAVE: Key = "database-save";
const CANCEL: Key = "database-cancel";
const CHANGED: &str = "This connection changed. Refresh Databases before continuing.";

pub enum Command {
    List,
    Tables(DatabaseConnection),
    Query(DatabaseQuery),
    Browse(BrowseDatabase),
    Describe(BrowseDatabase),
    Save(SaveDatabase),
    Grant(DatabaseGrant),
    Cancel(Uuid),
}

#[derive(Clone)]
pub enum Reply {
    Connections(Vec<DatabaseConnection>),
    Tables(Vec<DatabaseTable>),
    Rows(DatabaseResult),
    Saved(DatabaseConnection),
    Cancelled,
}

#[derive(Clone, Copy)]
pub(crate) enum Field {
    Name,
    Path,
    Host,
    Port,
    User,
    Database,
    Filter,
    FilterColumn,
    Sort,
    Sql,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Open,
    Files,
    Refresh,
    Cancel,
    Cancelled,
    Loaded(u64, Result<Arc<Reply>, String>),
    Connect(bool),
    Back,
    Select(u64),
    Sql,
    Browse(i8),
    Describe,
    Run,
    Descending,
    Text(Field, String),
    Password(peel::SecretText),
    Provider,
    Review,
    Grant,
    Attach,
    Inspect,
    SelectAll,
    Dismiss,
    Discard,
    Confirm,
}

pub(super) fn edit(e: Edit) -> Action {
    Action::Panel(Event::Database(e))
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Screen {
    #[default]
    Connections,
    Tables,
    Browse,
    Query,
    Results,
}

#[derive(Default)]
struct Filter {
    column: String,
    text: String,
    sort: String,
    descending: bool,
}
#[derive(Default)]
pub(super) struct Browser {
    pub(super) active: bool,
    screen: Screen,
    project: String,
    current: Option<DatabaseConnection>,
    connections: Vec<DatabaseConnection>,
    tables: Vec<DatabaseTable>,
    table: Option<DatabaseTable>,
    filter: Filter,
    sql: String,
    sql_id: u64,
    page: Option<BrowseDatabase>,
    previous: Vec<u64>,
    result: Option<DatabaseResult>,
    source: Screen,
    rows: Rows,
    first: u64,
    selected: BTreeSet<usize>,
    request: Option<Uuid>,
    sequence: u64,
    pending: Option<Arc<()>>,
    error: Option<String>,
    notice: Option<String>,
    form: Option<Form>,
    review: Option<Review>,
}

impl Browser {
    fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn editing(&self) -> bool {
        self.form.is_some() || self.review.is_some()
    }
    fn clear_result(&mut self) {
        self.result = None;
        self.selected.clear();
        self.notice = None;
    }
    fn leave(&mut self) {
        self.current = None;
        self.tables.clear();
        self.table = None;
        self.page = None;
        self.previous.clear();
        self.sql.clear();
        self.sql_id += 1;
        self.filter = Filter::default();
        self.clear_result();
    }
    fn cancel(&mut self, backend: &Arc<dyn Backend>, cx: &mut Context<Action>) {
        self.pending = None;
        cx.cancel(READ);
        if let Some(id) = self.request.take() {
            let backend = backend.clone();
            let project = self.project.clone();
            cx.latest(CANCEL, move || {
                let _ = backend.database(&project, Command::Cancel(id));
                edit(Edit::Cancelled)
            });
        }
    }
    pub(super) fn reset(&mut self, service: Option<&Arc<dyn Backend>>, cx: &mut Context<Action>) {
        if !self.active {
            return;
        }
        if let Some(backend) = service {
            self.cancel(backend, cx);
        }
        *self = Self {
            first: self.first + self.rows.items().len() as u64 + 1,
            sequence: self.sequence + 1,
            sql_id: self.sql_id + 1,
            ..Self::default()
        };
    }
    fn navigate(&mut self, screen: Screen, cx: &mut Context<Action>) {
        self.screen = screen;
        self.error = None;
        self.notice = None;
        self.rebuild();
        cx.focus(match screen {
            Screen::Connections if self.connections.is_empty() => "database-connect",
            Screen::Tables if self.tables.is_empty() => "database-sql",
            Screen::Query => "database-query",
            Screen::Browse => "database-browse",
            Screen::Results if self.rows.items().is_empty() => "database-back",
            _ => "database-list",
        });
    }
    fn select(&mut self, key: u64, cx: &mut Context<Action>) -> Option<Command> {
        let i = usize::try_from(key.checked_sub(self.first)?).ok()?;
        match self.screen {
            Screen::Connections => {
                let c = self.connections.get(i)?.clone();
                self.leave();
                self.current = Some(c.clone());
                self.navigate(Screen::Tables, cx);
                return Some(Command::Tables(c));
            }
            Screen::Tables => {
                self.table = Some(self.tables.get(i)?.clone());
                self.filter = Filter::default();
                self.previous.clear();
                self.page = None;
                self.navigate(Screen::Browse, cx);
            }
            Screen::Results if self.result.as_ref().is_some_and(|r| i < r.rows.len()) => {
                if !self.selected.remove(&i) {
                    self.selected.insert(i);
                }
                self.rebuild();
                cx.select("database-list", self.first + i as u64);
            }
            _ => {}
        }
        None
    }
    fn query(&mut self) -> Option<Command> {
        let c = self.current.as_ref()?;
        if self.screen != Screen::Query {
            return None;
        }
        if self.sql.trim().is_empty() || self.sql.len() > RESULT_BYTES {
            self.error = Some("Enter one read-only query up to 32 KiB.".into());
            return None;
        }
        self.source = Screen::Query;
        self.page = None;
        let q = DatabaseQuery {
            id: c.id,
            revision: c.revision,
            request_id: Uuid::new_v4(),
            sql: self.sql.clone(),
        };
        self.request = Some(q.request_id);
        Some(Command::Query(q))
    }
    fn browse(&mut self, direction: i8, describe: bool) -> Option<Command> {
        let c = self.current.as_ref()?;
        let table = self.table.as_ref()?;
        let f = &self.filter;
        let offset = if direction == 0 && self.screen == Screen::Browse {
            self.previous.clear();
            0
        } else if !describe && self.screen == Screen::Results {
            let page = self.page.as_ref()?;
            if !browse_criteria_match(page, &f.column, &f.text, &f.sort, f.descending) {
                return None;
            }
            match direction {
                -1 => self.previous.pop()?,
                1 => {
                    let next = self
                        .result
                        .as_ref()?
                        .next_offset
                        .filter(|n| *n > page.offset)?;
                    self.previous.push(page.offset);
                    next
                }
                _ => return None,
            }
        } else {
            return None;
        };
        let request = BrowseDatabase {
            id: c.id,
            revision: c.revision,
            request_id: Uuid::new_v4(),
            schema: table.schema.clone(),
            table: table.name.clone(),
            offset,
            sort_column: (!f.sort.is_empty()).then(|| f.sort.clone()),
            descending: f.descending,
            filter_column: (!f.column.is_empty()).then(|| f.column.clone()),
            filter: f.text.clone(),
        };
        self.source = Screen::Browse;
        self.request = Some(request.request_id);
        self.page = (!describe).then(|| request.clone());
        self.screen = Screen::Browse;
        Some(if describe {
            Command::Describe(request)
        } else {
            Command::Browse(request)
        })
    }
    fn apply(&mut self, reply: Reply, cx: &mut Context<Action>) -> Result<Option<Command>, String> {
        match reply {
            Reply::Connections(list) => {
                let mut ids = BTreeSet::new();
                if list
                    .iter()
                    .any(|c| c.project_path != self.project || !ids.insert(c.id))
                {
                    return Err(CHANGED.into());
                }
                self.connections = list;
                self.navigate(Screen::Connections, cx);
            }
            Reply::Tables(tables) => {
                self.tables = tables;
                self.navigate(Screen::Tables, cx);
            }
            Reply::Rows(result) => {
                let c = self.current.as_ref().ok_or(CHANGED)?;
                if result.connection_id != c.id
                    || result.revision != c.revision
                    || result.rows.len() > ROW_LIMIT
                    || result.rows.iter().any(|r| r.len() != result.columns.len())
                {
                    return Err(CHANGED.into());
                }
                self.result = Some(result);
                self.navigate(Screen::Results, cx);
            }
            Reply::Saved(connection) => {
                if connection.project_path != self.project || !self.saved_matches(&connection) {
                    return Err(CHANGED.into());
                }
                self.review = None;
                self.form = None;
                self.connections.retain(|c| c.id != connection.id);
                self.connections.push(connection.clone());
                self.current = Some(connection.clone());
                self.tables.clear();
                self.table = None;
                self.sql.clear();
                self.sql_id += 1;
                self.navigate(Screen::Tables, cx);
                return Ok(Some(Command::Tables(connection)));
            }
            Reply::Cancelled => return Err(CHANGED.into()),
        }
        Ok(None)
    }
    fn input(&mut self, event: Edit, writable: bool, cx: &mut Context<Action>) -> Option<Command> {
        if self.editing() {
            return self.modal(event, writable, cx);
        }
        self.notice = None;
        match event {
            Edit::Open | Edit::Refresh if self.screen == Screen::Connections => {
                self.leave();
                self.connections.clear();
                self.navigate(Screen::Connections, cx);
                return Some(Command::List);
            }
            Edit::Select(i) => return self.select(i, cx),
            Edit::Back => {
                let screen = match self.screen {
                    Screen::Tables => {
                        self.leave();
                        Screen::Connections
                    }
                    Screen::Results => {
                        self.clear_result();
                        self.source
                    }
                    Screen::Browse | Screen::Query => Screen::Tables,
                    Screen::Connections => return None,
                };
                self.navigate(screen, cx);
            }
            Edit::Sql if self.screen == Screen::Tables => self.navigate(Screen::Query, cx),
            Edit::Run => return self.query(),
            Edit::Browse(n) => return self.browse(n, false),
            Edit::Describe => return self.browse(0, true),
            Edit::Descending if self.screen == Screen::Browse => {
                self.filter.descending = !self.filter.descending
            }
            Edit::Text(Field::Sql, text) if self.screen == Screen::Query => self.sql = text,
            Edit::Text(field, text) if self.screen == Screen::Browse => match field {
                Field::Filter => self.filter.text = text,
                Field::FilterColumn => self.filter.column = text,
                Field::Sort => self.filter.sort = text,
                _ => {}
            },
            Edit::Connect(new) if writable => self.connect(new, cx),
            Edit::Grant if writable && self.screen == Screen::Tables => {
                let c = self.current.as_ref()?;
                self.review = Some(Review::Grant(DatabaseGrant {
                    id: c.id,
                    expected_revision: c.revision,
                    enabled: !c.agent_access,
                }));
                cx.focus("database-dismiss");
            }
            Edit::SelectAll if self.screen == Screen::Results => {
                let count = self.result.as_ref()?.rows.len();
                if count == self.selected.len() {
                    self.selected.clear();
                } else {
                    self.selected = (0..count).collect();
                }
                self.rebuild();
            }
            Edit::Inspect if self.screen == Screen::Results && self.selected.len() == 1 => {
                let result = self.result.as_ref()?;
                let cells = result.rows.get(*self.selected.first()?)?;
                let mut text = peel::TextBuffer::default();
                for (col, value) in result.columns.iter().zip(cells) {
                    text.push_styled(
                        &format!("{} · {}\n", col.name, col.data_type),
                        crate::appearance::theme().secondary,
                    );
                    text.push(match value.as_deref() {
                        None => "NULL",
                        Some("") => "Empty string",
                        Some(v) => v,
                    });
                    text.push("\n\n");
                }
                self.review = Some(Review::Details(text.snapshot().start_at_top(true)));
                cx.focus("database-dismiss");
            }
            Edit::Attach if writable && self.screen == Screen::Results => {
                let text = selected_result_text(
                    self.result.as_ref()?,
                    &self.selected.iter().copied().collect::<Vec<_>>(),
                )
                .ok()?;
                self.review = Some(Review::Attach(text));
                cx.focus("database-dismiss");
            }
            _ => {}
        }
        None
    }
}

impl Sidebar {
    pub(super) fn project_data_writable(&self) -> bool {
        self.live.as_ref().is_some_and(|l| !l.read_only_store())
            && (!self.dock.library.available() || self.dock.library.writable)
    }
    pub(super) fn database_event(
        &mut self,
        event: Edit,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        if !self.panel.open
            || self.panel.active != Tool::Files
            || !service.supports_databases()
            || self.panel.root.is_none()
        {
            return;
        }
        let writable = self.project_data_writable();
        let project = self.panel.checkout.clone();
        let db = &mut self.panel.database;
        if matches!(event, Edit::Open) && !db.active {
            cx.cancel(super::READ);
            self.panel.api.hide(Some(&service), cx);
            db.active = true;
            db.project.clone_from(&project);
        } else if !db.active || db.project != project || matches!(event, Edit::Open) {
            return;
        }
        if matches!(event, Edit::Files) && !db.editing() {
            self.read_panel(cx);
            return;
        }
        let command = match event {
            Edit::Loaded(seq, reply) if seq == db.sequence && db.busy() => {
                db.pending = None;
                db.request = None;
                let result = reply.map(Arc::unwrap_or_clone);
                if matches!(db.review, Some(Review::Attach(_))) {
                    let Some(Review::Attach(text)) = db.review.take() else {
                        return;
                    };
                    let valid = match result {
                        Ok(Reply::Connections(list)) => db.current.as_ref().is_some_and(|c| {
                            list.iter().filter(|r| r.id == c.id).eq(std::iter::once(c))
                        }),
                        _ => false,
                    };
                    if !valid || !writable {
                        db.error = Some(CHANGED.into());
                        return;
                    }
                    db.selected.clear();
                    db.rebuild();
                    db.notice = Some("Selected rows added to your draft.".into());
                    let mut draft = self.threads[&self.current].draft.clone();
                    if !draft.is_empty() {
                        draft.push_str("\n\n");
                    }
                    draft.push_str(&text);
                    self.edit_draft(draft, None, cx);
                    if self.panel.overlay {
                        self.close_panel(cx);
                    }
                    cx.focus("draft");
                    return;
                }
                match result.and_then(|r| db.apply(r, cx)) {
                    Ok(request) => request,
                    Err(e) => {
                        db.error = Some(e);
                        db.review = None;
                        db.clear_result();
                        None
                    }
                }
            }
            Edit::Loaded(..) | Edit::Cancelled => None,
            Edit::Cancel if db.request.is_some() => {
                db.cancel(&service, cx);
                db.notice = Some("Query cancelled.".into());
                None
            }
            _ if db.busy() => None,
            _ => db.input(event, writable, cx),
        };
        let Some(request) = command else { return };
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        db.pending = Some(owner);
        db.sequence += 1;
        let seq = db.sequence;
        db.error = None;
        if !matches!(db.review, Some(Review::Attach(_))) {
            db.clear_result();
        }
        let write = matches!(request, Command::Save(_) | Command::Grant(_));
        let checkout = self.file_checkout();
        let work = move || {
            let result = checkout.and_then(|checkout| {
                let root = checkout.trusted_root()?;
                if pending.upgrade().is_none() || root != project {
                    return Err(CHANGED.into());
                }
                service.database(root, request)
            });
            edit(Edit::Loaded(seq, result.map(Arc::new)))
        };
        if write {
            if !cx.submit(SAVE, work) {
                let db = &mut self.panel.database;
                db.pending = None;
                db.review = None;
                db.error = Some("Another connection change is still saving.".into());
            }
        } else {
            cx.latest(READ, work);
        }
    }
}
