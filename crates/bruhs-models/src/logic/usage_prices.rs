//! Model price editing (BNLE-123): the Bruhs rules the server's Model
//! prices form follows (`bruhs-server/src/routes/agent_extensions/
//! price_rules.js`), so the desktop editor writes the same rows.
//!
//! For one model ID on one environment Bruhs stores its own rates (USD per
//! million tokens for input, output, cache read and cache write, with an
//! optional fast tier), another model to count it as, or nothing. A row
//! saved with both reads as "counts as another model", and only one is
//! written.
//!
//! The form edits every chosen environment at once. Where they hold
//! different values for a field it starts empty and lists each value; an
//! empty field never writes, so each environment keeps its own; a typed
//! value replaces the field on all of them. If they price the model in
//! different ways the person has to choose one. Bruhs never guesses a price:
//! new rates need all four, and 0 is a price.
//!
//! The desktop stages edits across environments: a draft keeps each form
//! submitted for a model, and each environment applies them in order, with
//! [`edit_for`], to the row it held when the form read it. Validation runs
//! for every chosen environment before anything is staged.

use crate::agent_extensions::{
    valid_usage_model_id, ModelPrice, TokenPrice, UsageModelPricing, UsageModelPricingChange,
};

/// The rate fields in form order, as the form's copy names them.
pub const FIELD_LABELS: [&str; 4] = ["input", "output", "cache read", "cache write"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tier {
    Standard,
    Fast,
}

impl Tier {
    pub const ALL: [Self; 2] = [Self::Standard, Self::Fast];

    fn index(self) -> usize {
        match self {
            Self::Standard => 0,
            Self::Fast => 1,
        }
    }
}

/// How an environment prices a model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PriceSource {
    Rates,
    Alias,
    None,
}

impl PriceSource {
    /// The choice's label in the form's "Price it with" group.
    pub fn choice(self) -> &'static str {
        match self {
            Self::Rates => "Its own rates",
            Self::Alias => "Another model’s price",
            Self::None => "No price",
        }
    }

    /// How a differing environment is described.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Rates => "uses its own rates",
            Self::Alias => "counts as another model",
            Self::None => "has no price",
        }
    }
}

pub fn source_of(row: &UsageModelPricing) -> PriceSource {
    if row.alias.is_some() {
        PriceSource::Alias
    } else if row.price.is_some() {
        PriceSource::Rates
    } else {
        PriceSource::None
    }
}

fn tier_of(row: &UsageModelPricing, tier: Tier) -> Option<TokenPrice> {
    let price = row.price.as_ref()?;
    match tier {
        Tier::Standard => Some(price.standard()),
        Tier::Fast => price.fast,
    }
}

fn fields(price: TokenPrice) -> [f64; 4] {
    [
        price.input_per_million,
        price.output_per_million,
        price.cache_read_per_million,
        price.cache_write_per_million,
    ]
}

fn token_price([input, output, read, write]: [f64; 4]) -> TokenPrice {
    TokenPrice {
        input_per_million: input,
        output_per_million: output,
        cache_read_per_million: read,
        cache_write_per_million: write,
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Whether the chosen environments agree on a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Agreement<T> {
    Same(T),
    /// Each environment's name and value, in the order given.
    Differs(Vec<(String, T)>),
}

impl<T> Agreement<T> {
    pub fn same(&self) -> Option<&T> {
        match self {
            Self::Same(value) => Some(value),
            Self::Differs(_) => None,
        }
    }
}

/// What the chosen environments hold, field by field.
#[derive(Clone, Debug, PartialEq)]
pub struct PriceComparison {
    pub source: Agreement<PriceSource>,
    pub alias: Agreement<Option<String>>,
    /// By tier (standard, fast), then field in [`FIELD_LABELS`] order.
    pub rates: [[Agreement<Option<f64>>; 4]; 2],
}

impl PriceComparison {
    pub fn rate(&self, tier: Tier, field: usize) -> &Agreement<Option<f64>> {
        &self.rates[tier.index()][field]
    }
}

pub fn compare(targets: &[(&str, &UsageModelPricing)]) -> PriceComparison {
    fn over<T: PartialEq>(
        targets: &[(&str, &UsageModelPricing)],
        pick: impl Fn(&UsageModelPricing) -> T,
    ) -> Agreement<T> {
        let mut values: Vec<(String, T)> = targets
            .iter()
            .map(|(name, row)| ((*name).to_owned(), pick(row)))
            .collect();
        if values.windows(2).all(|pair| pair[0].1 == pair[1].1) {
            if let Some((_, first)) = values.drain(..).next() {
                return Agreement::Same(first);
            }
        }
        Agreement::Differs(values)
    }
    let rate = |tier: Tier, field: usize| {
        over(targets, |row| {
            tier_of(row, tier).map(|price| fields(price)[field])
        })
    };
    PriceComparison {
        source: if targets.is_empty() {
            Agreement::Same(PriceSource::None)
        } else {
            over(targets, source_of)
        },
        alias: if targets.is_empty() {
            Agreement::Same(None)
        } else {
            over(targets, |row| row.alias.clone())
        },
        rates: Tier::ALL.map(|tier| {
            std::array::from_fn(|field| {
                if targets.is_empty() {
                    Agreement::Same(None)
                } else {
                    rate(tier, field)
                }
            })
        }),
    }
}

/// One line per differing field, listing each environment's value.
pub fn differences(view: &PriceComparison) -> Vec<String> {
    fn line<T>(label: &str, values: &[(String, T)], show: impl Fn(&T) -> String) -> String {
        let values: Vec<String> = values
            .iter()
            .map(|(name, value)| format!("{name} {}", show(value)))
            .collect();
        format!("{label} differs: {}", values.join(", "))
    }
    let mut lines = Vec::new();
    if let Agreement::Differs(values) = &view.source {
        lines.push(line("Pricing", values, |source| source.describe().into()));
    }
    if let Agreement::Differs(values) = &view.alias {
        if view.source != Agreement::Same(PriceSource::None) {
            lines.push(line("Model to count as", values, |alias| {
                alias.clone().unwrap_or_else(|| "(none)".into())
            }));
        }
    }
    for tier in Tier::ALL {
        for (field, label) in FIELD_LABELS.iter().enumerate() {
            if let Agreement::Differs(values) = view.rate(tier, field) {
                let name = match tier {
                    Tier::Standard => capitalized(label),
                    Tier::Fast => format!("Fast {label}"),
                };
                lines.push(line(&name, values, |value| {
                    value.map_or_else(|| "not set".into(), |value| format!("${value}"))
                }));
            }
        }
    }
    lines
}

/// What the form holds when it's submitted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PriceInput {
    pub model: String,
    /// `None` when the environments disagree and nothing has been chosen.
    pub source: Option<PriceSource>,
    pub alias: String,
    pub drop_fast: bool,
    /// Typed text by tier (standard, fast), then field.
    pub rates: [[String; 4]; 2],
}

/// A price as typed: blank is `None`, anything else must be dollars per
/// million tokens, 0 or more.
pub fn parse_price(text: &str, label: &str) -> Result<Option<f64>, String> {
    let value = text.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let well_formed =
        digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    value
        .parse::<f64>()
        .ok()
        .filter(|number| well_formed && number.is_finite())
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{}: enter dollars per million tokens, 0 or more.",
                capitalized(label)
            )
        })
}

