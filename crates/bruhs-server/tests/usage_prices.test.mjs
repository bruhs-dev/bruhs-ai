// Run with node --test crates/bruhs-server/tests/usage_prices.test.mjs
// The requirement these cases follow is at the top of
// src/routes/agent_extensions/price_rules.js (BNLE-123).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const source = readFileSync(
  new URL('../src/routes/agent_extensions/price_rules.js', import.meta.url), 'utf8');
const scope = {};
runInNewContext(source, scope);
const rules = scope.bruhsPriceRules;
// Values built inside the VM context have another realm's prototypes.
const plain = value => JSON.parse(JSON.stringify(value));
const same = (actual, expected) => assert.deepEqual(plain(actual), expected);

const rates = (input, output, read, write) => ({
  input_per_million: input, output_per_million: output,
  cache_read_per_million: read, cache_write_per_million: write,
});
const NONE = { price: null, alias: null };
const blank = () => ({ input: '', output: '', read: '', write: '' });
function form(overrides = {}) {
  return { model: 'claude-x', source: 'rates', alias: '', dropFast: false,
    rates: { standard: blank(), fast: blank() }, ...overrides };
}
const typed = (standard = {}, fast = {}) =>
  ({ standard: { ...blank(), ...standard }, fast: { ...blank(), ...fast } });
const plan = (targets, f) => rules.plan(targets, f).map(({ name, change }) =>
  ({ name, edit: change && plain(change.edit), expected: change && plain(change.expected) }));

test('new rates need all four prices, and the message names the missing one', () => {
  const f = form({ rates: typed({ input: '3', output: '15' }) });
  assert.throws(() => rules.plan([{ name: 'This computer', row: NONE }], f),
    { message: 'Enter the cache read price for This computer. Use 0 when there is no charge.' });
});

test('0 is a price', () => {
  const f = form({ rates: typed({ input: '3', output: '15', read: '0', write: '0' }) });
  same(plan([{ name: 'This computer', row: NONE }], f)[0].edit,
    { price: rates(3, 15, 0, 0), alias: null });
});

test('a blank field keeps each environment its own value; a typed one replaces it everywhere', () => {
  const here = { price: rates(3, 15, 0.3, 3.75), alias: null };
  const there = { price: rates(2.5, 15, 0.25, 3), alias: null };
  const f = form({ rates: typed({ output: '12' }) });
  const result = plan([{ name: 'This computer', row: here }, { name: 'studio', row: there }], f);
  same(result.map(r => r.edit), [
    { price: rates(3, 12, 0.3, 3.75), alias: null },
    { price: rates(2.5, 12, 0.25, 3), alias: null },
  ]);
  same(result.map(r => r.expected), [here, there]);
});

test('an environment that already matches sends nothing', () => {
  const row = { price: rates(3, 15, 0.3, 3.75), alias: null };
  const f = form({ rates: typed({ input: '3' }) });
  assert.equal(rules.plan([{ name: 'This computer', row }], f)[0].change, null);
});

test('when environments price a model differently, the form must say how', () => {
  const targets = [
    { name: 'This computer', row: { price: rates(1, 2, 0, 0), alias: null } },
    { name: 'studio', row: { price: null, alias: 'claude-y' } },
  ];
  assert.throws(() => rules.plan(targets, form({ source: null })),
    { message: 'These environments price claude-x differently. Choose how to price it.' });
});

test('counting as another model stores only the other model', () => {
  const row = { price: rates(1, 2, 0, 0), alias: null };
  const f = form({ source: 'alias', alias: ' claude-y ' });
  same(plan([{ name: 'This computer', row }], f)[0].edit, { price: null, alias: 'claude-y' });
  assert.throws(() => rules.plan([{ name: 'This computer', row }], form({ source: 'alias', alias: 'claude-x' })),
    { message: 'A model can’t count as itself. Name a different model.' });
  assert.throws(() => rules.plan([{ name: 'This computer', row }], form({ source: 'alias' })),
    { message: 'Name the model to count claude-x as on This computer.' });
});

test('a blank model to count as keeps the one an environment already has', () => {
  const row = { price: null, alias: 'claude-y' };
  assert.equal(rules.plan([{ name: 'This computer', row }], form({ source: 'alias' }))[0].change, null);
});

test('no price removes both rates and the model it counts as', () => {
  const row = { price: rates(1, 2, 0, 0), alias: 'claude-y' };
  same(plan([{ name: 'This computer', row }], form({ source: 'none' }))[0].edit, NONE);
});

test('fast rates are all or nothing, and can be removed', () => {
  const row = { price: rates(3, 15, 0.3, 3.75), alias: null };
  assert.throws(() => rules.plan([{ name: 'This computer', row }], form({ rates: typed({}, { input: '6' }) })),
    { message: 'Fast rates need all four prices. Enter the fast output price for This computer.' });
  const withFast = { price: { ...rates(3, 15, 0.3, 3.75), fast: rates(6, 30, 0.6, 7.5) }, alias: null };
  same(plan([{ name: 'This computer', row: withFast }], form({ dropFast: true }))[0].edit,
    { price: rates(3, 15, 0.3, 3.75), alias: null });
  same(plan([{ name: 'This computer', row: withFast }], form({ rates: typed({}, { input: '7' }) }))[0].edit,
    { price: { ...rates(3, 15, 0.3, 3.75), fast: rates(7, 30, 0.6, 7.5) }, alias: null });
});

test('prices are USD per million tokens, 0 or more', () => {
  for (const value of ['-1', 'abc', '0x10', 'Infinity']) {
    assert.throws(() => rules.plan([{ name: 'This computer', row: NONE }],
      form({ rates: typed({ input: value, output: '1', read: '0', write: '0' }) })),
    { message: 'Input: enter dollars per million tokens, 0 or more.' });
  }
});

test('the comparison lists each environment’s value where they differ', () => {
  const targets = [
    { name: 'This computer', row: { price: rates(3, 15, 0.3, 3.75), alias: null } },
    { name: 'studio', row: { price: rates(2.5, 15, 0.3, 3.75), alias: null } },
  ];
  const view = rules.compare(targets);
  same(view.source, { same: true, value: 'rates' });
  same(view.rates.standard.output, { same: true, value: 15 });
  same(view.rates.standard.input, { same: false,
    values: [{ name: 'This computer', value: 3 }, { name: 'studio', value: 2.5 }] });
  same(view.rates.fast.input, { same: true, value: null });
});

test('saved rows from earlier versions load: a model with both counts as the other model', () => {
  same(rules.compare([{ name: 'This computer', row: { price: rates(1, 2, 0, 0), alias: 'y' } }]).source,
    { same: true, value: 'alias' });
  same(rules.compare([{ name: 'This computer', row: NONE }]).source, { same: true, value: 'none' });
});

test('model IDs follow the stored rule', () => {
  assert.equal(rules.validModel('claude-x'), true);
  for (const id of ['', ' claude-x', 'claude\u0007x']) assert.equal(rules.validModel(id), false);
});
