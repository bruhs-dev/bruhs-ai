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
    assert_eq!(
        rates(&change.edit),
        [4., 6., 7., 0.],
        "the cache rate stays as saved: a blank field never writes"
    );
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
    batch.stage(typed(MODEL, ["1", "2", "", ""])).unwrap();
    assert!(
        batch.drafts.is_empty(),
        "back where it started, nothing is left to save"
    );
}
