use super::*;
use bruhs_models::LifeContext;

mod finance;
mod health;
mod inspected;
mod ledger;
mod observations;
mod storage;
pub(super) use storage::validate as validate_records;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
enum Kind {
    Account,
    #[default]
    Spend,
    Budget,
    Income,
    Holding,
    Csv,
    Workout,
    Sleep,
    Recovery,
    Habit,
}

struct Summary {
    line: String,
    values: [String; 3],
}

struct Field {
    caption: Option<&'static str>,
    label: &'static str,
    placeholder: &'static str,
}

struct Form {
    title: &'static str,
    submit: &'static str,
    fields: &'static [Field],
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Operation {
    DeleteAccount(String),
    DeleteTransaction(String),
    ToggleHabit { id: String, done: bool },
    Dismiss(String),
}

struct Record {
    title: String,
    detail: String,
    operation: Option<Operation>,
}

use bruhs_models::EpochMs;
use peel::{ButtonBinding, TextBuffer, TextSnapshot};
use std::{collections::HashMap, path::Path, sync::Arc};

mod update;
mod view;

const READ: Key = "life-read";
const CSV_HELP: &str =
    "Paste local rows as merchant, category, signed amount, optional note. Nothing is uploaded.";
const FIRST: Key = "life-first";
const INPUTS: [Key; 3] = [FIRST, "life-second", "life-third"];
const LIST: Key = "life-records";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Panel {
    #[default]
    Entries,
    Privacy,
    Insights,
    Providers,
}

impl Kind {
    fn finance(self) -> bool {
        matches!(
            self,
            Self::Account | Self::Spend | Self::Budget | Self::Income | Self::Holding | Self::Csv
        )
    }
    fn form(self) -> Form {
        if self.finance() {
            finance::form(self)
        } else {
            health::form(self)
        }
    }
}

#[derive(Clone)]
enum Mutation {
    Add(Kind, Vec<String>),
    Apply(Operation),
    Access { finance: bool },
    Amounts,
}

impl Mutation {
    fn change(self, data: &mut LifeContext, now: i64) -> Result<String, String> {
        match self {
            Self::Add(kind, values) => {
                return if kind.finance() {
                    finance::add(data, kind, &values, now)
                } else {
                    health::add(data, kind, &values, now)
                }
            }
            Self::Apply(Operation::Dismiss(id)) => data.dismiss_insight(id),
            Self::Apply(op @ Operation::ToggleHabit { .. }) => health::apply(data, &op, now)?,
            Self::Apply(op) => finance::apply(data, &op, now)?,
            Self::Access { finance: true } => {
                let privacy = &mut data.finance.privacy;
                privacy.allow_agent_context = !privacy.allow_agent_context;
                privacy.reveal_exact_amounts_to_agent = false;
                data.finance.updated_at_ms = now;
            }
            Self::Access { finance: false } => {
                let privacy = &mut data.health.privacy;
                privacy.allow_agent_context = !privacy.allow_agent_context;
                data.health.updated_at_ms = now;
            }
            Self::Amounts => {
                let privacy = &mut data.finance.privacy;
                if !privacy.allow_agent_context {
                    return Err("Enable finance access first.".into());
                }
                privacy.reveal_exact_amounts_to_agent = !privacy.reveal_exact_amounts_to_agent;
                data.finance.updated_at_ms = now;
            }
        }
        Ok(String::new())
    }
}

type Saved = Result<(Arc<LifeContext>, String), String>;

#[derive(Clone)]
pub(crate) struct Edit(Command);

#[derive(Clone)]
enum Command {
    Refresh,
    DismissNotice(ButtonBinding),
    ReviewObservation(u64),
    Loaded(Option<Arc<LifeContext>>),
    Section(Kind),
    Primary(ButtonBinding),
    Row(ButtonBinding, u64, Key),
    Panel(Panel),
    Field(usize, String),
    PeerField(usize, String),
    CardField(Kind, usize, String),
    PeerSave(ButtonBinding),
    PeerSelect(u64),
    Focus(Key),
    Select(u64),
    Save(ButtonBinding, Change),
    Saved(Change, Saved),
    Ask,
    Prepared(String, Result<String, String>),
}

#[derive(Clone, Copy)]
enum Change {
    Add(Kind),
    Selected,
    Delete(u64),
    DismissObservation(u64),
    Access,
    Amounts,
}

fn edit(cmd: Command) -> Action {
    action(Event::Life(Edit(cmd)))
}

#[derive(Default, PartialEq, Eq)]
enum Pending {
    #[default]
    Idle,
    Loading,
    Preparing,
    Saving,
}

#[derive(Default)]
pub(crate) struct Life {
    data: Option<Arc<LifeContext>>,
    kind: Kind,
    panel: Panel,
    drafts: HashMap<Kind, Vec<String>>,
    pending: Pending,
    notice: String,
    notice_binding: ButtonBinding,
    notice_origin: Key,
    observations: Option<Box<observations::Observations>>,
    binding: ButtonBinding,
    records: Vec<Record>,
    rows: Rows,
    peer: ledger::Peer,
    holdings: Option<TextSnapshot>,
    first: u64,
    selected: Option<usize>,
    summary: Option<TextSnapshot>,
    metrics: Option<[String; 3]>,
    detail: Option<TextSnapshot>,
}

impl Life {
    fn ready(&self) -> bool {
        self.pending == Pending::Idle && self.data.is_some()
    }

