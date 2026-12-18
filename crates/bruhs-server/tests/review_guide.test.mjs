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
    focus() {},
    querySelector(selector) {
      return this.find(node => selector === '.' + node.className);
    },
    find(predicate) {
      if (predicate(this)) return this;
      for (const child of this.children) {
        const found = typeof child === 'object' ? child.find(predicate) : undefined;
        if (found) return found;
      }
    },
    all(predicate, found = []) {
      if (predicate(this)) found.push(this);
      for (const child of this.children) if (typeof child === 'object') child.all(predicate, found);
      return found;
    },
  };
}

async function open(sections) {
  const scope = { path: '/fixture', forge: 'auto', number: 8, head_oid: 'head', base_oid: 'base' };
  const page = {
    document: { createElement: element, createTextNode: content => Object.assign(element('#text'), { textContent: content }), activeElement: null },
    frameElement: null, readVersion: 1, URL,
    value: key => ({ repo: scope.path, forge: scope.forge, number: '8' })[key],
    api: async () => ({ guide: { ...scope, model: 'fixture', sections } }),
  };
  runInNewContext(section('function text(', 'function button(') +
    section('function guideRepository(', "get('number').addEventListener"), page);
  const output = element('div');
  page.showReviewGuide(output, element('div'), scope, 1, '');
  output.find(node => node.id === 'pull-guide-tab').click();
  await new Promise(resolve => setImmediate(resolve));
  return output;
}

const plain = (decision) => ({ intent: 'Import', explanation: 'Read a file', decision,
  files: [], snippets: [], suggested_questions: [], line_comments: [] });

async function decisionBlock(decision) {
  const output = await open([plain(decision)]);
  const article = output.find(node => node.tag === 'article');
  assert.ok(article);
  return article.find(node => node.className === 'guide-decision');
}

const decisions = [
  ['security', 'Your call on security'],
  ['privacy', 'Your call on privacy'],
  ['compatibility', 'Your call on compatibility'],
  ['behavior', 'Your call on behavior'],
  ['accessibility', 'Your call on accessibility'],
  ['performance', 'Your call on performance'],
  ['approach', 'Your call on the approach'],
  ['verification', 'Check before merging'],
  ['future-kind', 'Your call'],
  ['constructor', 'Your call'],
];

for (const [kind, heading] of decisions) {
  test(`review guide labels the ${kind} decision and keeps the question literal`, async () => {
    const question = 'Compare <before> & <after> for 文件?';
    const block = await decisionBlock({ kind, question });
    const [title, detail] = block.children;
    assert.equal(title.tag, 'h4');
    assert.equal(title.textContent, heading);
    assert.ok(title.id);
    assert.equal(block['aria-labelledby'], title.id);
    assert.equal(detail.textContent, question);
  });
}

test('a section without a decision adds no empty block', async () => {
  assert.equal(await decisionBlock(null), undefined);
  assert.equal(await decisionBlock(undefined), undefined);
});

test('sections read in order and show the files each one covers', async () => {
  const output = await open([
    { ...plain(null), intent: 'Store tokens per account', explanation: 'Moves tokens into the keychain.',
      snippets: [{ path: 'auth.rs', side: 'new', start: 3, end: 4, why: 'The keychain write', code: 'a\nb' }],
      files: [{ path: 'tokens.json', change: 'Removed.' }],
      line_comments: [{ path: 'auth.rs', line: 4, headline: 'Retry', detail: 'Runs once.' }],
      suggested_questions: ['What happens offline?'] },
    { ...plain(null), intent: 'Document the move', files: [{ path: 'README.md', change: 'New section.' }] },
  ]);
  const labels = () => output.all(node => typeof node.textContent === 'string').map(node => node.textContent);
  const nav = output.find(node => node.tag === 'nav');
  assert.equal(nav['aria-label'], 'Reading order');
  assert.deepEqual(nav.all(node => node.className === 'guide-section-link').map(node => node['aria-label'] ?? node.textContent),
    ['1. Store tokens per account', '2. Document the move']);
  let shown = labels();
  for (const label of ['Section 1 of 2', 'Previous section', 'Next section', 'Store tokens per account',
    'The keychain write', 'Other changed files', 'Removed.', 'Line comments', 'Retry', 'Follow-up questions',
    'What happens offline?', 'Write a new guide']) {
    assert.ok(shown.includes(label), label);
  }
  assert.ok(!shown.some(label => /\bstops?\b/i.test(label)), 'no stop wording');
  const next = output.find(node => node.textContent === 'Next section');
  assert.equal(next.title, 'Next section (J)');
  next.click();
  shown = labels();
  assert.ok(shown.includes('Section 2 of 2'));
  assert.ok(shown.includes('Changed files'));
  assert.ok(!shown.includes('Other changed files'));
  assert.ok(output.find(node => node.textContent === 'Next section').disabled);
});

test('a change without a guide explains what writing one gives', async () => {
  const scope = { path: '/fixture', forge: 'auto', number: 8, head_oid: 'head', base_oid: 'base' };
  const page = {
    document: { createElement: element, activeElement: null },
    frameElement: null, readVersion: 1, URL,
    value: key => ({ repo: scope.path, forge: scope.forge, number: '8' })[key],
    api: async () => ({ guide: null }),
  };
  runInNewContext(section('function text(', 'function button(') +
    section('function guideRepository(', "get('number').addEventListener"), page);
  const output = element('div');
  page.showReviewGuide(output, element('div'), scope, 1, '');
  output.find(node => node.id === 'pull-guide-tab').click();
  await new Promise(resolve => setImmediate(resolve));
  assert.ok(output.find(node => node.textContent === 'This change has no guide'));
  assert.ok(output.find(node => node.textContent === 'Write a guide'));
});
