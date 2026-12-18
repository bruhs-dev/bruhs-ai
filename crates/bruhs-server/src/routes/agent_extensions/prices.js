// The Model prices form. What it may write, and what blank and differing
// fields mean, is the requirement at the top of price_rules.js (BNLE-123).
(() => {
  const rules = bruhsPriceRules;
  const form = $('price');
  const fields = form.elements;
  const saveButton = form.querySelector('button[value=save]');
  const readAgain = $('price-read');
  const SOURCES = {
    rates: 'uses its own rates',
    alias: 'counts as another model',
    none: 'has no price',
  };
  const targets = [{ key: null, name: 'This computer', chosen: true }];
  const dirty = new Set();
  let busy = true;
  let listingError = false;

  const path = target => '/usage/model-prices' +
    (target.key === null ? '' : '/' + encodeURIComponent(target.key));
  const chosen = () => targets.filter(target => target.chosen);
  const readable = () => chosen().filter(target => target.rows);
  const model = () => fields.model.value.trim();
  const rowsFor = id => readable().map(target =>
    ({ name: target.name, target, row: target.rows.get(id) ?? rules.NONE }));
  const input = (tier, field) => fields[tier + '-' + field];
  const money = value => '$' + value;

  // Fill every field the person hasn't typed in from what the chosen
  // environments hold for this model.
  function fill() {
    const id = model();
    const view = rules.compare(rowsFor(id));
    const differs = [];
    const list = (label, values, show) => differs.push(label + ' differs: ' +
      values.map(({ name, value }) => name + ' ' + show(value)).join(', '));
    if (!dirty.has('source')) {
      for (const radio of fields.source) radio.checked = view.source.same && radio.value === view.source.value;
      if (!view.source.same) {
        list('Pricing', view.source.values, value => SOURCES[value]);
      }
    }
    if (!dirty.has('alias')) {
      fields.alias.value = view.alias.same ? view.alias.value ?? '' : '';
      fields.alias.placeholder = view.alias.same ? '' : 'Differs, leave blank to keep';
      if (!view.alias.same && view.source.value !== 'none') {
        list('Model to count as', view.alias.values, value => value ?? '(none)');
      }
    }
    for (const tier of rules.TIERS) {
      for (const [field, , label] of rules.FIELDS) {
        const cell = input(tier, field);
        const value = view.rates[tier][field];
        if (dirty.has(cell.name)) continue;
        cell.value = value.same ? value.value ?? '' : '';
        cell.placeholder = value.same ? '' : 'Differs';
        if (!value.same) {
          const name = (tier === 'fast' ? 'Fast ' : '') + label;
          list(name.charAt(0).toUpperCase() + name.slice(1), value.values,
            value => value == null ? 'not set' : money(value));
        }
      }
    }
    const hasFast = rowsFor(id).some(({ row }) => row.price?.fast);
    $('price-drop-fast').hidden = !hasFast;
    if (!hasFast) fields.dropFast.checked = false;
    $('price-differs').replaceChildren(...differs.map(text => el('li', text)));
    showSource();
  }

  function showSource() {
    const source = fields.source.value;
    $('price-alias-field').hidden = source !== 'alias';
    $('price-rates').hidden = source !== 'rates';
    sync();
  }

  function sync() {
    const blocked = busy || !readable().length;
    for (const control of form.elements) control.disabled = blocked && control !== fields.model;
    fields.model.disabled = busy;
    saveButton.disabled = blocked;
    for (const box of $('price-targets').querySelectorAll('input')) box.disabled = busy;
    readAgain.hidden = !listingError && !chosen().some(target => target.issue || target.outcome === 'failed');
    readAgain.disabled = busy;
  }

  function drawTargets() {
    $('price-scope').hidden = targets.length < 2 && !listingError;
    $('price-targets').replaceChildren(...targets.map(target => {
      const label = el('label');
      const box = el('input');
      box.type = 'checkbox';
      box.checked = target.chosen;
      box.onchange = () => {
        target.chosen = box.checked;
        target.outcome = null;
        void act(() => Promise.all(chosen().filter(item => !item.rows).map(read)));
      };
      label.append(box, document.createTextNode(target.name));
      return label;
    }));
  }

  const OUTCOMES = {
    saved: 'Saved',
    same: 'Already had these prices',
    failed: 'Not saved',
    saving: 'Saving…',
    reading: 'Reading saved prices…',
  };
  function drawResults() {
    const lines = chosen().flatMap(target => {
      const outcome = target.issue && !target.outcome ? 'Couldn’t read saved prices' : OUTCOMES[target.outcome];
      if (!outcome) return [];
      const line = el('p');
      line.className = 'price-result';
      const state = el('span', outcome);
      if (target.issue) state.className = 'price-error';
      line.append(el('strong', target.name), state);
      if (target.issue) line.append(el('small', target.issue));
      return [line];
    });
    if (listingError) lines.push(el('small', 'Linked environments couldn’t be listed.'));
    $('price-results').replaceChildren(...lines);
  }

  async function read(target) {
    target.outcome = 'reading';
    target.issue = null;
    drawResults();
    try {
      target.rows = new Map(Object.entries(await api(path(target))));
      target.outcome = null;
    } catch (error) {
      target.rows = null;
      target.outcome = null;
      target.issue = error.message;
    }
    drawResults();
  }

  async function discover() {
    try {
      const known = new Set(targets.map(target => target.key));
      for (const link of await api('/usage/price-destinations')) {
        if (known.has(link.key)) continue;
        known.add(link.key);
        targets.push({ key: link.key, name: link.name, chosen: true });
      }
      listingError = false;
    } catch {
      listingError = true;
    }
    drawTargets();
  }

  async function act(work) {
    if (busy) return;
    busy = true;
    sync();
    try {
      await work();
    } catch (error) {
      say(error.message);
    } finally {
      busy = false;
      fill();
      drawResults();
    }
  }

  function snapshot() {
    const rates = {};
    for (const tier of rules.TIERS) {
      rates[tier] = {};
      for (const [field] of rules.FIELDS) rates[tier][field] = input(tier, field).value;
    }
    return {
      model: model(),
      source: fields.source.value || null,
      alias: fields.alias.value,
      dropFast: fields.dropFast.checked,
      rates,
    };
  }

  async function save(target, change) {
    if (!change) {
      target.outcome = 'same';
      return false;
    }
    target.outcome = 'saving';
    target.issue = null;
    drawResults();
    try {
      await api(path(target), [change]);
      if (rules.sameRow(change.edit, rules.NONE)) target.rows.delete(change.model);
      else target.rows.set(change.model, change.edit);
      target.outcome = 'saved';
      return target.key === null;
    } catch (error) {
      target.outcome = 'failed';
      target.issue = error.message;
      return false;
    }
  }

  form.onsubmit = event => {
    event.preventDefault();
    if (busy) return;
    const list = rowsFor(model());
    let planned;
    try {
      planned = rules.plan(list, snapshot());
    } catch (error) {
      say(error.message);
      return;
    }
    void act(async () => {
      const wrote = await Promise.all(planned.map(({ change }, i) => save(list[i].target, change)));
      const failed = chosen().filter(target => target.outcome === 'failed');
      dirty.clear();
      say(failed.length ? 'Some environments weren’t saved. Read their saved prices again, then retry.'
        : planned.some(({ change }) => change) ? 'Prices saved.' : 'Nothing to change.');
      if (wrote.includes(true)) {
        try {
          await loadUsage();
        } catch {
          say('Prices saved. Usage totals couldn’t be refreshed.');
        }
      }
    });
  };

  form.oninput = event => {
    const name = event.target.name;
    if (!name || name === 'model') return;
    dirty.add(name);
    if (name === 'source') showSource();
  };
  fields.model.onchange = () => {
    dirty.clear();
    for (const target of targets) if (target.outcome !== 'reading') target.outcome = null;
    fill();
    drawResults();
  };
  $('price-revert').onclick = () => {
    dirty.clear();
    fill();
    fields.model.focus();
  };
  readAgain.onclick = () => act(async () => {
    if (listingError) await discover();
    await Promise.all(chosen().map(read));
  });

  sync();
  void (async () => {
    await workbenchLoaded;
    await discover();
    await Promise.all(chosen().map(read));
    busy = false;
    fill();
    drawResults();
  })();
})();
