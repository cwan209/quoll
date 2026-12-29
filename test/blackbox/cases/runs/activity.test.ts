// What an agent works on right now, told by its tool hooks (protocol 1.59): the desktop's sidebar
// shows it. It is in the daemon's memory only, and gone once the turn ends.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('what an agent works on', { timeout: 60_000 }, () => {
  test('a failed test is looked into until something is changed', async () => {
    const w = await world({ agents: { worker: 'tests-fail-then-pass' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Mend it'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    const now = async () => (await w.capJson<{ run: Run }>`run get ${run.id}`).run;
    const shows = async (activity: Run['activity'], next: string) => {
      await expect.poll(async () => (await now()).activity, { timeout: 20_000 }).toBe(activity);
      writeFileSync(join(run.cwd, `go-${next}`), '');
    };
    await shows('coding', 'coding');
    await shows('testing', 'testing');
    await shows('debugging', 'debugging');
    await shows('debugging', 'still-debugging');
    await shows('coding', 'mended');
    await expect.poll(async () => (await now()).state, { timeout: 20_000 }).not.toBe('working');
    expect((await now()).activity).toBeUndefined();
  });

  test('a turn after one that was cut off starts with nothing known', async () => {
    const w = await world({ agents: { worker: 'interrupted-then-told' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Mend it'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    const now = async () => (await w.capJson<{ run: Run }>`run get ${run.id}`).run;
    const is = (what: 'state' | 'activity', value: string) =>
      expect.poll(async () => (await now())[what], { timeout: 20_000 }).toBe(value);
    const go = (on: string) => {
      writeFileSync(join(run.cwd, `go-${on}`), '');
    };
    await is('activity', 'debugging');
    go('interrupt');
    await is('state', 'idle');
    go('prompt');
    await is('state', 'working');
    expect((await now()).activity).toBeUndefined();
    go('end');
  });

  // Luke 12/29: "Working" beside a finished task whose agent only answered his comments.
  test('an agent that answers comments says so until it changes the code', async () => {
    const w = await world({ agents: { worker: 'answers-comments' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Add retries'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
    const comment = {
      path: 'a.rs',
      side: 'new',
      line: 3,
      endLine: 3,
      quote: 'n = 3',
      body: 'why?',
    };
    await w.capJson`comment review ${task.id} --comments ${JSON.stringify([comment])}`;
    const now = async () => (await w.capJson<{ run: Run }>`run get ${run.id}`).run.activity;
    const at = () => {
      const f = join(run.cwd, 'at.txt');
      return existsSync(f) ? readFileSync(f, 'utf8').trim() : '';
    };
    await expect.poll(at, { timeout: 20_000 }).toBe('looked');
    expect(await now()).toBe('answering');
    writeFileSync(join(run.cwd, 'go-looked'), '');
    await expect.poll(now, { timeout: 20_000 }).toBe('coding');
    writeFileSync(join(run.cwd, 'go-changed'), '');
    await expect.poll(now, { timeout: 20_000 }).toBeUndefined();
  });
});
