// Run with node --test crates/bruhs-server/tests/usage_pools.test.mjs
// The pooled-capacity spec these cases follow is at the top of
// src/routes/agent_extensions/pools.js (BNLE-123).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const source = readFileSync(
  new URL('../src/routes/agent_extensions/pool_math.js', import.meta.url), 'utf8');
const scope = {};
runInNewContext(source, scope);
const math = scope.bruhsPoolMath;

const HOUR = 3600;
const now = 1_000_800; // On a quarter hour, so rounded clock times stay exact.

function account(provider, label, windows, extra = {}) {
  return { provider, label, plan: null, sources: ['This computer'], windows, ...extra };
}
function window(provider, name, used, { minutes = 300, resetsIn = HOUR, id } = {}) {
  return {
    provider, name, window_id: id, used_percent: used, duration_minutes: minutes,
    resets_at: resetsIn == null ? null : now + resetsIn, observed_at: now,
  };
}
// Arrays built inside the VM context have another realm's prototype.
const same = (actual, expected) =>
  assert.deepEqual(JSON.parse(JSON.stringify(actual)), expected);
const pool = (pools, period) => pools.find(p => p.period === period);

test('provider window lengths name the period', () => {
  const claude = (name, minutes) => math.period(window('Claude', name, 0, { minutes }));
  assert.equal(claude('five_hour', 300), 'Session');
  assert.equal(claude('seven_day', 10080), 'Weekly');
  assert.equal(claude('seven_day_opus', 10080), 'Weekly');
  assert.equal(math.period(window('Codex', 'primary', 0, { minutes: 300 })), 'Session');
  assert.equal(math.period(window('Codex', 'secondary', 0, { minutes: 10080 })), 'Weekly');
  assert.equal(math.period(window('Codex', 'individual', 0, { minutes: null })), 'Monthly');
  assert.equal(math.period(window('Cursor', 'Total', 0, { minutes: null })), 'Monthly');
  assert.equal(math.period(window('Grok', 'weekly', 0, { minutes: null })), 'Weekly');
  // Grok names its period in the window id; older reports put it in the name.
  assert.equal(math.period(window('Grok', 'SuperGrok', 0, { minutes: null, id: 'monthly' })), 'Monthly');
  assert.equal(math.period(window('Grok', 'Weekly', 0, { minutes: null, id: 'period' })), 'Weekly');
  assert.equal(math.period(window('Grok', 'Usage limit', 0, { minutes: null, id: 'period' })), 'Other');
  assert.equal(math.period(window('Grok', 'Weekly', 0, { minutes: null, id: 'subscription' })), 'Weekly');
});

test('one account: left is what the provider reports, rounded down', () => {
  const { pools } = math.buildPools(
    [account('Claude', 'a', [window('Claude', 'five_hour', 37.4)])], now);
  const session = pool(pools, 'Session');
  assert.equal(math.percent(session.left), 62);
});

test('pooled left is capacity weighted by plan size when every plan is known', () => {
  // Anthropic publishes Max 5x as five times Pro's session capacity.
  const pro = account('Claude', 'pro', [window('Claude', 'five_hour', 100)], { plan: 'pro' });
  const max = account('Claude', 'max', [window('Claude', 'five_hour', 0)], { plan: 'max' });
  const { pools } = math.buildPools([pro, max], now);
  const session = pool(pools, 'Session');
  assert.equal(session.equal, false);
  // (1·0 + 5·1) / 6 left.
  assert.ok(Math.abs(session.left - 5 / 6) < 1e-9);
});

test('accounts count equally when any plan size is unknown, and the pool says so', () => {
  const pro = account('Claude', 'pro', [window('Claude', 'five_hour', 100)], { plan: 'pro' });
  const team = account('Claude', 'team', [window('Claude', 'five_hour', 0)], { plan: 'team' });
  const { pools } = math.buildPools([pro, team], now);
  const session = pool(pools, 'Session');
  assert.equal(session.equal, true);
  assert.equal(session.left, 0.5);
});

test('Codex windows pool by period, whatever slot reports them', () => {
  const plus = account('Codex', 'plus', [
    window('Codex', 'primary', 20, { minutes: 300 }),
    window('Codex', 'secondary', 40, { minutes: 10080, resetsIn: 3 * 24 * HOUR }),
  ]);
  const pro = account('Codex', 'pro', [
    window('Codex', 'primary', 10, { minutes: 10080, resetsIn: 2 * 24 * HOUR }),
  ]);
  const { pools } = math.buildPools([plus, pro], now);
  same(pools.map(p => [p.period, p.members.size]), [['Session', 1], ['Weekly', 2]]);
});

