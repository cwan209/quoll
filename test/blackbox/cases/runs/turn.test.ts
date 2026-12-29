// `capi turn` (Luke 12/28): agents of parallel tasks waited for one set of Docker tests while the app
// said "Working". The one that waits says for whom (protocol 1.98), until it has its turn.
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { sleep } from '../m3/live-tree.ts';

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

    // Exploratory 217, 12/29: Quoll's own check ran into the tests of an agent whose turn it was, and
    // good work went back to its worker.
    test('a check that failed beside a test whose turn it was runs again after it', async () => {
      const w = await world({
        agents: { worker: 'commit-task', verifier: 'verify-pass' },
        env: { CAPTAIN_AUTO_VERIFY: '1' },
      });
      // One container name for the whole machine.
      const container = join(w.home, 'container');
      const log = join(w.home, 'begun');
      const begun = () => readFileSync(log, 'utf8').length;
      const suite = `echo >> '${log}'; mkdir '${container}' && rmdir '${container}'`;
      const config = { verify: { commands: [suite] } };
      writeFileSync(join(w.home, 'config.json'), JSON.stringify(config));
      const name = basename(w.repo).replace(/[^A-Za-z0-9\-_.]/gu, '-');
      const go = join(w.home, 'go-end');
      const others = `mkdir '${container}'; while [ ! -e '${go}' ]; do sleep 0.1; done; rmdir '${container}'`;
      const other = w.capArgv(['turn', name, '--', 'sh', '-c', others]);
      await expect.poll(() => existsSync(container), { timeout: 10_000 }).toBe(true);

      const { task } = await w.capJson<{ task: Task }>`task new ${'First'} --acceptance ok`;
      await w.capJson`run start ${task.id}`;
      const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
      await expect.poll(async () => (await now()).intent, { timeout: 30_000 }).toBe('verify');
      await sleep(4000);
      writeFileSync(go, '');
      expect((await other).code).toBe(0);
      await expect.poll(async () => (await now()).intent, { timeout: 30_000 }).toBe('done');
      const { items } = await w.capJson<{ items: { result: string }[] }>`verdict list ${task.id}`;
      expect(items.map((v) => v.result)).not.toContain('fail');

      // Known by now to need its turn, it does not begin beside the next one.
      rmSync(go);
      const before = begun();
      const next = w.capArgv(['turn', name, '--', 'sh', '-c', `${others}; ${suite}`]);
      await expect.poll(() => existsSync(container), { timeout: 10_000 }).toBe(true);
      const { task: second } = await w.capJson<{
        task: Task;
      }>`task new ${'Second'} --acceptance ok`;
      await w.capJson`run start ${second.id}`;
      const then = async () => (await w.capJson<{ task: Task }>`task get ${second.id}`).task;
      await expect.poll(async () => (await then()).intent, { timeout: 30_000 }).toBe('verify');
      await sleep(4000);
      expect(begun()).toBe(before);
      writeFileSync(go, '');
      expect((await next).code).toBe(0);
      await expect.poll(async () => (await then()).intent, { timeout: 30_000 }).toBe('done');
    });
  },
);
