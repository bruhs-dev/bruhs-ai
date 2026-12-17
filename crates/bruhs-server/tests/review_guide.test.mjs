import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const html = readFileSync(new URL('../src/routes/delivery_ui.html', import.meta.url), 'utf8');
const section = (start, end) => html.slice(html.indexOf(start), html.indexOf(end, html.indexOf(start)));

function element(tag) {
  return {
    tag, children: [], dataset: {},
    append(...children) { this.children.push(...children); },
    replaceChildren(...children) { this.children = children; },
    setAttribute(key, value) { this[key] = value; },
    addEventListener(type, callback) { this[type] = callback; },
    contains() { return false; },
    find(predicate) {
      if (predicate(this)) return this;
      for (const child of this.children) {
        const found = child.find(predicate);
        if (found) return found;
      }
    },
  };
}

async function render(attention) {
  const stop = { title: 'Import', summary: 'Read a file', attention,
    files: [], excerpts: [], questions: [], notes: [] };
  const scope = { path: '/fixture', forge: 'auto', number: 8, head_oid: 'head', base_oid: 'base' };
  const page = {
    document: { createElement: element, activeElement: null },
    frameElement: null, readVersion: 1, URL,
    value: key => ({ repo: scope.path, forge: scope.forge, number: '8' })[key],
    api: async () => ({ guide: { ...scope, stops: [stop] } }),
  };
  runInNewContext(section('function text(', 'function button(') +
    section('function guideRepository(', "get('number').addEventListener"), page);
  const output = element('div');
  page.showReviewGuide(output, element('div'), scope, 1, '');
  output.find(node => node.id === 'pull-guide-tab').click();
  await new Promise(resolve => setImmediate(resolve));
  const article = output.find(node => node.tag === 'article');
  assert.ok(article);
  return article.find(node => node.className === 'guide-attention');
}

const decisions = [
  ['tradeoff', 'What do we gain and give up?'],
  ['contract', 'What must callers be able to rely on?'],
  ['product', 'Does this meet the user’s needs?'],
  ['risk', 'What could go wrong?'],
  ['accessibility', 'Who might be unable to use this?'],
  ['future-kind', 'What needs a decision?'],
  ['constructor', 'What needs a decision?'],
];

for (const [kind, question] of decisions) {
  test(`review guide names the decision for ${kind} and keeps the note literal`, async () => {
    const note = 'Compare <before> & <after> for 文件';
    const block = await render({ kind, note });
    const [heading, detail] = block.children;
    assert.equal(heading.tag, 'h4');
    assert.equal(heading.textContent, question);
    assert.ok(heading.id);
    assert.equal(block['aria-labelledby'], heading.id);
    assert.equal(detail.textContent, note);
  });
}

test('a stop without a decision adds no empty section', async () => {
  assert.equal(await render(null), undefined);
  assert.equal(await render(undefined), undefined);
});
