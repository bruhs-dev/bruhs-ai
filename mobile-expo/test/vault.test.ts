import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { test } from 'node:test';
import { Vault, type SecretDriver } from '../src/vault.ts';
import type { NativeCommand } from '../src/domain.ts';
import { command, desktop, tasks } from './fixtures.ts';

class MemorySecrets implements SecretDriver {
  readonly data = new Map<string, string>();
  readonly writes: { key: string; value: string }[] = [];
  fail?: (key: string, value: string) => boolean;
  reads = 0;
  mutations = 0;
  interruptAt = Infinity;
  private mutate() {
    if (++this.mutations >= this.interruptAt) throw new Error('interrupted');
  }
  async get(key: string): Promise<string | null> {
    this.reads++;
    return this.data.get(key) ?? null;
  }
  async set(key: string, value: string): Promise<void> {
    this.mutate();
    if (this.fail?.(key, value)) throw new Error('keychain unavailable');
    this.data.set(key, value);
    this.writes.push({ key, value });
  }
  async remove(key: string): Promise<void> {
    this.mutate();
    this.data.delete(key);
  }
}

test('saved hosts survive a new Vault instance without crossing authority tokens', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  assert.equal((await vault.saveHost(desktop)).ok, true);
  assert.equal((await vault.saveHost(tasks)).ok, true);
  const reopened = new Vault(driver, randomUUID, false);
  assert.deepEqual(await reopened.hosts(), { ok: true, value: [desktop, tasks] });
});

test('a large Unicode command survives secure sharding below iOS value limits', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  const large: NativeCommand = {
    ...command,
    action: { kind: 'prompt', thread_id: desktop.id, text: '🦊繁體'.repeat(3000) },
  };
  assert.equal((await vault.savePending(desktop, large)).ok, true);
  assert.deepEqual(await new Vault(driver, randomUUID, false).pending(desktop), {
    ok: true,
    value: large,
  });
  assert.ok(driver.writes.length > 10);
  assert.ok(
    driver.writes.every((write) => new TextEncoder().encode(write.value).byteLength <= 1024),
  );
});

test('a partial secure write preserves the previous committed exact command', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  await vault.savePending(desktop, command);
  const before = new Map(driver.data);
  driver.fail = (key) => key.endsWith('.2');
  const changed: NativeCommand = {
    ...command,
    action: { kind: 'prompt', thread_id: desktop.id, text: 'new text '.repeat(500) },
  };
  assert.equal((await vault.savePending(desktop, changed)).ok, false);
  assert.deepEqual(await vault.pending(desktop), { ok: true, value: command });
  assert.deepEqual(driver.data, before);
});

test('failed pointer commit does not expose the new command or orphan its shards', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  await vault.savePending(desktop, command);
  const before = new Map(driver.data);
  driver.fail = (key) => key === `bruhs.pending.${desktop.id}`;
  assert.equal((await vault.savePending(desktop, { ...command, sequence: 8 })).ok, false);
  assert.deepEqual(await vault.pending(desktop), { ok: true, value: command });
  assert.deepEqual(driver.data, before);
});

test('corrupted or incomplete pointers fail closed and cannot request unbounded shards', async () => {
  for (const value of [
    'not JSON',
    JSON.stringify({ generation: desktop.id, count: 100000 }),
    JSON.stringify({ generation: '../../other', count: 1 }),
    JSON.stringify({ generation: desktop.id, count: 2 }),
  ]) {
    const driver = new MemorySecrets();
    driver.data.set(`bruhs.pending.${desktop.id}`, value);
    const vault = new Vault(driver, randomUUID, false);
    assert.equal((await vault.pending(desktop)).ok, false);
    assert.equal((await vault.savePending(desktop, null)).ok, true);
    assert.deepEqual(await vault.pending(desktop), { ok: true, value: null });
  }
});

test('record budget rejects oversized commands without altering secure state', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  await vault.savePending(desktop, command);
  const before = new Map(driver.data);
  assert.equal(
    (
      await vault.savePending(desktop, {
        ...command,
        action: { kind: 'prompt', thread_id: desktop.id, text: 'x'.repeat(65536) },
      })
    ).ok,
    false,
  );
  assert.deepEqual(driver.data, before);
});

