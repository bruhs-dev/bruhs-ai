use super::*;

const HERE: &str = "This computer";

fn rates(input: f64, output: f64, read: f64, write: f64) -> ModelPrice {
    ModelPrice {
        input_per_million: input,
        output_per_million: output,
        cache_read_per_million: read,
        cache_write_per_million: write,
        fast: None,
    }
}

fn priced(price: ModelPrice) -> UsageModelPricing {
    UsageModelPricing {
        price: Some(price),
        alias: None,
    }
}

fn alias(model: &str) -> UsageModelPricing {
    UsageModelPricing {
        price: None,
        alias: Some(model.into()),
    }
}

fn form(source: Option<PriceSource>) -> PriceInput {
    PriceInput {
        model: "claude-x".into(),
        source,
        ..PriceInput::default()
    }
}

fn typed(standard: [&str; 4], fast: [&str; 4]) -> PriceInput {
    PriceInput {
        rates: [standard.map(str::to_owned), fast.map(str::to_owned)],
        ..form(Some(PriceSource::Rates))
    }
}

const BLANK: [&str; 4] = ["", "", "", ""];
const NONE: UsageModelPricing = UsageModelPricing {
    price: None,
    alias: None,
};

fn edits(
    targets: &[(&str, &UsageModelPricing)],
    input: &PriceInput,
) -> Vec<Option<UsageModelPricing>> {
    plan(targets, input)
        .unwrap()
        .into_iter()
        .map(|change| change.map(|change| change.edit))
        .collect()
}

#[test]
fn new_rates_need_all_four_prices_and_the_message_names_the_missing_one() {
    let input = typed(["3", "15", "", ""], BLANK);
    assert_eq!(
        plan(&[(HERE, &NONE)], &input).unwrap_err(),
        "Enter the cache read price for This computer. Use 0 when there is no charge."
    );
}

#[test]
fn zero_is_a_price() {
    let input = typed(["3", "15", "0", "0"], BLANK);
    assert_eq!(
        edits(&[(HERE, &NONE)], &input),
        [Some(priced(rates(3., 15., 0., 0.)))]
    );
}

#[test]
fn a_blank_field_keeps_each_environment_its_own_value_a_typed_one_replaces_it_everywhere() {
    let here = priced(rates(3., 15., 0.3, 3.75));
    let there = priced(rates(2.5, 15., 0.25, 3.));
    let input = typed(["", "12", "", ""], BLANK);
    let changes = plan(&[(HERE, &here), ("studio", &there)], &input).unwrap();
    let changes: Vec<_> = changes.into_iter().map(Option::unwrap).collect();
    assert_eq!(changes[0].edit, priced(rates(3., 12., 0.3, 3.75)));
    assert_eq!(changes[1].edit, priced(rates(2.5, 12., 0.25, 3.)));
    assert_eq!(changes[0].expected, here);
    assert_eq!(changes[1].expected, there);
    assert_eq!(changes[0].model, "claude-x");
}

#[test]
fn a_cleared_cache_rate_never_takes_the_input_rate() {
    let here = priced(rates(3., 15., 0.3, 3.75));
    let input = typed(["5", "", "", ""], BLANK);
    assert_eq!(
        edits(&[(HERE, &here)], &input),
        [Some(priced(rates(5., 15., 0.3, 3.75)))],
        "with nothing typed in a cache field the saved cache rates stay, whatever input becomes"
    );
}

#[test]
fn an_environment_that_already_matches_sends_nothing() {
    let row = priced(rates(3., 15., 0.3, 3.75));
    assert_eq!(
        edits(&[(HERE, &row)], &typed(["3", "", "", ""], BLANK)),
        [None]
    );
}

#[test]
fn when_environments_price_a_model_differently_the_form_must_say_how() {
    let here = priced(rates(1., 2., 0., 0.));
    let there = alias("claude-y");
    assert_eq!(
        plan(&[(HERE, &here), ("studio", &there)], &form(None)).unwrap_err(),
        "These environments price claude-x differently. Choose how to price it."
    );
}

#[test]
fn counting_as_another_model_stores_only_the_other_model() {
    let row = priced(rates(1., 2., 0., 0.));
    let mut input = form(Some(PriceSource::Alias));
    input.alias = " claude-y ".into();
    assert_eq!(edits(&[(HERE, &row)], &input), [Some(alias("claude-y"))]);
    input.alias = "claude-x".into();
    assert_eq!(
        plan(&[(HERE, &row)], &input).unwrap_err(),
        "A model can’t count as itself. Name a different model."
    );
    input.alias = String::new();
    assert_eq!(
        plan(&[(HERE, &row)], &input).unwrap_err(),
        "Name the model to count claude-x as on This computer."
    );
    input.alias = "claude\u{7}y".into();
    assert_eq!(
        plan(&[(HERE, &row)], &input).unwrap_err(),
        "Model IDs can’t contain control characters."
    );
}