test('other providers keep windows with different ids apart', () => {
  const a = account('Claude', 'a', [
    window('Claude', 'seven_day', 10, { minutes: 10080 }),
    window('Claude', 'seven_day_opus', 50, { minutes: 10080 }),
  ]);
  const { pools } = math.buildPools([a], now);
  same(pools.map(p => p.label), ['Weekly', 'Weekly (opus)']);
});

test('accounts keep a stable order by name, not by reset time', () => {
  const b = account('Claude', 'b@x', [window('Claude', 'five_hour', 0, { resetsIn: 60 })]);
  const a = account('Claude', 'A@x', [window('Claude', 'five_hour', 0, { resetsIn: 4 * HOUR })]);
  same(math.buildPools([b, a], now).accounts.map(x => x.label), ['A@x', 'b@x']);
});

test('an exhausted weekly limit empties the session until the week resets', () => {
  const a = account('Claude', 'a', [
    window('Claude', 'five_hour', 30, { resetsIn: HOUR }),
    window('Claude', 'seven_day', 100, { minutes: 10080, resetsIn: 5 * HOUR }),
  ]);
  const { pools, accounts } = math.buildPools([a], now);
  const m = pool(pools, 'Session').members.get(accounts[0]);
  assert.equal(m.left, 0);
  assert.equal(m.refillAt, now + 5 * HOUR);
  assert.equal(m.refillTo, 1);
  assert.equal(m.waitsOn.name, 'seven_day');
});

test('a session that resets after the week refills only what it has left', () => {
  const a = account('Codex', 'a', [
    window('Codex', 'primary', 30, { resetsIn: 4 * HOUR }),
    window('Codex', 'secondary', 100, { minutes: 10080, resetsIn: HOUR }),
  ]);
  const { pools, accounts } = math.buildPools([a], now);
  const m = pool(pools, 'Session').members.get(accounts[0]);
  assert.equal(m.refillAt, now + HOUR);
  assert.equal(m.refillTo, 0.7);
});

test('a full session behind a full week refills when the session resets', () => {
  const a = account('Codex', 'a', [
    window('Codex', 'primary', 100, { resetsIn: 4 * HOUR }),
    window('Codex', 'secondary', 100, { minutes: 10080, resetsIn: HOUR }),
  ]);
  const { pools, accounts } = math.buildPools([a], now);
  const m = pool(pools, 'Session').members.get(accounts[0]);
  assert.equal(m.refillAt, now + 4 * HOUR);
  assert.equal(m.refillTo, 1);
});

test('the next refill is the earliest reset that adds capacity, in pool share', () => {
  const a = account('Claude', 'a', [window('Claude', 'five_hour', 80, { resetsIn: 2 * HOUR })]);
  const b = account('Claude', 'b', [window('Claude', 'five_hour', 40, { resetsIn: HOUR })]);
  const c = account('Claude', 'c', [window('Claude', 'five_hour', 0, { resetsIn: 30 * 60 })]);
  const session = pool(math.buildPools([a, b, c], now).pools, 'Session');
  assert.equal(session.next.at, now + HOUR);
  assert.ok(Math.abs(session.next.adds - 0.4 / 3) < 1e-9);
});

test('accounts that reset together refill together', () => {
  const a = account('Claude', 'a', [window('Claude', 'five_hour', 80, { resetsIn: HOUR })]);
  const b = account('Claude', 'b', [window('Claude', 'five_hour', 40, { resetsIn: HOUR })]);
  const session = pool(math.buildPools([a, b], now).pools, 'Session');
  assert.ok(Math.abs(session.next.adds - 0.6) < 1e-9);
});

test('pace needs a twentieth of the window behind it', () => {
  // 5-hour window, 10 minutes in: 1/30 of the window has passed.
  const early = window('Claude', 'five_hour', 30, { resetsIn: 5 * HOUR - 600 });
  const { pools } = math.buildPools([account('Claude', 'a', [early])], now);
  assert.equal(math.outlook(pool(pools, 'Session'), now), null);
});

