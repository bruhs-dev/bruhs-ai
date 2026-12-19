use super::{Item, Rows};
use std::sync::Arc;

/// Menu commands that destroy data, and the ink their menu rows use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Danger {
    pub ink: crate::Rgb,
    pub keys: Arc<[crate::Key]>,
}

impl Item {
    /// Show a small status dot in `color` where the trailing note sits, such
    /// as a thread that is working or waiting for an answer. The trailing
    /// note stays the dot's accessible name, and hosts without a drawn dot
    /// show that note instead.
    pub fn status(mut self, color: crate::Rgb, name: impl Into<Arc<str>>) -> Self {
        self.status = Some(color);
        self.trailing(name)
    }
}

impl Rows {
    /// Draw the menu rows for `keys` in `ink`, as a destructive command
    /// such as Delete. Hosts without colored menu items keep the label.
    pub fn with_danger(mut self, ink: crate::Rgb, keys: impl Into<Arc<[crate::Key]>>) -> Self {
        let keys = keys.into();
        Arc::make_mut(&mut self.data).danger = (!keys.is_empty()).then_some(Danger { ink, keys });
        self
    }

    /// The next row up or down from `index` that is not a section header.
    /// With none that way, the row at `index` stays.
    pub fn step_past_headers(&self, index: usize, up: bool) -> u64 {
        let items = self.items();
        let row = |item: &&Item| !item.is_disclosure();
        let next = if up {
            items[..index].iter().rfind(row)
        } else {
            items
                .get(index + 1..)
                .and_then(|rest| rest.iter().find(row))
        };
        next.unwrap_or(&items[index]).id
    }

    /// The next section header after `index`, or before it when `back` is
    /// set. Tab reaches headers this way while arrow keys skip them.
    pub fn next_header(&self, index: Option<usize>, back: bool) -> Option<u64> {
        let items = self.items();
        let found = match (index, back) {
            (Some(index), true) => items[..index].iter().rfind(|item| item.is_disclosure()),
            (Some(index), false) => items
                .get(index + 1..)?
                .iter()
                .find(|item| item.is_disclosure()),
            (None, true) => items.iter().rfind(|item| item.is_disclosure()),
            (None, false) => items.iter().find(|item| item.is_disclosure()),
        };
        found.map(|item| item.id)
    }

    /// The ink for a destructive menu command, if `key` is one.
    pub fn danger_ink(&self, key: crate::Key) -> Option<crate::Rgb> {
        self.data
            .danger
            .as_ref()
            .filter(|danger| danger.keys.contains(&key))
            .map(|danger| danger.ink)
    }
}