#[test]
fn a_blank_model_to_count_as_keeps_the_one_an_environment_already_has() {
    let row = alias("claude-y");
    assert_eq!(
        edits(&[(HERE, &row)], &form(Some(PriceSource::Alias))),
        [None]
    );
}

#[test]
fn no_price_removes_both_rates_and_the_model_it_counts_as() {
    let row = UsageModelPricing {
        price: Some(rates(1., 2., 0., 0.)),
        alias: Some("claude-y".into()),
    };
    assert_eq!(
        edits(&[(HERE, &row)], &form(Some(PriceSource::None))),
        [Some(NONE)]
    );
}

#[test]
fn fast_rates_are_all_or_nothing_and_can_be_removed() {
    let row = priced(rates(3., 15., 0.3, 3.75));
    assert_eq!(
        plan(&[(HERE, &row)], &typed(BLANK, ["6", "", "", ""])).unwrap_err(),
        "Fast rates need all four prices. Enter the fast output price for This computer."
    );
    let fast = TokenPrice {
        input_per_million: 6.,
        output_per_million: 30.,
        cache_read_per_million: 0.6,
        cache_write_per_million: 7.5,
    };
    let with_fast = priced(ModelPrice {
        fast: Some(fast),
        ..rates(3., 15., 0.3, 3.75)
    });
    let mut drop = typed(BLANK, BLANK);
    drop.drop_fast = true;
    assert_eq!(edits(&[(HERE, &with_fast)], &drop), [Some(row)]);
    assert_eq!(
        edits(&[(HERE, &with_fast)], &typed(BLANK, ["7", "", "", ""])),
        [Some(priced(ModelPrice {
            fast: Some(TokenPrice {
                input_per_million: 7.,
                ..fast
            }),
            ..rates(3., 15., 0.3, 3.75)
        }))]
    );
}

#[test]
fn prices_are_usd_per_million_tokens_zero_or_more() {
    for value in ["-1", "abc", "0x10", "Infinity", "1,5", "1e3", "."] {
        assert_eq!(
            plan(&[(HERE, &NONE)], &typed([value, "1", "0", "0"], BLANK)).unwrap_err(),
            "Input: enter dollars per million tokens, 0 or more.",
            "{value}"
        );
    }
    assert_eq!(parse_price(" 1. ", "input"), Ok(Some(1.)));
    assert_eq!(parse_price(".5", "input"), Ok(Some(0.5)));
    assert_eq!(parse_price("  ", "input"), Ok(None));
    assert_eq!(
        parse_price("x", "fast cache read").unwrap_err(),
        "Fast cache read: enter dollars per million tokens, 0 or more."
    );
}

#[test]
fn the_comparison_lists_each_environments_value_where_they_differ() {
    let here = priced(rates(3., 15., 0.3, 3.75));
    let there = priced(rates(2.5, 15., 0.3, 3.75));
    let view = compare(&[(HERE, &here), ("studio", &there)]);
    assert_eq!(view.source, Agreement::Same(PriceSource::Rates));
    assert_eq!(*view.rate(Tier::Standard, 1), Agreement::Same(Some(15.)));
    assert_eq!(
        *view.rate(Tier::Standard, 0),
        Agreement::Differs(vec![(HERE.into(), Some(3.)), ("studio".into(), Some(2.5))])
    );
    assert_eq!(*view.rate(Tier::Fast, 0), Agreement::Same(None));
    assert_eq!(
        differences(&view),
        ["Input differs: This computer $3, studio $2.5"]
    );
    let mixed = compare(&[(HERE, &here), ("studio", &alias("claude-y"))]);
    assert_eq!(
        differences(&mixed)[..2],
        [
            "Pricing differs: This computer uses its own rates, studio counts as another model",
            "Model to count as differs: This computer (none), studio claude-y",
        ]
    );
    assert!(differences(&mixed)
        .contains(&"Cache write differs: This computer $3.75, studio not set".to_owned()));
}

#[test]
fn saved_rows_from_earlier_versions_load_a_model_with_both_counts_as_the_other_model() {
    let both = UsageModelPricing {
        price: Some(rates(1., 2., 0., 0.)),
        alias: Some("y".into()),
    };
    assert_eq!(
        compare(&[(HERE, &both)]).source,
        Agreement::Same(PriceSource::Alias)
    );
    assert_eq!(
        compare(&[(HERE, &NONE)]).source,
        Agreement::Same(PriceSource::None)
    );
}

#[test]
fn model_ids_follow_the_stored_rule() {
    for model in ["", " claude-x", "claude\u{7}x"] {
        let mut input = form(Some(PriceSource::None));
        input.model = model.into();
        assert_eq!(
            check(&input).unwrap_err(),
            "Enter the model ID these prices are for."
        );
    }
    assert_eq!(check(&form(Some(PriceSource::None))), Ok(()));
}
