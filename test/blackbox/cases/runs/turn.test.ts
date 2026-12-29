// `capi turn` (Luke 12/28): agents of parallel tasks waited for one set of Docker tests while the app
// said "Working". The one that waits says for whom (protocol 1.98), until it has its turn.
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())(
  'a test that runs once at a time',
  { timeout: 90_000 },
  () => {
    test('goes to one agent after the other, and who waits says for whom', async () => {
      const w = await world({ agents: { worker: 'takes-turn' } });
      const start = async (title: string) => {
        const { task } = await w.capJson<{ task: Task }>`task new ${title}`;
        return (await w.capJson<{ run: Run }>`run start ${task.id}`).run;
      };
      const has = (run: Run) => () => existsSync(join(run.cwd, 'has-turn'));
      const waits = (run: Run) => async () =>
        (await w.capJson<{ run: Run }>`run get ${run.id}`).run.waitsFor;
      const first = await start('First');
      await expect.poll(has(first), { timeout: 20_000 }).toBe(true);
      const second = await start('Second');
      await expect
        .poll(waits(second), { timeout: 20_000 })
        .toEqual({ name: 'bbtest', runId: first.id });
      expect(has(second)()).toBe(false);
      expect(await waits(first)()).toBeUndefined();

      writeFileSync(join(first.cwd, 'go-end'), '');
      await expect.poll(has(second), { timeout: 20_000 }).toBe(true);
      await expect.poll(waits(second), { timeout: 5_000 }).toBeUndefined();
      writeFileSync(join(second.cwd, 'go-end'), '');
    });

    // Luke 12/29: its turn was over and its own loop looked at a port again and again.
    test('an agent whose own loop sleeps in the background waits too, until the loop is through', async () => {
      const w = await world({ agents: { worker: 'waits-for-port' } });
      const { task } = await w.capJson<{ task: Task }>`task new ${'Port'}`;
      const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
      const waits = async () => (await w.capJson<{ run: Run }>`run get ${run.id}`).run.waitsFor;
      await expect
        .poll(waits, { timeout: 20_000 })
        .toEqual({ name: 'Wait for the port', command: true });
      // The tests run now, in the same command.
      writeFileSync(join(run.cwd, 'port-free'), '');
      await expect.poll(waits, { timeout: 35_000 }).toBeUndefined();
    });
  },
);