test('uncertain task operations persist separately and cannot become native commands', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  const marker = { id: command.id, description: 'Stop task + children', at: Date.now() };
  await vault.saveTaskPending(tasks, marker);
  await vault.savePending(desktop, command);
  assert.deepEqual(await new Vault(driver, randomUUID, false).taskPending(tasks), {
    ok: true,
    value: marker,
  });
  assert.equal((await vault.pending(tasks)).ok, false);
  assert.equal((await vault.taskPending(desktop)).ok, false);
  assert.equal((await vault.saveTaskPending(desktop, marker)).ok, false);
  assert.equal((await vault.savePending(tasks, command)).ok, false);
});

test('drafts survive a reconnect/restart and remain isolated to their saved host', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  await vault.saveHost(desktop);
  await vault.saveHost(tasks);
  await vault.saveDrafts(desktop, { thread: 'Unsent desktop draft 🦊' });
  await vault.saveDrafts(tasks, { thread: 'Unsent task draft' });
  const reopened = new Vault(driver, randomUUID, false);
  assert.deepEqual(await reopened.drafts(desktop), {
    ok: true,
    value: { thread: 'Unsent desktop draft 🦊' },
  });
  assert.deepEqual(await reopened.drafts(tasks), {
    ok: true,
    value: { thread: 'Unsent task draft' },
  });
});

test('forgetting a host removes its token, pending command and draft while preserving another host', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  await vault.saveHost(desktop);
  await vault.saveHost(tasks);
  await vault.savePending(desktop, command);
  await vault.saveDrafts(desktop, { thread: 'private unsent draft' });
  assert.equal((await vault.removeHost(desktop.id)).ok, true);
  assert.deepEqual(await vault.hosts(), { ok: true, value: [tasks] });
  assert.ok(
    [...driver.data].every(
      ([key, value]) =>
        !key.includes(desktop.id) &&
        !value.includes(desktop.token) &&
        !value.includes('private unsent draft'),
    ),
  );
});

test('serialized writes cannot resurrect an earlier pending command after acknowledgement', async () => {
  const driver = new MemorySecrets(),
    vault = new Vault(driver, randomUUID, false);
  const first = vault.savePending(desktop, command),
    second = vault.savePending(desktop, null);
  assert.equal((await first).ok, true);
  assert.equal((await second).ok, true);
  assert.deepEqual(await vault.pending(desktop), { ok: true, value: null });
  assert.equal(driver.data.size, 0);
});

test('concurrent catalog edits preserve distinct pairings and observe removal order', async () => {
  const driver = new MemorySecrets();
  const vault = new Vault(driver, randomUUID, false);
  const results = await Promise.all([vault.saveHost(desktop), vault.saveHost(tasks)]);
  assert.ok(results.every((result) => result.ok));
  assert.deepEqual(await new Vault(driver, randomUUID, false).hosts(), {
    ok: true,
    value: [desktop, tasks],
  });
  const other = { ...tasks, id: randomUUID() };
  const edits = await Promise.all([vault.removeHost(desktop.id), vault.saveHost(other)]);
  assert.ok(edits.every((result) => result.ok));
  assert.deepEqual(await vault.hosts(), { ok: true, value: [tasks, other] });
});

// Every committed record must have exactly its declared parts. No previous
// generation, uncommitted part, or recovery metadata may survive a clean launch.
function checkKeys(driver: MemorySecrets, records: string[]) {
  const expected = new Set(records);
  for (const key of records) {
    const { generation, count } = JSON.parse(driver.data.get(key)!);
    for (let i = 0; i < count; i++) expected.add(`${key}.${generation}.${i}`);
  }
  assert.deepEqual(new Set(driver.data.keys()), expected);
}

