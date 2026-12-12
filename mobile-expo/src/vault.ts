import { z } from 'zod';
import {
  type Host,
  type NativeCommand,
  type Result,
  commandSchema,
  failure,
  hostSchema,
  messageOf,
  parse,
  success,
  validateHost,
} from './domain.ts';

export interface SecretDriver {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  remove(key: string): Promise<void>;
}
export const uncertainTaskSchema = z.object({
  id: z.string().uuid(),
  description: z.string(),
  at: z.number().int().nonnegative(),
});
export type UncertainTask = z.infer<typeof uncertainTaskSchema>;
const pointerSchema = z.object({
  generation: z.string().uuid(),
  count: z.number().int().positive().max(256),
});
// The native broker accepts a 64KiB frame. A saved command uses the same bound.
const RECORD_BYTES = 64 * 1024;
// SecureStore documents iOS failures above 2KiB per value. 256 Unicode scalars
// occupy at most 1KiB UTF-8, leaving half that contract for platform variation.
const SCALARS_PER_SHARD = 256;

const catalogSchema = z.array(z.uuid());
const CATALOG = 'bruhs.catalog';
const HOST_CHANGE = 'bruhs.host-change';
const WRITE = 'bruhs.write';
const hostChangeSchema = z.object({ kind: z.enum(['add', 'remove']), id: z.uuid() });
const writeSchema = z.object({
  key: z.union([
    z.literal(CATALOG),
    z.templateLiteral([
      'bruhs.',
      z.enum(['host', 'pending', 'task-pending', 'drafts']),
      '.',
      z.uuid(),
    ]),
  ]),
  before: pointerSchema.nullable(),
  after: pointerSchema.nullable(),
});
type Pointer = z.infer<typeof pointerSchema>;

function pointer(raw: string | null): Pointer | null {
  try {
    return raw === null ? null : pointerSchema.safeParse(JSON.parse(raw)).data ?? null;
  } catch {
    // A damaged record must still be removable.
    return null;
  }
}

function shardKeys(key: string, record: Pointer | null): string[] {
  return record
    ? Array.from({ length: record.count }, (_, index) => `${key}.${record.generation}.${index}`)
    : [];
}

// The two journals hold only ids and bounded shard pointers. Serialize complete
// operations per driver, including reads, so no reader races a generation swap.
const queues = new WeakMap<SecretDriver, Promise<symbol | null>>();

export class Vault {
  private readonly owner = Symbol();
  private cleanupPending = false;
  private catalogIds: readonly string[] | null | undefined;
  private readonly driver: SecretDriver;
  private readonly uuid: () => string;
  private readonly development: boolean;
  constructor(driver: SecretDriver, uuid: () => string, development: boolean) {
    this.driver = driver;
    this.uuid = uuid;
    this.development = development;
  }

  private async read<T>(key: string, schema: z.ZodType<T>): Promise<Result<T | null>> {
    try {
      const raw = await this.driver.get(key);
      if (raw === null) return success(null);
      const pointer = parse(pointerSchema, JSON.parse(raw));
      if (!pointer.ok)
        return failure(
          'storage',
          'Saved credentials are unreadable. Remove this host and pair again.',
        );
      const shards = await Promise.all(
        shardKeys(key, pointer.value).map((part) => this.driver.get(part)),
      );
      if (shards.some((value) => value === null))
        return failure(
          'storage',
          'Saved credentials are incomplete. Remove this host and pair again.',
        );
      return parse(schema, JSON.parse(shards.join('')));
    } catch (error) {
      return failure('storage', `Could not read secure device storage. ${messageOf(error)}`);
    }
  }

