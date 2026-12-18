// Pure maths for the Subscription limits cards. It implements the
// pooled-capacity spec at the top of pools.js and touches no page state, so
// tests/usage_pools.test.mjs can run it in Node (BNLE-123).
var bruhsPoolMath = (() => {
  const PERIODS = ['Session', 'Weekly', 'Monthly', 'Other'];
  const MINUTE = 60;
  const QUARTER_HOUR = 15 * MINUTE;
  // A pace needs this share of the window behind it before it says anything.
  const PACE_MIN_ELAPSED = 0.05;

  // Vendor facts: provider window ids and lengths. 300 minutes is the
  // five-hour session, 10080 a week, 43200 a 30-day month.
  function period(w) {
    const provider = w.provider.toLowerCase();
    const name = w.name.toLowerCase();
    const minutes = w.duration_minutes;
    if (provider === 'cursor') return 'Monthly';
    if (provider === 'grok') {
      // Grok's window id is its period; reports from before ids named it.
      const id = ['weekly', 'monthly'].includes(w.window_id) ? w.window_id : name;
      return { weekly: 'Weekly', monthly: 'Monthly' }[id] ?? 'Other';
    }
    if (provider === 'codex') {
      if (name === 'individual' || minutes >= 43200) return 'Monthly';
      return minutes >= 10080 ? 'Weekly' : 'Session';
    }
    if (minutes === 300 || ['session', '5-hour', 'five_hour'].includes(name)) return 'Session';
    if (minutes === 10080 || /^(weekly|seven_day)/.test(name)) return 'Weekly';
    if (minutes === 43200 || /^monthly/.test(name) || name === 'go · monthly') return 'Monthly';
    return 'Other';
  }

  // Generic window names say nothing the period doesn't; scoped ones keep
  // their scope in brackets (no separator characters in Bruhs UI text).
  const GENERIC = new Set(['primary', 'secondary', 'session', '5-hour', 'five hour',
    'seven day', 'weekly', 'monthly']);
  function label(w, p) {
    if (w.provider.toLowerCase() === 'codex' && w.name === 'individual') return 'Monthly credits';
    const scoped = /^seven_day_(.+)$/.exec(w.name);
    if (scoped) return 'Weekly (' + scoped[1].replaceAll('_', ' ') + ')';
    const name = w.name.replaceAll('_', ' ');
    if (p !== 'Other' && GENERIC.has(name.toLowerCase())) return p;
    return name.charAt(0).toUpperCase() + name.slice(1);
  }

  // Plan sizes, only where the provider publishes a ratio. Anthropic sells
  // Max as 5x and 20x Pro's per-session usage. OpenAI publishes no ratio
  // between Codex plans, so Codex accounts count equally.
  const PLAN_SIZES = {
    Claude: { Session: { pro: 1, max: 5, ultra: 20 } },
  };
  function planSize(account, p) {
    return PLAN_SIZES[account.provider]?.[p]?.[account.plan?.toLowerCase()];
  }

  // Codex numbers its windows by slot (primary, secondary), and a slot holds
  // a different limit on different plans, so Codex pools by period alone.
  // Other providers name the limit itself, so their ids keep pools apart.
  function poolKey(account, w, p) {
    if (account.provider === 'Codex') return p;
    return p + '/' + (w.window_id ?? label(w, p));
  }

  // The all-model weekly window that caps this account's sessions.
  function weeklyCap(account) {
    return account.windows.find(w => {
      if (period(w) !== 'Weekly') return false;
      if (account.provider === 'Codex') return true;
      return account.provider === 'Claude' && ['weekly', 'seven_day'].includes(w.name.toLowerCase());
    });
  }

  const share = used => Math.min(1, Math.max(0, 1 - used / 100));

  function member(account, w, p, size, now) {
    const m = {
      account, size, window: w,
      left: share(w.used_percent),
      resetsAt: w.resets_at,
      length: w.duration_minutes > 0 ? w.duration_minutes * MINUTE : null,
      refillAt: w.resets_at,
      refillTo: 1,
      waitsOn: null,
    };
    const week = p === 'Session' ? weeklyCap(account) : null;
    if (!week || week.used_percent < 100) return m;
    // The week is spent: nothing in this session is usable until it resets.
    m.waitsOn = week;
    m.left = 0;
    if (week.resets_at == null || week.resets_at <= now) {
      m.refillAt = null;
      return m;
    }
    if (w.resets_at == null || w.resets_at <= week.resets_at) {
      m.refillAt = week.resets_at;
    } else if (w.used_percent < 100) {
      m.refillAt = week.resets_at;
      m.refillTo = share(w.used_percent);
    }
    return m;
  }

  // Share of its own capacity an account uses per second, or null while the
  // window is too young (or untimed) to call a pace.
  function rate(m, now) {
    if (m.waitsOn || !m.length || m.resetsAt == null || m.resetsAt <= now) return null;
    const elapsed = now - (m.resetsAt - m.length);
    if (elapsed < PACE_MIN_ELAPSED * m.length) return null;
    return (1 - share(m.window.used_percent)) / elapsed;
  }

  function buildPools(input, now) {
    const accounts = [...input].sort((a, b) =>
      a.label.localeCompare(b.label, undefined, { sensitivity: 'base' }) ||
      a.sources.join().localeCompare(b.sources.join()));
    const pools = new Map();
    for (const account of accounts) {
      for (const w of account.windows) {
        const p = period(w);
        let key = poolKey(account, w, p);
        if (pools.get(key)?.members.has(account)) key += '/' + w.name;
        if (!pools.has(key)) {
          pools.set(key, { key, id: w.window_id ?? null, period: p, label: label(w, p),
            members: new Map() });
        }
        pools.get(key).members.set(account, { w, p });
      }
    }
    for (const pool of pools.values()) {
      const entries = [...pool.members];
      pool.equal = entries.some(([account]) => planSize(account, pool.period) === undefined);
      for (const [account, { w, p }] of entries) {
        const size = pool.equal ? 1 : planSize(account, p);
        pool.members.set(account, member(account, w, p, size, now));
      }
      const members = [...pool.members.values()];
      pool.capacity = members.reduce((sum, m) => sum + m.size, 0);
      pool.left = members.reduce((sum, m) => sum + m.size * m.left, 0) / pool.capacity;
      for (const m of members) {
        m.adds = m.refillAt != null && m.refillAt > now && m.refillTo > m.left
          ? m.size * (m.refillTo - m.left) / pool.capacity : 0;
      }
      // Accounts that reset at the same moment refill together.
      const due = members.filter(m => m.adds > 0);
      const at = due.length ? Math.min(...due.map(m => m.refillAt)) : null;
      pool.next = at == null ? null
        : { at, adds: due.filter(m => m.refillAt === at).reduce((sum, m) => sum + m.adds, 0) };
    }
    const ordered = [...pools.values()].sort((a, b) =>
      PERIODS.indexOf(a.period) - PERIODS.indexOf(b.period));
    return { accounts, pools: ordered };
  }

  const roundTo = (value, step) => Math.round(value / step) * step;

  // Where the pool stands at its next refill if the current pace holds: the
  // time it runs out, or the share left when capacity next comes back.
  function outlook(pool, now) {
    const members = [...pool.members.values()];
    let burn = 0;
    let paced = false;
    for (const m of members) {
      const r = rate(m, now);
      if (r == null) continue;
      paced = true;
      burn += m.size * r / pool.capacity;
    }
    if (!paced) return null;
    const resets = members.map(m => m.refillAt).filter(at => at != null && at > now);
    const refillAt = pool.next?.at ?? (resets.length ? Math.min(...resets) : null);
    if (refillAt == null) return null;
    const leftAtRefill = pool.left - burn * (refillAt - now);
    if (leftAtRefill <= 0 && burn > 0) {
      return { emptyAt: roundTo(now + pool.left / burn, QUARTER_HOUR), refillAt };
    }
    return { leftAtRefill: roundTo(leftAtRefill * 100, 5) / 100, refillAt };
  }

  // The same projection for one account on its own, up to its own refill.
  function accountOutlook(m, now) {
    return outlook({ members: new Map([[m.account, m]]), capacity: m.size, left: m.left,
      next: m.adds > 0 ? { at: m.refillAt } : null }, now);
  }

  // Measured shares round down, so a card never shows more than is left.
  const percent = fraction => Math.floor(fraction * 100 + 1e-9);

  // Cursor's docs: plans split included usage into two monthly pools, one
  // for first-party models and one for third-party models; some plans have
  // a single pool. Its usage API reports each pool and their total.
  const CURSOR = {
    totalPercentUsed: ['Included usage', 'Everything your plan includes this billing cycle.'],
    autoPercentUsed: ['First-party models',
      'Composer, Auto and the other models Cursor lists as first-party.'],
    apiPercentUsed: ['Third-party models', 'Models from other providers, such as Claude, GPT and Gemini.'],
  };
  function samePool(a, b) {
    if (!a || !b || a.members.size !== b.members.size) return false;
    return [...a.members].every(([account, m]) => {
      const peer = b.members.get(account);
      return peer && peer.window.used_percent === m.window.used_percent &&
        peer.window.resets_at === m.window.resets_at;
    });
  }
  function cursorCards(pools) {
    const byId = new Map(pools.map(pool => [pool.id, pool]));
    const card = id => byId.has(id) &&
      { ...byId.get(id), label: CURSOR[id][0], description: CURSOR[id][1] };
    const total = byId.get('totalPercentUsed');
    const first = byId.get('autoPercentUsed');
    const third = byId.get('apiPercentUsed');
    const others = pools.filter(pool => !Object.hasOwn(CURSOR, pool.id));
    let shown;
    if (first && third) shown = [card('autoPercentUsed'), card('apiPercentUsed')];
    else if (total && samePool(total, first ?? third)) shown = [card('totalPercentUsed')];
    else shown = Object.keys(CURSOR).map(card).filter(Boolean);
    return [...shown, ...others];
  }

  return { period, label, planSize, buildPools, outlook, accountOutlook, percent, cursorCards, PERIODS };
})();
