use super::{Cells, Item, Measurements, Rows};
use std::sync::atomic::AtomicU16;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Search over one immutable row snapshot. Extract search text once at binding
/// time. The first nonempty query normalizes it and later edits reuse it.
pub struct RowSearch {
    source: Rows,
    visible: Rows,
    fields: Vec<String>,
    normalize: fn(&str) -> String,
    indexed: bool,
    query: String,
}

impl Rows {
    /// Bind search text to this snapshot, independently of displayed details.
    /// Normalization must be deterministic and map empty text to an empty string.
    pub fn searchable(
        self,
        normalize: fn(&str) -> String,
        text: impl FnMut(&Item) -> String,
    ) -> RowSearch {
        RowSearch {
            fields: self.items().iter().map(text).collect(),
            visible: self.clone(),
            source: self,
            normalize,
            indexed: false,
            query: String::new(),
        }
    }

    /// Rebuild display fields, such as a section title in `leading`, after
    /// filtering. Keys, order, buttons, check style and the cell template
    /// carry over; measured heights are taken again.
    ///
    /// # Panics
    /// If `f` changes an item's id.
    pub fn map_items(&self, mut f: impl FnMut(&Item) -> Item) -> Self {
        let items = self.items().iter().map(|item| {
            let next = f(item);
            assert_eq!(next.id, item.id, "map_items must keep row ids");
            next
        });
        let mut rows =
            Self::with_buttons(items, self.data.buttons.clone()).expect("ids are unchanged");
        rows.check_style = self.check_style;
        rows.leading = self.leading;
        rows.dynamic_type_limit = self.dynamic_type_limit;
        rows.menu_mark = self.menu_mark;
        rows.actions = self.actions.clone();
        rows.disclosure_style = self.disclosure_style.clone();
        rows.cells = self.cells.as_ref().map(|cells| match &cells.measure {
            Some(heights) => Arc::new(Cells {
                height: cells.height,
                layout: cells.layout.clone(),
                header: cells.header,
                card: cells.card,
                plain: cells.plain,
                full_width: cells.full_width,
                selection: cells.selection,
                measure: Some(Measurements {
                    measure: heights.measure.clone(),
                    values: (0..rows.items().len()).map(|_| AtomicU16::new(0)).collect(),
                }),
            }),
            None => cells.clone(),
        });
        rows
    }

    pub(super) fn excluding(&self, position: usize) -> Self {
        let mut keep = Vec::with_capacity(self.items().len() - 1);
        keep.extend(0..position);
        keep.extend(position + 1..self.items().len());
        self.subset(&keep)
    }

    fn subset(&self, indices: &[usize]) -> Self {
        let mut rows = Self::with_buttons(
            indices.iter().map(|&i| self.items()[i].clone()),
            self.data.buttons.clone(),
        )
        .expect("subset of unique rows");
        rows.check_style = self.check_style;
        rows.leading = self.leading;
        rows.dynamic_type_limit = self.dynamic_type_limit;
        rows.menu_mark = self.menu_mark;
        rows.actions = self.actions.clone();
        rows.disclosure_style = self.disclosure_style.clone();
        rows.cells = self.cells.as_ref().map(|cells| {
            if let Some(heights) = &cells.measure {
                Arc::new(Cells {
                    height: cells.height,
                    layout: cells.layout.clone(),
                    header: cells.header,
                    card: cells.card,
                    plain: cells.plain,
                    full_width: cells.full_width,
                    selection: cells.selection,
                    measure: Some(Measurements {
                        measure: heights.measure.clone(),
                        values: indices
                            .iter()
                            .map(|&i| AtomicU16::new(heights.values[i].load(Ordering::Relaxed)))
                            .collect(),
                    }),
                })
            } else {
                cells.clone()
            }
        });
        rows
    }
}

impl RowSearch {
    /// Require every whitespace-separated term in any order. Preserve the
    /// original item order, keys, commands and cell templates. Clearing the
    /// query restores the original snapshot. Returns whether the rows changed.
    pub fn set_query(&mut self, input: &str) -> bool {
        let query = (self.normalize)(input);
        if query == self.query {
            return false;
        }
        self.query = query;
        if self.query.is_empty() {
            return self.reset();
        }
        if !self.indexed {
            for text in &mut self.fields {
                *text = (self.normalize)(text);
            }
            self.indexed = true;
        }
        let terms: Vec<_> = self.query.split_whitespace().collect();
        let items = self.source.items();
        let matches = |i: usize, text: &str| {
            !items[i].is_header() && terms.iter().all(|word| text.contains(*word))
        };
        let Some(first_miss) = self
            .fields
            .iter()
            .enumerate()
            .position(|(i, s)| !matches(i, s))
        else {
            return self.reset();
        };
        let mut indices: Vec<_> = (0..first_miss).collect();
        indices.extend(
            self.fields
                .iter()
                .enumerate()
                .skip(first_miss + 1)
                .filter_map(|(i, text)| matches(i, text).then_some(i)),
        );
        if indices.len() == self.visible.items().len()
            && indices
                .iter()
                .zip(self.visible.items())
                .all(|(&i, item)| self.source.items()[i].id == item.id)
        {
            return false;
        }
        self.visible = self.source.subset(&indices);
        true
    }

    fn reset(&mut self) -> bool {
        if self.visible.same_snapshot(&self.source) {
            return false;
        }
        self.visible = self.source.clone();
        true
    }

    /// Remove a key from both the source and the current result. Keeps
    /// earlier snapshots immutable and reuses the remaining search fields.
    pub fn remove(&mut self, key: u64) -> bool {
        let Some(position) = self.source.position(key) else {
            return false;
        };
        let all = self.visible.same_snapshot(&self.source);
        self.source = self.source.excluding(position);
        self.fields.remove(position);
        if all {
            self.visible = self.source.clone();
        } else if let Some(i) = self.visible.position(key) {
            self.visible = self.visible.excluding(i);
        } else if self.visible.items().len() == self.source.items().len() {
            self.visible = self.source.clone();
        }
        true
    }

    /// The current result, ready to share with a list control.
    pub fn rows(&self) -> &Rows {
        &self.visible
    }

    /// True for a nonempty normalized query, even if it matches every row.
    pub fn is_filtering(&self) -> bool {
        !self.query.is_empty()
    }
}