/// Checks that hold whatever each environment has.
pub fn check(input: &PriceInput) -> Result<(), String> {
    if !valid_usage_model_id(&input.model) {
        return Err("Enter the model ID these prices are for.".into());
    }
    if input.source.is_none() {
        return Err(format!(
            "These environments price {} differently. Choose how to price it.",
            input.model
        ));
    }
    Ok(())
}

fn tier_for(
    row: &UsageModelPricing,
    typed: &[String; 4],
    tier: Tier,
    name: &str,
) -> Result<Option<TokenPrice>, String> {
    let current = tier_of(row, tier).map(fields);
    let prefix = if tier == Tier::Fast { "fast " } else { "" };
    let mut values = [None; 4];
    for (field, label) in FIELD_LABELS.iter().enumerate() {
        values[field] = parse_price(&typed[field], &format!("{prefix}{label}"))?;
    }
    if tier == Tier::Fast && current.is_none() && values.iter().all(Option::is_none) {
        return Ok(None);
    }
    let mut result = [0.; 4];
    for (field, label) in FIELD_LABELS.iter().enumerate() {
        result[field] = values[field]
            .or_else(|| current.map(|current| current[field]))
            .ok_or_else(|| match tier {
                Tier::Fast => format!(
                    "Fast rates need all four prices. Enter the fast {label} price for {name}."
                ),
                Tier::Standard => {
                    format!("Enter the {label} price for {name}. Use 0 when there is no charge.")
                }
            })?;
    }
    Ok(Some(token_price(result)))
}

/// The row `input` leaves on the environment called `name` that holds `row`.
pub fn edit_for(
    name: &str,
    row: &UsageModelPricing,
    input: &PriceInput,
) -> Result<UsageModelPricing, String> {
    match input.source {
        None | Some(PriceSource::None) => Ok(UsageModelPricing::default()),
        Some(PriceSource::Alias) => {
            let typed = input.alias.trim();
            let alias = if typed.is_empty() {
                row.alias.as_deref().unwrap_or_default()
            } else {
                typed
            };
            if alias.is_empty() {
                return Err(format!(
                    "Name the model to count {} as on {name}.",
                    input.model
                ));
            }
            if !valid_usage_model_id(alias) {
                return Err("Model IDs can’t contain control characters.".into());
            }
            if alias == input.model {
                return Err("A model can’t count as itself. Name a different model.".into());
            }
            Ok(UsageModelPricing {
                price: None,
                alias: Some(alias.to_owned()),
            })
        }
        Some(PriceSource::Rates) => {
            let standard =
                tier_for(row, &input.rates[0], Tier::Standard, name)?.unwrap_or_default();
            let fast = if input.drop_fast {
                None
            } else {
                tier_for(row, &input.rates[1], Tier::Fast, name)?
            };
            Ok(UsageModelPricing {
                price: Some(ModelPrice {
                    input_per_million: standard.input_per_million,
                    output_per_million: standard.output_per_million,
                    cache_read_per_million: standard.cache_read_per_million,
                    cache_write_per_million: standard.cache_write_per_million,
                    fast,
                }),
                alias: None,
            })
        }
    }
}

/// Whether two rows price a model the same way.
pub fn same_row(a: &UsageModelPricing, b: &UsageModelPricing) -> bool {
    let rates = |row: &UsageModelPricing, tier| {
        tier_of(row, tier).map(|price| fields(price).map(f64::to_bits))
    };
    a.alias == b.alias
        && Tier::ALL
            .iter()
            .all(|tier| rates(a, *tier) == rates(b, *tier))
}

/// One change per environment, or `None` where it already holds the result.
/// Validation runs for every environment before anything is sent.
pub fn plan(
    targets: &[(&str, &UsageModelPricing)],
    input: &PriceInput,
) -> Result<Vec<Option<UsageModelPricingChange>>, String> {
    check(input)?;
    targets
        .iter()
        .map(|(name, row)| {
            let edit = edit_for(name, row, input)?;
            Ok((!same_row(&edit, row)).then(|| UsageModelPricingChange {
                model: input.model.clone(),
                expected: (*row).clone(),
                edit,
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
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
}