  private run<T>(operation: () => Promise<Result<T>>): Promise<Result<T>> {
    const previous = queues.get(this.driver) ?? Promise.resolve(null);
    const work = previous.then(async (owner): Promise<Result<T>> => {
      try {
        // Reuse only the catalog ids across consecutive successful calls by
        // this instance. Any error or driver handoff requires fresh recovery.
        if (owner !== this.owner || this.cleanupPending) {
          this.catalogIds = undefined;
          await this.recoverWrite();
          this.cleanupPending = false;
          const change = await this.driver.get(HOST_CHANGE);
          if (change !== null) {
            const recovered = await this.cleanHost(hostChangeSchema.parse(JSON.parse(change)));
            if (!recovered.ok) return recovered;
          }
        }
        return await operation();
      } catch (error) {
        return failure(
          'storage',
          `Secure storage could not complete this operation. ${messageOf(error)}`,
        );
      }
    });
    queues.set(this.driver, work.then((result) => (result.ok ? this.owner : null)));
    return work;
  }

  // Keep the journal until every obsolete shard is gone. On a restart the
  // record's pointer tells us which side of the commit survived.
  private async recoverWrite(): Promise<void> {
    const raw = await this.driver.get(WRITE);
    if (raw === null) return;
    const { key, before, after } = writeSchema.parse(JSON.parse(raw));
    const current = pointer(await this.driver.get(key));
    await this.discard(key, current?.generation === after?.generation ? before : after);
  }

  private async discard(key: string, obsolete: Pointer | null): Promise<void> {
    await settle(shardKeys(key, obsolete).map((part) => this.driver.remove(part)));
    await this.driver.remove(WRITE);
  }

  private async write(
    key: string,
    value: unknown | null,
    cleanup: 'required' | 'deferOnFailure' = 'required',
  ): Promise<void> {
    const json = value === null ? '' : JSON.stringify(value);
    if (new TextEncoder().encode(json).byteLength > RECORD_BYTES)
      throw new Error(
        'This saved record exceeds the mobile command budget. Shorten the draft or remove unused hosts.',
      );
    const scalars = Array.from(json);
    const old = await this.driver.get(key);
    if (old === null && value === null) return;
    const before = pointer(old);
    const after =
      value === null
        ? null
        : {
            generation: this.uuid(),
            count: Math.ceil(scalars.length / SCALARS_PER_SHARD),
          };
    const intent = writeSchema.parse({ key, before, after });
    await this.driver.set(WRITE, JSON.stringify(intent));
    try {
      await settle(
        shardKeys(key, after).map((part, index) =>
          this.driver.set(
            part,
            scalars.slice(index * SCALARS_PER_SHARD, (index + 1) * SCALARS_PER_SHARD).join(''),
          ),
        ),
      );
      if (after) await this.driver.set(key, JSON.stringify(after));
      else await this.driver.remove(key);
    } catch (error) {
      await this.recoverWrite();
      throw error;
    }
    try {
      await this.discard(key, before);
    } catch (error) {
      // A standalone record commits at the pointer swap. Reporting a failed
      // save now would prevent dispatch of an already recorded command.
      // A multi-record host transaction must stop before reusing the journal.
      if (cleanup === 'required') throw error;
      this.cleanupPending = true;
    }
  }

  private async catalog(): Promise<Result<readonly string[] | null>> {
    if (this.catalogIds !== undefined) return success(this.catalogIds);
    const ids = await this.read(CATALOG, catalogSchema);
    if (ids.ok) this.catalogIds = ids.value;
    return ids;
  }

  private async saveCatalog(ids: readonly string[]): Promise<void> {
    await this.write(CATALOG, ids);
    this.catalogIds = ids;
  }

  private async cleanHost({ kind, id }: z.infer<typeof hostChangeSchema>): Promise<Result<void>> {
    const ids = await this.catalog();
    if (!ids.ok) return ids;
    const catalog = ids.value ?? [];
    // A new pairing commits only when its marker clears. On any earlier
    // failure the app can disconnect the credential, even if the catalog
    // pointer already changed. Roll that entry back on the next launch.
    if (catalog.includes(id)) await this.saveCatalog(catalog.filter((value) => value !== id));
    await this.write(`bruhs.host.${id}`, null);
    if (kind === 'remove') {
      for (const family of ['pending', 'task-pending', 'drafts'])
        await this.write(`bruhs.${family}.${id}`, null);
    }
    await this.driver.remove(HOST_CHANGE);
    return success(undefined);
  }

