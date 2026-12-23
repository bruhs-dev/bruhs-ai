use super::{Arc, Rows};

impl Rows {
    /// Keep selection across replacement when an item's ID expires. A key
    /// must occur once in each snapshot to match. Actions still require the
    /// current item ID.
    ///
    /// # Panics
    /// Supply one key per item in the same order as the rows.
    pub fn with_selection_keys(mut self, keys: impl IntoIterator<Item = String>) -> Self {
        let keys: Box<[_]> = keys.into_iter().collect();
        assert_eq!(keys.len(), self.items().len(), "One selection key per row");
        Arc::make_mut(&mut self.data).selection_keys = Some(keys);
        self
    }

    pub(crate) fn selection_from(&self, old: &Self, previous: u64) -> Option<u64> {
        let keys = self.data.selection_keys.as_ref()?;
        let before = old.data.selection_keys.as_ref()?;
        let key = before.get(old.position(previous)?)?;
        if before.iter().filter(|s| *s == key).nth(1).is_some() {
            return None;
        }
        let mut matches = keys.iter().zip(self.items()).filter(|(s, _)| *s == key);
        let (_, item) = matches.next()?;
        matches.next().is_none().then_some(item.id)
    }
}
