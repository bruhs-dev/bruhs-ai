use super::{parse, AgentProvider, Listing};
use serde_json::Value;
use std::cell::RefCell;

thread_local! {
    static LISTINGS: RefCell<Option<Vec<(AgentProvider, Value)>>> = const { RefCell::new(None) };
}

/// Until the guard drops, this thread's catalog lists exactly these
/// `claude`/`codex` model listings (in each CLI's own JSON shape), with
/// every runtime enabled. A provider without a listing lists nothing.
pub(crate) fn install(listings: Vec<(AgentProvider, Value)>) -> Guard {
    LISTINGS.with(|cell| *cell.borrow_mut() = Some(listings));
    Guard(())
}

pub(crate) struct Guard(());

impl Drop for Guard {
    fn drop(&mut self) {
        LISTINGS.with(|cell| *cell.borrow_mut() = None);
    }
}

pub(super) fn active() -> bool {
    LISTINGS.with(|cell| cell.borrow().is_some())
}

pub(super) fn listing(provider: AgentProvider) -> Option<Listing> {
    LISTINGS.with(|cell| {
        let listings = cell.borrow();
        let data = listings
            .as_ref()?
            .iter()
            .find(|(listed, _)| *listed == provider)
            .map(|(_, data)| data);
        Some(Listing {
            models: data
                .and_then(|data| parse(provider, data))
                .unwrap_or_default(),
            ..Listing::default()
        })
    })
}
