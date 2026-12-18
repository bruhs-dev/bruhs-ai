// Subscription limits: the Bruhs spec for pooled capacity (BNLE-123).
//
// A pool is what a person can draw on for one kind of limit across every
// account they have signed in with one provider: all their five-hour
// sessions are one pool, all their weekly limits another. Windows join a
// pool when they meter the same limit (poolKey in pool_math.js); the
// provider's window ids and lengths decide that.
//
// Capacity. Each account brings its plan's size: 1 for the provider's base
// plan, or the ratio the provider publishes (Anthropic sells Max as 5x and
// 20x Pro per session). If any account's size is unknown, every account
// counts as 1 and the card says so, instead of mixing published and guessed
// sizes.
//   pool left = Σ size × left / Σ size, where left = 1 − used as reported.
// An account whose all-model weekly limit is spent has no usable session,
// whatever its session window says, until the week resets.
//
// Refills. When an account's window resets, its share comes back:
//   adds = size × (left after the reset − left now) / Σ size.
// The card names the next refill that adds anything.
//
// Pace. An account's pace is the share it has used divided by the time its
// window has been open; there is none until a twentieth of the window has
// passed. The pool's pace is Σ size × pace / Σ size. Bruhs runs the pool
// forward at that pace to its next refill and says either when it runs out,
// to the quarter hour, or how much will be left then, to five points. It
// doesn't project past a refill: what happens next depends on the person.
//
// Rounding. Measured shares round down, so a card never shows more than is
// there. Projections are estimates and round to the nearest step.
(() => {
  const math = bruhsPoolMath;
  const host = document.getElementById('pool-results');
  const refresh = document.getElementById('pool-refresh');
  const status = document.getElementById('pool-status');
  const dialog = document.getElementById('pool-dialog');
  const confirm = document.getElementById('pool-confirm');
  const cancel = document.getElementById('pool-cancel');
  let pending = null;
  let lastCheck = 0;
  let chosen = null;
  let opener = null;

  const nowSeconds = () => Date.now() / 1000;
  const time = { hour: '2-digit', minute: '2-digit' };
  const formats = {
    today: new Intl.DateTimeFormat(undefined, time),
    week: new Intl.DateTimeFormat(undefined, { weekday: 'short', ...time }),
    later: new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', ...time }),
  };
  // A wall-clock time, with as much date as it needs to be unambiguous.
  function clock(at) {
    const date = new Date(at * 1000);
    const today = new Date();
    if (date.toDateString() === today.toDateString()) return formats.today.format(date);
    return (at - today / 1000 < 6 * 86400 ? formats.week : formats.later).format(date);
  }
  function countdown(at) {
    const minutes = Math.max(0, Math.floor((at - nowSeconds()) / 60));
    if (!minutes) return 'now';
    if (minutes < 60) return 'in ' + minutes + 'm';
    if (minutes < 1440) return 'in ' + Math.floor(minutes / 60) + 'h ' + (minutes % 60) + 'm';
    return 'in ' + Math.floor(minutes / 1440) + 'd ' + Math.floor((minutes % 1440) / 60) + 'h';
  }
  // The outlook in words. `refill` names what comes back at the horizon.
  function outlookText(view, refill) {
    if (!view) return null;
    if (view.emptyAt != null) return 'Runs out around ' + clock(view.emptyAt);
    return 'About ' + Math.round(view.leftAtRefill * 100) + '% left at ' + refill;
  }
  const accountPopup = createPoolAccountPopover({ showCredit, countdown, clock, outlookText });

  function initials(account) {
    const text = account.email || account.label;
    const at = text.indexOf('@');
    return (at > 0 ? text.slice(0, Math.min(2, at)) : text.replace(/\.json$/i, '').slice(0, 2))
      .toLowerCase();
  }
  function badge(account) {
    const mark = el('span', initials(account));
    mark.className = 'pool-avatar';
    let hue = 0;
    for (const char of account.email || account.label) hue = (hue * 37 + char.codePointAt(0)) % 360;
    mark.style.setProperty('--hue', hue);
    mark.setAttribute('aria-hidden', 'true');
    return mark;
  }
  // What assistive tech hears for an account: its badge, and its plan.
  function accountName(account) {
    const name = account.email ? 'Account ' + initials(account) : account.label;
    return account.plan ? name + ', ' + account.plan + ' plan' : name;
  }

  function showCredit(account, trigger) {
    chosen = account.reset;
    opener = trigger;
    document.getElementById('pool-choice').textContent = chosen.hub + ', ' + account.label;
    document.getElementById('pool-action-status').textContent = '';
    confirm.textContent = 'Spend credit';
    dialog.showModal();
    cancel.focus();
  }

  function segmentFor(pool, account, column, accounts, now) {
    const m = pool.members.get(account);
    const segment = el(m ? 'button' : 'span');
    segment.className = 'pool-segment';
    segment.style.gridColumn = String(column);
    if (!m) {
      if (pool.period === 'Monthly' && account.zero_spend_cap) {
        segment.classList.add('pool-zero-cap');
        segment.textContent = '$0 cap';
        segment.setAttribute('role', 'img');
        segment.setAttribute('aria-label', accountName(account) + ' has a $0 monthly spend cap');
      } else {
        segment.classList.add('pool-missing');
        segment.setAttribute('aria-hidden', 'true');
      }
      return [segment];
    }
    const left = math.percent(m.left);
    const fill = el('span');
    fill.className = 'pool-fill';
    fill.style.width = left + '%';
    segment.append(fill);
    if (m.adds > 0) {
      const refill = el('span');
      refill.className = 'pool-refill';
      refill.style.width = Math.round((m.refillTo - m.left) * 100) + '%';
      refill.style.insetInlineStart = left + '%';
      segment.append(refill);
    }
    const view = math.accountOutlook(m, now);
    const reset = m.resetsAt != null && m.resetsAt > now ? 'resets ' + countdown(m.resetsAt) : '';
    const description = [accountName(account), left + '% left',
      m.waitsOn ? 'waiting on its weekly limit' : reset,
      outlookText(view, 'reset'),
      account.credits ? account.credits + ' reset credit' + (account.credits === 1 ? '' : 's') : '',
    ].filter(Boolean).join(', ');
    const inline = el('span');
    inline.className = 'pool-inline';
    if (accounts.length > 1) inline.append(badge(account));
    inline.append(el('b', left + '%'));
    if (reset) inline.append(el('small', reset));
    segment.append(inline);
    segment.type = 'button';
    segment.setAttribute('aria-label', description);
    const context = { pooled: accounts.length > 1, outlook: view };
    accountPopup.bind(segment, account, m, context);

    // Below the bar on narrow cards: the same account, as a labelled row.
    const row = el('button');
    row.type = 'button';
    row.className = 'pool-account';
    row.style.gridRow = String(column + 1);
    row.append(badge(account), el('span', account.email ? initials(account) : account.label),
      el('b', left + '%'));
    if (reset) row.append(el('small', reset));
    row.setAttribute('aria-label', description);
    accountPopup.bind(row, account, m, context);
    return [segment, row];
  }

  function drawPool(pool, accounts, now) {
    const card = el('article');
    card.className = 'pool-card';
    const summary = el('div');
    summary.className = 'pool-summary';
    if (pool.label) summary.append(el('strong', pool.label));
    const amount = el('p');
    amount.className = 'pool-amount';
    amount.append(el('b', math.percent(pool.left) + '%'), el('span', 'left'));
    summary.append(amount);
    const view = math.outlook(pool, now);
    const multiple = pool.members.size > 1;
    const projection = outlookText(view, multiple ? 'the next refill' : 'reset');
    if (projection) {
      const line = el('small', projection);
      line.className = view.emptyAt != null ? 'pool-outlook pool-short' : 'pool-outlook';
      summary.append(line);
    }
    if (pool.next && multiple) {
      summary.append(el('small', Math.floor(pool.next.adds * 100) + '% comes back at ' +
        clock(pool.next.at)));
    }
    if (pool.equal && multiple) {
      summary.append(el('small', 'Accounts count equally: their plan sizes aren’t published.'));
    }
    const track = el('div');
    track.className = 'pool-track';
    track.style.setProperty('--pool-columns', accounts.length);
    accounts.forEach((account, i) => track.append(...segmentFor(pool, account, i + 1, accounts, now)));
    const column = el('div');
    column.className = 'pool-column';
    column.append(track);
    card.append(summary, column);
    if (pool.description) {
      const note = el('small', pool.description);
      note.className = 'pool-description';
      card.append(note);
    }
    return card;
  }

  let desktopLinks = false;
  window.addEventListener('message', (event) => {
    if (
      event.source === window.parent &&
      event.origin === location.origin &&
      event.data?.type === 'bruhs:usage-links-ready'
    )
      desktopLinks = true;
  });
  function usagePage(page) {
    let url;
    try {
      url = new URL(page.url);
    } catch {
      return null;
    }
    if (!['https:', 'http:'].includes(url.protocol) || url.username || url.password) return null;
    const section = el('section');
    section.className = 'external-usage';
    const details = el('div');
    details.append(el('h4', page.label), el('small', page.sources.join(', ')));
    const link = el('a', 'Manage usage ↗');
    link.href = url.href;
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    link.setAttribute('aria-label', 'Manage usage for ' + page.label);
    link.onclick = (event) => {
      if (!desktopLinks) return;
      event.preventDefault();
      window.parent.postMessage({ type: 'bruhs:open-usage-page', url: link.href }, location.origin);
    };
    section.append(details, link);
    return section;
  }

  function draw(snapshot) {
    const now = nowSeconds();
    const byProvider = new Map();
    for (const account of snapshot.accounts) {
      if (!account.windows.length) continue;
      if (!byProvider.has(account.provider)) byProvider.set(account.provider, []);
      byProvider.get(account.provider).push(account);
    }
    const content = document.createDocumentFragment();
    for (const [name, list] of byProvider) {
      const { accounts, pools } = math.buildPools(list, now);
      const section = el('section');
      section.className = 'pool-provider';
      section.dataset.provider = name;
      const cards = name === 'Cursor' ? math.cursorCards(pools) : pools;
      section.append(el('h4', name), ...cards.map((pool) => drawPool(pool, accounts, now)));
      content.append(section);
    }
    const pages = (snapshot.external || []).map(usagePage).filter(Boolean);
    content.append(...pages);
    if (!byProvider.size && !pages.length && !snapshot.notices.length)
      content.append(el('p', 'No subscription limits reported.'));
    const notices = document.getElementById('pool-notices');
    const list = notices.querySelector('ul');
    const messages = snapshot.notices;
    if (messages.length !== list.children.length ||
        messages.some((message, i) => message !== list.children[i].textContent)) {
      notices.hidden = !messages.length;
      list.replaceChildren(...messages.map((message) => el('li', message)));
    }
    accountPopup.close();
    host.replaceChildren(content);
  }

  function reload() {
    if (pending) return pending;
    lastCheck = Date.now();
    refresh.disabled = true;
    status.textContent = 'Checking subscription limits…';
    pending = api('/usage/pools')
      .then((data) => {
        draw(data);
        status.textContent = '';
      })
      .catch((error) => {
        status.textContent = error.message;
      })
      .finally(() => {
        pending = null;
        refresh.disabled = false;
      });
    return pending;
  }
  function checkVisible() {
    if (
      (lastCheck > 0 && document.hidden) ||
      location.hash === '#providers' ||
      dialog.open ||
      Date.now() - lastCheck < 60000
    )
      return;
    // Leave the cards alone while someone is reading or tabbing through them.
    if (host.contains(document.activeElement) || accountPopup.isOpen()) return;
    reload();
  }
  refresh.onclick = reload;
  window.addEventListener('hashchange', checkVisible);
  document.addEventListener('visibilitychange', checkVisible);
  setInterval(checkVisible, 60000);
  checkVisible();
  cancel.onclick = () => dialog.close();
  dialog.oncancel = (event) => {
    if (confirm.disabled) event.preventDefault();
  };
  dialog.onclose = () => {
    if (opener?.isConnected) opener.focus();
    else refresh.focus();
  };
  confirm.onclick = async () => {
    if (!chosen || confirm.disabled) return;
    confirm.disabled = true;
    cancel.disabled = true;
    const actionStatus = document.getElementById('pool-action-status');
    actionStatus.textContent = 'Spending credit…';
    try {
      const message = await api('/usage/pools/reset/' + encodeURIComponent(chosen.handle), null);
      chosen = null;
      dialog.close();
      if (pending) await pending;
      await reload();
      status.textContent = [message, status.textContent].filter(Boolean).join(' ');
      refresh.focus();
    } catch (error) {
      if (error.status === 400) {
        chosen = null;
        dialog.close();
        await reload();
        status.textContent = [error.message, status.textContent].filter(Boolean).join(' ');
        refresh.focus();
      } else {
        actionStatus.textContent = error.message;
        confirm.textContent = 'Retry same credit';
      }
    } finally {
      confirm.disabled = false;
      cancel.disabled = false;
    }
  };
})();
