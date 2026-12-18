// One account's details, opened from its bar segment or its row below the
// bar. A nonmodal panel: hover previews it, a click or Enter pins it.
function createPoolAccountPopover({ showCredit, countdown, clock, outlookText }) {
  const panel = el('div');
  panel.id = 'pool-account-popup';
  panel.className = 'pool-info';
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-labelledby', 'pool-account-name');
  panel.tabIndex = -1;
  panel.setAttribute('popover', 'manual');
  panel.hidden = true;
  document.body.append(panel);
  let anchor = null;
  let pinned = false;
  let enterTimer;
  let leaveTimer;

  function clearTimers() {
    clearTimeout(enterTimer);
    clearTimeout(leaveTimer);
  }
  function close(restoreFocus = false) {
    clearTimers();
    if (!anchor) return;
    const trigger = anchor;
    anchor = null;
    pinned = false;
    trigger.setAttribute('aria-expanded', 'false');
    panel.hidePopover?.();
    panel.hidden = true;
    panel.replaceChildren();
    document.body.append(panel);
    if (restoreFocus && trigger.isConnected) trigger.focus({ preventScroll: true });
  }
  function position() {
    if (!anchor) return;
    const bounds = anchor.getBoundingClientRect();
    const width = document.documentElement.clientWidth;
    const height = document.documentElement.clientHeight;
    if (!bounds.width || bounds.bottom <= 0 || bounds.top >= height) {
      close();
      return;
    }
    const box = panel.getBoundingClientRect();
    const left = bounds.left + (bounds.width - box.width) / 2;
    const below = bounds.bottom + 5;
    const top = below + box.height <= height - 6 || below < height - bounds.top
      ? below : bounds.top - box.height - 5;
    panel.style.left = Math.max(6, Math.min(left, width - box.width - 6)) + 'px';
    panel.style.top = Math.max(6, Math.min(top, height - box.height - 6)) + 'px';
  }
  // Emails are personal and the page may be on a shared screen, so an
  // account's email stays hidden until someone asks for it here.
  function emailRow(email) {
    const row = el('div');
    row.className = 'pool-email';
    const value = el('span', 'Email hidden');
    value.id = 'pool-account-email';
    const toggle = el('button', 'Show email');
    toggle.type = 'button';
    toggle.setAttribute('aria-controls', value.id);
    toggle.setAttribute('aria-expanded', 'false');
    toggle.onclick = () => {
      const show = toggle.getAttribute('aria-expanded') !== 'true';
      toggle.setAttribute('aria-expanded', String(show));
      toggle.textContent = show ? 'Hide email' : 'Show email';
      value.textContent = show ? email : 'Email hidden';
      value.classList.toggle('pool-hidden', !show);
    };
    value.classList.add('pool-hidden');
    row.append(value, toggle);
    return row;
  }
  function rows(entries) {
    const list = el('dl');
    for (const [label, value] of entries) {
      if (value != null && value !== '') list.append(el('dt', label), el('dd', value));
    }
    return list;
  }
  function title(account) {
    const plan = account.plan ? ' ' + account.plan.charAt(0).toUpperCase() + account.plan.slice(1) : '';
    return account.provider + plan;
  }
  function open(trigger, account, m, context, keyboard) {
    close();
    anchor = trigger;
    const heading = el('strong', title(account));
    heading.id = 'pool-account-name';
    panel.replaceChildren(heading);
    if (account.email) panel.append(emailRow(account.email));
    const now = Date.now() / 1000;
    const reset = m.resetsAt != null && m.resetsAt > now
      ? clock(m.resetsAt) + ', ' + countdown(m.resetsAt) : null;
    const refill = m.refillAt != null && m.refillAt > now ? clock(m.refillAt) : null;
    panel.append(rows([
      ['Account', account.email ? null : account.label],
      ['Left', Math.floor(m.left * 100 + 1e-9) + '%'],
      ['Resets', reset],
      ['Waiting on', m.waitsOn ? 'Weekly limit' + (refill ? ', back ' + refill : '') : null],
      ['At this pace', outlookText(context.outlook, 'reset')],
      ['Brings back', context.pooled && m.adds > 0
        ? Math.floor(m.adds * 100) + '% of the pool at ' + refill : null],
      ['Workspace', account.workspace],
      ['Reported by', account.sources.join(', ')],
    ]));
    if (account.credits) {
      const bank = el('div');
      bank.className = 'pool-bank';
      const count = el('span', account.credits + ' reset credit' + (account.credits === 1 ? '' : 's'));
      bank.append(count);
      if (account.reset) {
        if (account.reset.expires > 0) count.title = 'The next one expires ' + clock(account.reset.expires);
        const use = el('button', 'Reset limits');
        use.type = 'button';
        use.onclick = () => {
          close();
          showCredit(account, trigger);
        };
        bank.append(use);
      }
      panel.append(bank);
    }
    // In DOM order right after its trigger, so Tab moves into the panel next.
    trigger.after(panel);
    panel.hidden = false;
    trigger.setAttribute('aria-expanded', 'true');
    panel.showPopover?.();
    position();
    if (keyboard) (panel.querySelector('button') ?? panel).focus({ preventScroll: true });
  }
  function scheduleClose() {
    clearTimers();
    if (!pinned && !panel.contains(document.activeElement))
      leaveTimer = setTimeout(() => close(), 160);
  }
  function bind(trigger, account, member, context) {
    trigger.setAttribute('aria-haspopup', 'dialog');
    trigger.setAttribute('aria-expanded', 'false');
    trigger.setAttribute('aria-controls', panel.id);
    trigger.onpointerenter = (event) => {
      if (event.pointerType !== 'mouse') return;
      clearTimers();
      if (anchor !== trigger && !pinned && !panel.contains(document.activeElement))
        enterTimer = setTimeout(() => open(trigger, account, member, context, false), 300);
    };
    trigger.onpointerleave = scheduleClose;
    trigger.onclick = (event) => {
      clearTimers();
      if (anchor === trigger && pinned) {
        close(true);
        return;
      }
      open(trigger, account, member, context, event.detail === 0);
      pinned = true;
    };
  }
  panel.onpointerenter = clearTimers;
  panel.onpointerleave = scheduleClose;
  document.addEventListener('pointerdown', (event) => {
    if (anchor && !anchor.contains(event.target) && !panel.contains(event.target)) close();
  }, true);
  document.addEventListener('focusin', (event) => {
    if (anchor && event.target !== anchor && !panel.contains(event.target)) close();
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && anchor) {
      event.preventDefault();
      close(pinned || panel.contains(document.activeElement));
    }
  });
  window.addEventListener('resize', position);
  document.addEventListener('scroll', position, true);
  window.addEventListener('blur', () => close());
  window.addEventListener('hashchange', () => close());
  return { bind, close, isOpen: () => anchor !== null };
}