  hosts(): Promise<Result<readonly Host[]>> {
    return this.run(() => this.listHosts());
  }

  private async listHosts(): Promise<Result<readonly Host[]>> {
    const ids = await this.catalog();
    if (!ids.ok) return ids;
    const hosts = await Promise.all(
      (ids.value ?? []).map((id) => this.read(`bruhs.host.${id}`, hostSchema)),
    );
    const values: Host[] = [];
    for (const host of hosts) {
      if (!host.ok) return host;
      if (!host.value)
        return failure(
          'storage',
          'A saved host is incomplete. Remove its saved app data and pair again.',
        );
      const valid = validateHost(host.value, this.development);
      if (!valid.ok) return valid;
      values.push(valid.value);
    }
    return success(values);
  }

  saveHost(host: Host): Promise<Result<void>> {
    return this.run(async () => {
      const valid = validateHost(host, this.development);
      if (!valid.ok) return valid;
      const ids = await this.catalog();
      if (!ids.ok) return ids;
      const adding = !ids.value?.includes(host.id);
      if (adding) await this.driver.set(HOST_CHANGE, JSON.stringify({ kind: 'add', id: host.id }));
      await this.write(`bruhs.host.${host.id}`, host);
      if (adding) {
        await this.saveCatalog([...(ids.value ?? []), host.id]);
        await this.driver.remove(HOST_CHANGE);
      }
      return success(undefined);
    });
  }

  removeHost(id: string): Promise<Result<void>> {
    return this.run(async () => {
      const change = hostChangeSchema.parse({ kind: 'remove', id });
      await this.driver.set(HOST_CHANGE, JSON.stringify(change));
      return this.cleanHost(change);
    });
  }

  private save(
    host: Host,
    family: 'pending' | 'task-pending' | 'drafts',
    value: unknown | null,
  ): Promise<Result<void>> {
    return this.run(async () => {
      // A delayed autosave may be queued behind a removal. Once a catalog
      // exists it is authoritative, even when the last host was removed.
      if (value !== null) {
        const ids = await this.catalog();
        if (!ids.ok) return ids;
        if (ids.value && !ids.value.includes(host.id))
          return failure('conflict', 'This host has been removed. Choose a saved host.');
      }
      await this.write(`bruhs.${family}.${host.id}`, value, 'deferOnFailure');
      return success(undefined);
    });
  }

  pending(host: Host): Promise<Result<NativeCommand | null>> {
    return host.authority === 'desktop'
      ? this.run(() => this.read(`bruhs.pending.${host.id}`, commandSchema))
      : Promise.resolve(failure('invalid', 'Native commands belong to a desktop pairing.'));
  }
  savePending(host: Host, command: NativeCommand | null): Promise<Result<void>> {
    return host.authority === 'desktop'
      ? this.save(host, 'pending', command)
      : Promise.resolve(failure('invalid', 'Native commands belong to a desktop pairing.'));
  }
  taskPending(host: Host): Promise<Result<UncertainTask | null>> {
    return host.authority === 'tasks'
      ? this.run(() => this.read(`bruhs.task-pending.${host.id}`, uncertainTaskSchema))
      : Promise.resolve(failure('invalid', 'Task delivery belongs to a durable task connection.'));
  }
  saveTaskPending(host: Host, pending: UncertainTask | null): Promise<Result<void>> {
    return host.authority === 'tasks'
      ? this.save(host, 'task-pending', pending)
      : Promise.resolve(failure('invalid', 'Task delivery belongs to a durable task connection.'));
  }
  drafts(host: Host): Promise<Result<Record<string, string> | null>> {
    return this.run(() => this.read(`bruhs.drafts.${host.id}`, z.record(z.string(), z.string())));
  }
  saveDrafts(host: Host, drafts: Readonly<Record<string, string>>): Promise<Result<void>> {
    return this.save(host, 'drafts', drafts);
  }
}

// Do not release the queue while a sibling shard operation is still in flight.
async function settle(work: Promise<void>[]): Promise<void> {
  const failed = (await Promise.allSettled(work)).find((result) => result.status === 'rejected');
  if (failed) throw failed.reason;
}
