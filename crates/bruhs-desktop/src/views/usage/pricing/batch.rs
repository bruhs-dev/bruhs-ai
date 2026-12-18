use bruhs_models::agent_extensions::{UsageModelPricing, UsageModelPricingChange};
use bruhs_models::logic::usage_prices::{self as rules, PriceInput};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type PriceRows = BTreeMap<String, UsageModelPricing>;

fn saved_row(rows: &PriceRows, model: &str) -> UsageModelPricing {
    rows.get(model).cloned().unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
pub(super) struct Draft {
    expected: BTreeMap<usize, UsageModelPricing>,
    edits: Vec<PriceInput>,
}

impl Draft {
    fn apply(&self, name: &str, row: &UsageModelPricing) -> Result<UsageModelPricing, String> {
        self.edits
            .iter()
            .try_fold(row.clone(), |row, edit| rules::edit_for(name, &row, edit))
    }

    fn leaves(&self, name: &str, row: &UsageModelPricing) -> bool {
        self.apply(name, row)
            .is_ok_and(|edit| rules::same_row(&edit, row))
    }

    fn change(
        &self,
        target: usize,
        name: &str,
        model: &str,
        rows: &PriceRows,
    ) -> Result<Option<UsageModelPricingChange>, String> {
        let expected = self
            .expected
            .get(&target)
            .cloned()
            .unwrap_or_else(|| saved_row(rows, model));
        let edit = self.apply(name, &expected)?;
        Ok(
            (!rules::same_row(&edit, &expected)).then(|| UsageModelPricingChange {
                model: model.to_owned(),
                expected,
                edit,
            }),
        )
    }
}

pub(super) struct Attempt {
    pub index: usize,
    pub name: String,
    pub draft: BTreeMap<String, Draft>,
    pub rows: Option<PriceRows>,
}

impl Attempt {
    pub fn changes(&self, rows: &PriceRows) -> Result<Vec<UsageModelPricingChange>, String> {
        self.draft
            .iter()
            .filter_map(|(model, draft)| {
                draft
                    .change(self.index, &self.name, model, rows)
                    .transpose()
            })
            .collect()
    }
}

#[derive(Debug, Default)]
pub(super) struct Batch {
    pub names: Vec<String>,
    pub selected: BTreeSet<usize>,
    pub rows: BTreeMap<usize, PriceRows>,
    pub unavailable: BTreeMap<usize, String>,
    pub drafts: BTreeMap<String, Draft>,
    pub outcomes: BTreeMap<usize, Result<(), String>>,
}

impl Batch {
    pub fn name(&self, index: usize) -> &str {
        self.names
            .get(index)
            .map_or("this environment", String::as_str)
    }

    pub fn pending_targets(&self) -> impl Iterator<Item = usize> + '_ {
        self.selected
            .iter()
            .copied()
            .filter(|index| !self.outcomes.get(index).is_some_and(Result::is_ok))
    }

    pub fn is_retry(&self) -> bool {
        self.outcomes.values().any(Result::is_err)
    }

    pub fn attempts(&self) -> impl Iterator<Item = Attempt> + '_ {
        self.pending_targets().map(|index| Attempt {
            index,
            name: self.name(index).to_owned(),
            draft: self.drafts.clone(),
            rows: self.rows.get(&index).cloned(),
        })
    }

    pub fn model_ids(&self) -> BTreeSet<&str> {
        self.selected
            .iter()
            .filter_map(|index| self.rows.get(index))
            .flat_map(BTreeMap::keys)
            .chain(self.drafts.keys())
            .map(String::as_str)
            .collect()
    }

    pub fn effective_rows(&self, model: &str) -> Vec<(usize, UsageModelPricing)> {
        self.selected
            .iter()
            .filter_map(|&index| {
                let saved = saved_row(self.rows.get(&index)?, model);
                if self.outcomes.get(&index).is_some_and(Result::is_ok) {
                    return Some((index, saved));
                }
                let row = self
                    .drafts
                    .get(model)
                    .and_then(|draft| draft.apply(self.name(index), &saved).ok())
                    .unwrap_or(saved);
                Some((index, row))
            })
            .collect()
    }

    pub fn stage(&mut self, input: PriceInput) -> Result<(), String> {
        rules::check(&input)?;
        let model = input.model.clone();
        let mut draft = self.drafts.get(&model).cloned().unwrap_or_default();
        draft.edits.push(input);
        for index in self.selected.iter().copied() {
            if let Some(rows) = self.rows.get(&index) {
                draft
                    .expected
                    .entry(index)
                    .or_insert_with(|| saved_row(rows, &model));
                draft.change(index, self.name(index), &model, rows)?;
            }
        }
        self.outcomes.clear();
        self.drafts.insert(model.clone(), draft);
        self.remove_unchanged(&model);
        Ok(())
    }

    pub fn rebase(&mut self, model: &str) {
        let expected = self
            .pending_targets()
            .filter_map(|index| Some((index, saved_row(self.rows.get(&index)?, model))))
            .collect();
        if let Some(draft) = self.drafts.get_mut(model) {
            draft.expected = expected;
        }
        self.remove_unchanged(model);
    }

    pub fn conflict(&self, model: &str) -> Option<(usize, UsageModelPricing)> {
        let draft = self.drafts.get(model)?;
        self.pending_targets().find_map(|index| {
            let saved = saved_row(self.rows.get(&index)?, model);
            let expected = draft.expected.get(&index)?;
            let applied = draft.apply(self.name(index), expected).ok();
            (!rules::same_row(&saved, expected)
                && !applied.is_some_and(|applied| rules::same_row(&applied, &saved)))
            .then_some((index, saved))
        })
    }

    pub fn loaded(&mut self, index: usize, rows: PriceRows) {
        for (model, draft) in &mut self.drafts {
            draft
                .expected
                .entry(index)
                .or_insert_with(|| saved_row(&rows, model));
        }
        self.rows.insert(index, rows);
        self.unavailable.remove(&index);
    }

    pub fn settled(
        &mut self,
        index: usize,
        baseline: Option<PriceRows>,
        result: Result<Vec<UsageModelPricingChange>, String>,
    ) {
        if let Some(rows) = baseline {
            self.loaded(index, rows);
        }
        self.outcomes.insert(
            index,
            result.map(|changes| {
                if let Some(rows) = self.rows.get_mut(&index) {
                    for change in changes {
                        if change.edit == UsageModelPricing::default() {
                            rows.remove(&change.model);
                        } else {
                            rows.insert(change.model, change.edit);
                        }
                    }
                }
            }),
        );
        if !self.is_retry() && self.pending_targets().next().is_none() {
            self.drafts.clear();
        }
    }

    fn remove_unchanged(&mut self, model: &str) {
        if self.drafts.get(model).is_some_and(|draft| {
            self.pending_targets().all(|index| {
                self.rows
                    .get(&index)
                    .is_some_and(|rows| draft.leaves(self.name(index), &saved_row(rows, model)))
            })
        }) {
            self.drafts.remove(model);
        }
    }
}

#[cfg(test)]
mod tests;
