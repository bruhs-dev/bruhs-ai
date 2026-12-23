use super::{paired::Failure, Action};
use bruhs_models::{coordination::CoordinationCommand, mobile::tasks::TaskSnapshot, Uuid};
use std::{collections::BTreeMap, sync::Arc};

mod form;
mod page;
mod style;
pub(super) use page::Board;
pub use page::Edit;

#[derive(Clone)]
pub struct Pending {
    pub id: Uuid,
    pub description: String,
    pub at: u64,
}

#[derive(Clone)]
pub struct State {
    pub snapshot: Arc<TaskSnapshot>,
    pub pending: Option<Pending>,
}

pub enum Write {
    Command(Box<CoordinationCommand>),
    Proposal(String),
}

pub enum Request {
    Refresh,
    Acknowledge(Uuid),
    Submit(Write, &'static str),
}

pub enum Outcome {
    Loaded(State),
    Accepted(State),
    Rejected,
    Uncertain(Pending),
}

pub type Perform = Arc<dyn Fn(Request) -> Result<Outcome, Failure> + Send + Sync>;
pub type SaveDraft = Arc<dyn Fn(&str, &str) -> Result<(), Failure> + Send + Sync>;

#[derive(Clone)]
pub struct Connection {
    pub name: String,
    pub initial: State,
    pub drafts: BTreeMap<String, String>,
    pub perform: Perform,
    pub save_draft: SaveDraft,
}

fn action(edit: Edit) -> Action {
    Action::Connection(super::paired::Event::Tasks(edit))
}
