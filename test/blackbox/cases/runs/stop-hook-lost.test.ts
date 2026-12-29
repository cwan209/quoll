// Luke, 12/29: with too many files open on the computer Claude could not start its hooks. The run
// read as working after its turn, and 15 min later a card sent the person to look at it.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

async function until(what: string, fn: () => Promise<boolean>, ms = 30_000): Promise<void> {
  const end = Date.now() + ms;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

describe.skipIf(!realDaemonAvailable())('a lost Stop hook', { timeout: 60_000 }, () => {
  test('the turn ends all the same, and the worker is told to hand over', async () => {
    const w = await world({
      agents: { worker: 'stop-hook-lost' },
      env: { CAPTAIN_WORKER_HANDOVER: '1', CAPTAIN_LOST_STOP_SECONDS: '1' },
    });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Notes'} --brief ${'b'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    const now = async () => (await w.capJson<{ run: Run }>`run get ${run.id}`).run;

    await until('the end of the turn', async () => (await now()).lastSignal === 'log:turn');
    expect(w.agentLog().some((e) => e.t === 'hook' && e['event'] === 'Stop')).toBe(false);
    await until('the reminder', () =>
      Promise.resolve(
        w.agentLog().some((e) => e.t === 'input' && String(e['text']).includes('is still todo')),
      ),
    );

    // What held the open files is kept: names of programs and numbers, nothing about the work.
    const file = join(w.home, 'logs', 'open-files.json');
    await until('the count of open files', () => Promise.resolve(existsSync(file)));
    const count = JSON.parse(readFileSync(file, 'utf8')) as Record<string, unknown>;
    expect(count).toMatchObject({ why: "an agent's hook did not run" });
    expect(count['daemon']).toBeGreaterThan(0);
    expect(count['startedByDaemon']).toBeGreaterThan(0);
    expect(count['programs']).not.toEqual([]);
  });
});