    pub(crate) fn leave(&mut self, cx: &mut Context<Action>) {
        cx.cancel(READ);
        if self.pending != Pending::Saving {
            self.pending = Pending::Idle;
            self.discard_view();
        }
    }

    fn advance_rows(&mut self) {
        let extra = self.observations.take().map_or(0, |o| o.rows.items().len());
        self.first += u64::try_from(self.records.len() + self.peer.records.len() + extra)
            .expect("Life record count")
            + 1;
    }

    fn discard_view(&mut self) {
        self.advance_rows();
        self.data = None;
        self.records = Vec::new();
        self.rows = Rows::default();
        self.peer = ledger::Peer::default();
        self.holdings = None;
        self.summary = None;
        self.metrics = None;
        self.detail = None;
        self.selected = None;
        self.binding = ButtonBinding::default();
    }

    fn load(&mut self, path: &Path, cx: &mut Context<Action>) {
        self.pending = Pending::Loading;
        self.notice.clear();
        self.discard_view();
        let path = path.to_owned();
        cx.latest(READ, move || {
            edit(Command::Loaded(storage::read(&path).ok().map(Arc::new)))
        });
        cx.focus("life-chat");
    }

    fn write(&mut self, path: &Path, change: Change, cx: &mut Context<Action>) {
        let Some(before) = self.data.clone() else {
            return;
        };
        let mutation = match (change, self.panel) {
            (Change::Add(kind), Panel::Entries) if self.accepts_entry(kind) => {
                Mutation::Add(kind, self.drafts.get(&kind).cloned().unwrap_or_default())
            }
            (Change::Delete(id), Panel::Entries) if self.ledger() => {
                let Some(op) = self.deletion(id) else { return };
                Mutation::Apply(op)
            }
            (Change::DismissObservation(id), Panel::Entries) if self.ledger() => {
                let Some(item) = self.observations.as_ref().and_then(|rows| rows.get(id)) else {
                    return;
                };
                Mutation::Apply(Operation::Dismiss(item.id.clone()))
            }
            (Change::Selected, _) => {
                let Some(op) = self
                    .selected
                    .and_then(|i| self.records.get(i)?.operation.clone())
                else {
                    return;
                };
                Mutation::Apply(op)
            }
            (Change::Access, panel) if panel == Panel::Privacy || cfg!(target_os = "macos") => {
                Mutation::Access {
                    finance: self.kind.finance(),
                }
            }
            (Change::Amounts, panel)
                if self.kind.finance()
                    && (panel == Panel::Privacy || cfg!(target_os = "macos")) =>
            {
                Mutation::Amounts
            }
            _ => return,
        };
        let path = path.to_owned();
        let now = EpochMs::now().as_millis();
        if cx.submit("life-save", move || {
            let result = (|| {
                let mut next = (*before).clone();
                let notice = mutation.change(&mut next, now)?;
                storage::save(&path, &before, &next).map_err(|e| {
                    match e {
                        bruhs_os::state_file::SaveError::Conflict => {
                            "The workspace changed. Refresh before saving again."
                        }
                        _ => "Couldn’t confirm the save. Refresh and check your records.",
                    }
                    .to_owned()
                })?;
                Ok((Arc::new(next), notice))
            })();
            edit(Command::Saved(change, result))
        }) {
            self.pending = Pending::Saving;
            if !matches!(change, Change::DismissObservation(_)) {
                self.notice.clear();
            }
            self.binding = ButtonBinding::default();
        }
    }

