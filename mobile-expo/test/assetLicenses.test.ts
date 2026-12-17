import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { monaspaceLicense, unicodeLicense } from '../src/assetLicenses.ts';

test('offline font and Unicode notices match the distributed assets', () => {
  const read = (path: string) =>
    readFileSync(new URL(path, import.meta.url), 'utf8').replaceAll('\r\n', '\n');
  assert.equal(monaspaceLicense, read('../assets/LICENSE'));
  assert.equal(unicodeLicense, read('../../third_party/unicode/LICENSE'));
});
