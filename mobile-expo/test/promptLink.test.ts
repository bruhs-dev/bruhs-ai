import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { parseIncomingPromptLink, promptAppUrl } from '../src/promptLink.ts';

test('Expo reviews the shared drafts and forwards only the displayed text', () => {
  const source = new URL('../../crates/bruhs-models/tests/fixtures/prompt-links.json', import.meta.url);
  for (const v of JSON.parse(readFileSync(source, 'utf8'))) {
    const result = parseIncomingPromptLink(v.input + 'x'.repeat(v.repeat_x ?? 0));
    assert.equal(result.kind, v.kind, v.input);
    if (result.kind !== 'prompt') continue;
    const { link } = result;
    assert.equal(link.removedHiddenCharacters, v.removed, v.input);
    assert.equal(link.threadId, v.thread_id, v.input);
    assert.equal(link.text, v.text, v.input);
    assert.deepEqual(parseIncomingPromptLink(promptAppUrl(link)), {
      kind: 'prompt', link: { ...link, removedHiddenCharacters: false },
    }, v.input);
  }
});