test('a pace that empties the pool before the refill says when, to the quarter hour', () => {
  // Two hours in, 80% used: 40% an hour, so the last 20% lasts 30 minutes.
  const w = window('Claude', 'five_hour', 80, { resetsIn: 3 * HOUR });
  const { pools } = math.buildPools([account('Claude', 'a', [w])], now);
  const view = math.outlook(pool(pools, 'Session'), now);
  assert.equal(view.emptyAt, now + 30 * 60);
  assert.equal(view.refillAt, now + 3 * HOUR);
});

test('a pace that lasts to the refill says what will be left, to five points', () => {
  // Four hours in, 20% used: 5% an hour, one hour to go leaves 75%.
  const w = window('Claude', 'five_hour', 20, { resetsIn: HOUR });
  const { pools } = math.buildPools([account('Claude', 'a', [w])], now);
  const view = math.outlook(pool(pools, 'Session'), now);
  assert.equal(view.emptyAt, undefined);
  assert.equal(view.leftAtRefill, 0.75);
});

test('pooled pace is the capacity-weighted sum of account paces', () => {
  // Pro burns 50% an hour of its capacity, Max 10% an hour of its five-times capacity.
  const pro = account('Claude', 'pro', [window('Claude', 'five_hour', 100, { resetsIn: 3 * HOUR })], { plan: 'pro' });
  const max = account('Claude', 'max', [window('Claude', 'five_hour', 20, { resetsIn: 3 * HOUR })], { plan: 'max' });
  const session = pool(math.buildPools([pro, max], now).pools, 'Session');
  // Pool rate (1·0.5 + 5·0.1)/6 = 1/6 an hour; left (0 + 5·0.8)/6 = 2/3; empty in 4 hours,
  // after the three-hour refill, so it reports what is left then: 2/3 − 3/6 = 1/6 → 15%.
  const view = math.outlook(session, now);
  assert.equal(view.emptyAt, undefined);
  assert.equal(view.leftAtRefill, 0.15);
});

test('an account on its own projects against its own reset', () => {
  // In a pool with a fresh Max account, the Pro account still runs out by itself.
  const pro = account('Claude', 'pro', [window('Claude', 'five_hour', 80, { resetsIn: 3 * HOUR })], { plan: 'pro' });
  const max = account('Claude', 'max', [window('Claude', 'five_hour', 0, { resetsIn: 3 * HOUR })], { plan: 'max' });
  const { pools, accounts } = math.buildPools([pro, max], now);
  const m = pool(pools, 'Session').members.get(accounts.find(a => a.label === 'pro'));
  same(math.accountOutlook(m, now), { emptyAt: now + 30 * 60, refillAt: now + 3 * HOUR });
});

test('Cursor shows its split pools and drops the total they add up to', () => {
  const windows = [['totalPercentUsed', 30], ['autoPercentUsed', 20], ['apiPercentUsed', 60]]
    .map(([id, used]) => window('Cursor', id, used, { id, minutes: null }));
  const { pools } = math.buildPools([account('Cursor', 'a', windows)], now);
  const cards = math.cursorCards(pools);
  same(cards.map(c => c.label), ['First-party models', 'Third-party models']);
  assert.ok(cards.every(c => c.description));
});

test('Cursor with one shared pool shows one card for included usage', () => {
  const windows = [['totalPercentUsed', 30], ['autoPercentUsed', 30]]
    .map(([id, used]) => window('Cursor', id, used, { id, minutes: null }));
  const { pools } = math.buildPools([account('Cursor', 'a', windows)], now);
  same(math.cursorCards(pools).map(c => c.label), ['Included usage']);
  const only = window('Cursor', 'totalPercentUsed', 30, { id: 'totalPercentUsed', minutes: null });
  const single = math.buildPools([account('Cursor', 'a', [only])], now).pools;
  same(math.cursorCards(single).map(c => c.label), ['Included usage']);
});

test('Cursor keeps the total when only one split pool differs from it', () => {
  const windows = [['totalPercentUsed', 30], ['autoPercentUsed', 10]]
    .map(([id, used]) => window('Cursor', id, used, { id, minutes: null }));
  const { pools } = math.buildPools([account('Cursor', 'a', windows)], now);
  same(math.cursorCards(pools).map(c => c.label),
    ['Included usage', 'First-party models']);
});