    fn select(&mut self, id: u64) {
        let Some(i) = id
            .checked_sub(self.first)
            .and_then(|n| usize::try_from(n).ok())
        else {
            return;
        };
        let Some(record) = self.records.get(i) else {
            return;
        };
        self.selected = Some(i);
        self.binding = ButtonBinding::default();
        let mut text = TextBuffer::default();
        text.push(&record.title);
        if !record.detail.is_empty() {
            text.push("\n");
            text.push(&record.detail);
        }
        self.detail = Some(text.snapshot().start_at_top(true));
    }
}

impl Sidebar {
    pub(crate) fn open_life(&mut self, cx: &mut Context<Action>) {
        let Some(path) = self.dock.library.source.clone() else {
            return;
        };
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        if self.dock.page != Page::Life {
            self.dock.page = Page::Life;
            if self.dock.life.pending != Pending::Saving {
                self.dock.life.load(&path, cx);
            }
        } else {
            cx.focus("life-refresh");
        }
    }

    fn life_tasks(&self) -> Vec<bruhs_models::WorkItem> {
        self.dock
            .board
            .items
            .iter()
            .map(|task| task.planning_record())
            .collect()
    }

    fn show_life_records(&mut self) {
        let now = EpochMs::now().as_millis();
        let life = &self.dock.life;
        let Some(data) = life.data.clone() else {
            return;
        };
        let finance = life.kind.finance();
        let records = match life.panel {
            Panel::Entries if finance => finance::records(&data, life.kind, now),
            Panel::Entries => health::records(&data, life.kind, now),
            Panel::Insights => data
                .insights(&self.life_tasks(), now)
                .into_iter()
                .map(|i| Record {
                    title: i.title,
                    detail: format!(
                        "{}\nEvidence: {}\n{}",
                        i.suggestion, i.evidence, i.disclaimer
                    ),
                    operation: Some(Operation::Dismiss(i.id)),
                })
                .collect(),
            Panel::Providers => {
                let providers = if finance {
                    bruhs_models::finance_provider_adapters()
                } else {
                    bruhs_models::health_provider_adapters()
                };
                providers
                    .into_iter()
                    .map(|p| Record {
                        title: format!("{} ({:?})", p.name, p.status),
                        detail: format!("{}\n{}", p.capabilities.join(", "), p.privacy_note),
                        operation: None,
                    })
                    .collect()
            }
            Panel::Privacy => Vec::new(),
        };
        let observations = if life.ledger() && self.dock.library.writable {
            data.insights(&self.life_tasks(), now)
        } else {
            Vec::new()
        };
        let life = &mut self.dock.life;
        life.advance_rows();
        let ledger = life.ledger();
        let writable = self.dock.library.writable;
        let rows = Rows::new((life.first..).zip(&records).map(|(id, item)| {
            let row = Item::new(id, item.title.as_str());
            if ledger {
                ledger::item(row, item, writable)
            } else if item.detail.is_empty() {
                row
            } else {
                row.detail(item.detail.lines().next().unwrap_or_default())
            }
        }))
        .expect("unique Life rows");
        life.rows = if ledger {
            rows.with_cells(52, ledger::cell)
        } else {
            rows
        };
        life.selected = None;
        life.binding = ButtonBinding::default();
        life.detail = None;
        life.records = records;
        life.peer = life.peer_ledger(&data, now, writable);
        if !observations.is_empty() {
            let offset =
                u64::try_from(life.records.len() + life.peer.records.len()).expect("record count");
            life.observations = Some(Box::new(observations::Observations::new(
                life.first + offset,
                observations,
            )));
        }
        life.holdings = (writable
            && life.peer_kind().is_some()
            && !data.finance.holdings.is_empty())
        .then(|| {
            let mut labels = TextBuffer::default();
            for (index, holding) in data.finance.holdings.iter().enumerate() {
                if index != 0 {
                    labels.push("   ");
                }
                labels.push(&holding.label());
            }
            labels.snapshot().start_at_top(true)
        });
        life.metrics = None;
        if !cfg!(target_os = "macos") && !matches!(life.panel, Panel::Entries | Panel::Privacy) {
            life.summary = None;
            return;
        }
        let totals = if finance {
            finance::summary_at(&data, now)
        } else {
            health::summary(&data)
        };
        life.metrics = Some(totals.values);
        if life.panel != Panel::Entries {
            life.summary = None;
            return;
        }
        let mut summary = TextBuffer::default();
        if life.kind == Kind::Csv {
            summary.push(CSV_HELP);
            life.summary = Some(summary.snapshot().start_at_top(true));
            return;
        }
        summary.push(&totals.line);
        if finance {
            summary.push("\n");
            summary.push(bruhs_models::finance_copy::USD_NOTE);
        }
        life.summary = Some(summary.snapshot().start_at_top(true));
    }
}

#[cfg(test)]
mod tests;
