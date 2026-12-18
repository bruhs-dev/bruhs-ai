//! Staged model price edits across environments (BNLE-123). A draft keeps
//! each form submitted for a model; each environment applies them in order
//! to the row it held when the form read it, by the rules in
//! `bruhs_models::logic::usage_prices`, which the server's form shares.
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
    /// The row these edits leave on the environment called `name`.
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
    /// Each environment's name, by index.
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

    /// What each chosen, readable environment holds for `model` once its
    /// pending edits apply.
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

    /// Adds a submitted form to the model's draft. Validation runs for every
    /// chosen environment before anything is staged.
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
mod tests {
    use super::*;
    use ::core::prelude::v1::test;
    use bruhs_core::agent_extensions::{edit_usage_model_prices_at, usage_model_pricing_at};
    use bruhs_models::agent_extensions::{ModelPrice, TokenPrice};
    use bruhs_models::logic::usage_prices::PriceSource;

    const MODEL: &str = "codex/canonical";

    fn price(input: f64, output: f64, cache: f64) -> UsageModelPricing {
        UsageModelPricing {
            price: Some(ModelPrice {
                input_per_million: input,
                output_per_million: output,
                cache_read_per_million: cache,
                cache_write_per_million: 0.,
                fast: None,
            }),
            alias: None,
        }
    }

    fn rates(row: &UsageModelPricing) -> [f64; 4] {
        let TokenPrice {
            input_per_million,
            output_per_million,
            cache_read_per_million,
            cache_write_per_million,
        } = row.price.as_ref().unwrap().standard();
        [
            input_per_million,
            output_per_million,
            cache_read_per_million,
            cache_write_per_million,
        ]
    }

    fn typed(model: &str, standard: [&str; 4]) -> PriceInput {
        PriceInput {
            model: model.into(),
            source: Some(PriceSource::Rates),
            rates: [standard.map(str::to_owned), Default::default()],
            ..PriceInput::default()
        }
    }

    fn batch(selected: impl IntoIterator<Item = usize>) -> Batch {
        Batch {
            names: vec!["This computer".into(), "studio".into(), "lab".into()],
            selected: selected.into_iter().collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_batch_keeps_differing_rates_and_only_retries_the_failed_destination() {
        let roots = std::array::from_fn::<_, 3, _>(|_| bruhs_os::temp::tempdir().unwrap());
        for (index, original) in [price(2., 4., 0.5), price(3., 6., 1.), price(5., 8., 2.)]
            .into_iter()
            .enumerate()
        {
            edit_usage_model_prices_at(
                roots[index].path(),
                vec![UsageModelPricingChange {
                    model: MODEL.into(),
                    expected: UsageModelPricing::default(),
                    edit: original,
                }],
            )
            .unwrap();
        }
        let mut batch = batch([0, 1, 2]);
        for index in [0, 1] {
            batch.loaded(index, usage_model_pricing_at(roots[index].path()).unwrap());
        }
        batch.unavailable.insert(2, "Offline".into());
        batch.stage(typed(MODEL, ["7", "", "", ""])).unwrap();
        batch
            .stage(PriceInput {
                model: "codex/preview".into(),
                source: Some(PriceSource::Alias),
                alias: MODEL.into(),
                ..PriceInput::default()
            })
            .unwrap();

        let mut writes = Vec::new();
        let attempts = batch.attempts().collect::<Vec<_>>();
        for attempt in attempts {
            let index = attempt.index;
            if let Some(rows) = attempt.rows.as_ref() {
                let changes = attempt.changes(rows).unwrap();
                assert_eq!(changes.len(), 2);
                edit_usage_model_prices_at(roots[index].path(), changes.clone()).unwrap();
                writes.push(index);
                batch.settled(index, None, Ok(changes));
            } else {
                batch.settled(index, None, Err("Offline".into()));
            }
        }
        assert_eq!(writes, [0, 1]);
        assert!(batch.outcomes[&0].is_ok());
        assert!(batch.outcomes[&2].is_err());
        assert_eq!(batch.drafts.len(), 2);

        let retries = batch.attempts().collect::<Vec<_>>();
        assert_eq!(retries.len(), 1);
        let retry = &retries[0];
        assert_eq!(retry.index, 2);
        let rows = usage_model_pricing_at(roots[2].path()).unwrap();
        let changes = retry.changes(&rows).unwrap();
        edit_usage_model_prices_at(roots[2].path(), changes.clone()).unwrap();
        batch.settled(2, Some(rows), Ok(changes));

        assert!(batch.drafts.is_empty());
        assert!(batch.outcomes.values().all(Result::is_ok));
        for (index, expected) in [[7., 4., 0.5, 0.], [7., 6., 1., 0.], [7., 8., 2., 0.]]
            .into_iter()
            .enumerate()
        {
            let rows = usage_model_pricing_at(roots[index].path()).unwrap();
            assert_eq!(rates(&rows[MODEL]), expected);
            assert_eq!(rows["codex/preview"].alias.as_deref(), Some(MODEL));
        }
    }

    #[test]
    fn keeping_a_stale_draft_reapplies_only_its_typed_fields() {
        let mut batch = batch([0]);
        batch.loaded(0, BTreeMap::from([(MODEL.into(), price(1., 2., 3.))]));
        batch.stage(typed(MODEL, ["4", "", "", ""])).unwrap();
        batch.loaded(0, BTreeMap::from([(MODEL.into(), price(1., 6., 7.))]));
        assert!(batch.conflict(MODEL).is_some());
        batch.rebase(MODEL);
        assert!(batch.conflict(MODEL).is_none());
        let attempt = batch.attempts().next().unwrap();
        let change = &attempt.changes(&batch.rows[&0]).unwrap()[0];
        // The cache rate stays as saved: a blank field never writes.
        assert_eq!(rates(&change.edit), [4., 6., 7., 0.]);
    }

    #[test]
    fn staging_reports_the_environment_that_lacks_a_price() {
        let mut batch = batch([0, 1]);
        batch.loaded(0, BTreeMap::from([(MODEL.into(), price(1., 2., 3.))]));
        batch.loaded(1, PriceRows::new());
        assert_eq!(
            batch.stage(typed(MODEL, ["4", "", "", ""])).unwrap_err(),
            "Enter the output price for studio. Use 0 when there is no charge."
        );
        assert!(batch.drafts.is_empty());
        let mut undecided = typed(MODEL, ["4", "", "", ""]);
        undecided.source = None;
        assert_eq!(
            batch.stage(undecided).unwrap_err(),
            "These environments price codex/canonical differently. Choose how to price it."
        );
    }

    #[test]
    fn later_forms_apply_on_top_of_earlier_ones() {
        let mut batch = batch([0]);
        batch.loaded(0, BTreeMap::from([(MODEL.into(), price(1., 2., 3.))]));
        batch.stage(typed(MODEL, ["4", "", "", ""])).unwrap();
        batch.stage(typed(MODEL, ["", "5", "", ""])).unwrap();
        assert_eq!(rates(&batch.effective_rows(MODEL)[0].1), [4., 5., 3., 0.]);
        // Back where it started: nothing is left to save.
        batch.stage(typed(MODEL, ["1", "2", "", ""])).unwrap();
        assert!(batch.drafts.is_empty());
    }
}
