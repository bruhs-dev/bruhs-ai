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

/// Stage model prices across destinations and retry only failed writes.
pub mod batch;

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
mod tests;