test('restart finishes interrupted host removal at every mutation boundary', async () => {
  const initial = new MemorySecrets();
  const vault = new Vault(initial, randomUUID, false);
  await vault.saveHost(desktop);
  await vault.saveHost(tasks);
  await vault.savePending(desktop, command);
  await vault.saveDrafts(desktop, { thread: 'private '.repeat(100) });
  await vault.saveTaskPending(tasks, { id: command.id, description: 'Stop', at: 2 });
  // Count the actual mutations, then cut power before each one in turn.
  const snapshot = new Map(initial.data);
  initial.mutations = 0;
  assert.ok((await vault.removeHost(desktop.id)).ok);
  for (let cut = 1; cut <= initial.mutations; cut++) {
    const driver = new MemorySecrets();
    for (const [key, value] of snapshot) driver.data.set(key, value);
    driver.interruptAt = cut;
    const result = await new Vault(driver, randomUUID, false).removeHost(desktop.id);
    assert.equal(result.ok, false, `cut ${cut}`);
    driver.interruptAt = Infinity;
    const reopened = new Vault(driver, randomUUID, false);
    if (cut === 1) {
      // No intent persisted, so the original pairing must be intact.
      assert.deepEqual(await reopened.hosts(), { ok: true, value: [desktop, tasks] });
      assert.deepEqual(driver.data, snapshot);
      continue;
    }
    assert.deepEqual(await reopened.hosts(), { ok: true, value: [tasks] }, `cut ${cut}`);
    checkKeys(driver, ['bruhs.catalog', `bruhs.host.${tasks.id}`, `bruhs.task-pending.${tasks.id}`]);
    assert.ok([...driver.data.values()].every((value) => !value.includes(desktop.token)));
  }
});

test('interrupted pairing never leaves a revoked credential or orphaned shards', async () => {
  const initial = new MemorySecrets();
  const vault = new Vault(initial, randomUUID, false);
  await vault.saveHost(tasks);
  const snapshot = new Map(initial.data);
  initial.mutations = 0;
  assert.ok((await vault.saveHost(desktop)).ok);
  for (let cut = 1; cut <= initial.mutations; cut++) {
    const driver = new MemorySecrets();
    for (const [key, value] of snapshot) driver.data.set(key, value);
    driver.interruptAt = cut;
    const result = await new Vault(driver, randomUUID, false).saveHost(desktop);
    assert.equal(result.ok, false, `cut ${cut}`);
    driver.interruptAt = Infinity;
    const reopened = new Vault(driver, randomUUID, false);
    assert.deepEqual(await reopened.hosts(), { ok: true, value: [tasks] }, `cut ${cut}`);
    checkKeys(driver, ['bruhs.catalog', `bruhs.host.${tasks.id}`]);
  }
});

test('a queued draft save cannot recreate data for a forgotten host', async () => {
  const driver = new MemorySecrets();
  const vault = new Vault(driver, randomUUID, false);
  await vault.saveHost(desktop);
  const removed = vault.removeHost(desktop.id);
  const late = vault.saveDrafts(desktop, { thread: 'delayed save' });
  assert.ok((await removed).ok);
  assert.equal((await late).ok, false);
  checkKeys(driver, ['bruhs.catalog']);
});

test('autosaves reuse catalog ids until another vault edits the same driver', async () => {
  const driver = new MemorySecrets();
  const vault = new Vault(driver, randomUUID, false);
  await vault.saveHost(tasks);
  driver.reads = 0;
  assert.ok((await vault.saveDrafts(tasks, { thread: 'draft' })).ok);
  assert.equal(driver.reads, 1, 'only the old draft pointer is needed');
  const other = new Vault(driver, randomUUID, false);
  assert.ok((await other.removeHost(tasks.id)).ok);
  assert.equal((await vault.saveDrafts(tasks, { thread: 'late' })).ok, false);
  checkKeys(driver, ['bruhs.catalog']);
});

test('a committed pending command survives deferred journal cleanup and can be cleared', async () => {
  const driver = new MemorySecrets();
  const vault = new Vault(driver, randomUUID, false);
  assert.ok((await vault.saveHost(tasks)).ok);
  const marker = { id: command.id, description: 'Stop', at: 1 };
  const remove = driver.remove.bind(driver);
  let shouldFail = true;
  driver.remove = async (key) => {
    if (key === 'bruhs.write' && shouldFail) {
      shouldFail = false;
      throw new Error('cleanup interrupted');
    }
    await remove(key);
  };
  assert.ok((await vault.saveTaskPending(tasks, marker)).ok);
  assert.ok(driver.data.has('bruhs.write'));
  assert.deepEqual(await vault.taskPending(tasks), { ok: true, value: marker });
  checkKeys(driver, ['bruhs.catalog', `bruhs.host.${tasks.id}`, `bruhs.task-pending.${tasks.id}`]);
  shouldFail = true;
  assert.ok((await vault.saveTaskPending(tasks, null)).ok);
  const reopened = new Vault(driver, randomUUID, false);
  assert.deepEqual(await reopened.taskPending(tasks), { ok: true, value: null });
  checkKeys(driver, ['bruhs.catalog', `bruhs.host.${tasks.id}`]);
});
