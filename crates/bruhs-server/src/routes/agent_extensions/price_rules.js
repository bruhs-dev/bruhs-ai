// Model prices: the Bruhs requirement (BNLE-123), and the pure rules that
// implement it. prices.js draws the form; tests/usage_prices.test.mjs runs
// these rules in Node.
//
// What a price is. For one model ID on one environment, Bruhs stores one of:
//   - own rates: USD per million tokens, the unit provider price sheets use,
//     for input, output, cache read and cache write, with an optional fast
//     tier priced the same way;
//   - another model to count it as (an alias): its usage and cost roll up
//     under that model and use that model's price;
//   - nothing: its turns show as unpriced.
// The stored format (UsageModelPricing) allows rates and an alias together.
// Earlier versions saved that; Bruhs reads such a row as "counts as another
// model", which is what cost estimates already do, and writes only one.
//
// Scopes. This computer always, plus each linked environment the desktop
// has authorized for prices. The form edits one model at a time on every
// chosen environment at once. Each environment saves on its own, against
// the row it held when the form read it, and reports its own outcome; a row
// that changed elsewhere in between is refused, never overwritten.
//
// Disagreement. Where chosen environments hold different values for a
// field, the field starts empty and lists each environment's value. An
// empty field never writes anything: each environment keeps what it has.
// A typed value replaces the field on all of them. If they price the model
// in different ways (rates, alias, nothing), the person has to choose one.
//
// Blank fields. Bruhs never guesses a price. Provider sheets disagree on
// cache rates: Anthropic charges cache writes at 1.25x input for its
// five-minute cache and 2x for its hour cache, and reads at 0.1x input on
// most models but less on some; OpenAI lists a cached-input rate per model
// and no separate cache write charge. No one default is right, and a wrong
// one skews every cache-heavy agent turn. So new rates need all four
// prices, and 0 is a valid price for a charge the provider doesn't make.
var bruhsPriceRules = (() => {
  const FIELDS = [
    ['input', 'input_per_million', 'input'],
    ['output', 'output_per_million', 'output'],
    ['read', 'cache_read_per_million', 'cache read'],
    ['write', 'cache_write_per_million', 'cache write'],
  ];
  const TIERS = ['standard', 'fast'];
  const NONE = { price: null, alias: null };
  const NUMBER = /^(\d+(\.\d*)?|\.\d+)$/;

  // Mirrors valid_usage_model_id in bruhs-models.
  const validModel = id =>
    typeof id === 'string' && id !== '' && id === id.trim() && !/\p{Cc}/u.test(id);

  function sourceOf(row) {
    if (row.alias) return 'alias';
    return row.price ? 'rates' : 'none';
  }
  const tierOf = (row, tier) => (tier === 'fast' ? row.price?.fast : row.price) ?? null;

  function agreement(entries) {
    const first = entries[0]?.value ?? null;
    if (entries.every(entry => (entry.value ?? null) === first)) return { same: true, value: first };
    return { same: false, values: entries.map(({ name, value }) => ({ name, value: value ?? null })) };
  }

  // What the chosen environments hold, field by field.
  function compare(targets) {
    const over = pick => agreement(targets.map(({ name, row }) => ({ name, value: pick(row) })));
    const rates = {};
    for (const tier of TIERS) {
      rates[tier] = {};
      for (const [field, key] of FIELDS) rates[tier][field] = over(row => tierOf(row, tier)?.[key]);
    }
    return { source: over(sourceOf), alias: over(row => row.alias), rates };
  }

  function parse(text, label) {
    const value = text.trim();
    if (value === '') return undefined;
    if (!NUMBER.test(value)) {
      throw Error(label.charAt(0).toUpperCase() + label.slice(1) +
        ': enter dollars per million tokens, 0 or more.');
    }
    return Number(value);
  }

  function tierFor(row, typed, tier, name) {
    const current = tierOf(row, tier);
    const prefix = tier === 'fast' ? 'fast ' : '';
    const values = FIELDS.map(([field, , label]) => parse(typed[field], prefix + label));
    if (tier === 'fast' && !current && values.every(value => value === undefined)) return null;
    const result = {};
    FIELDS.forEach(([, key, label], i) => {
      const value = values[i] ?? current?.[key];
      if (value === undefined) {
        throw Error(tier === 'fast'
          ? 'Fast rates need all four prices. Enter the fast ' + label + ' price for ' + name + '.'
          : 'Enter the ' + label + ' price for ' + name + '. Use 0 when there is no charge.');
      }
      result[key] = value;
    });
    return result;
  }

  function editFor(name, row, form) {
    if (form.source === 'none') return NONE;
    if (form.source === 'alias') {
      const alias = form.alias.trim() || row.alias;
      if (!alias) throw Error('Name the model to count ' + form.model + ' as on ' + name + '.');
      if (!validModel(alias)) throw Error('Model IDs can’t contain control characters.');
      if (alias === form.model) throw Error('A model can’t count as itself. Name a different model.');
      return { price: null, alias };
    }
    const price = tierFor(row, form.rates.standard, 'standard', name);
    const fast = form.dropFast ? null : tierFor(row, form.rates.fast, 'fast', name);
    if (fast) price.fast = fast;
    return { price, alias: null };
  }

  function sameRates(a, b) {
    if (!a || !b) return !a && !b;
    return FIELDS.every(([, key]) => (a[key] ?? 0) === (b[key] ?? 0));
  }
  const sameRow = (a, b) => (a.alias ?? null) === (b.alias ?? null) &&
    sameRates(a.price, b.price) && sameRates(a.price?.fast, b.price?.fast);

  // One change per environment, or null where it already holds the result.
  // Validation runs for every environment before anything is sent.
  function plan(targets, form) {
    if (!validModel(form.model)) throw Error('Enter the model ID these prices are for.');
    if (form.source == null) {
      throw Error('These environments price ' + form.model + ' differently. Choose how to price it.');
    }
    return targets.map(({ name, row }) => {
      const edit = editFor(name, row, form);
      return { name, change: sameRow(edit, row) ? null : { model: form.model, expected: row, edit } };
    });
  }

  return { FIELDS, TIERS, NONE, validModel, sourceOf, compare, plan, sameRow };
})();
