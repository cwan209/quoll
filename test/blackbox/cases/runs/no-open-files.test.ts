// Exploratory 215, 12/29: for some seconds the daemon could open no file, as on a computer with too
// many open files. Each task handed over meanwhile got a card, and one that was starting stood still.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { checkInvariants } from '../../invariants.ts';
import { sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

function pidOf(w: World): string {
  const pid = w.daemon.pid();
  if (pid === null) throw new Error('no daemon');
  return String(pid);
}

function limit(w: World, files: number): void {
  execFileSync('prlimit', ['--pid', pidOf(w), `--nofile=${files}:`]);
}

/** Room for `spare` more: a caller is still heard, and no program can be started. */
function noFiles(w: World, spare: number): void {
  const used = new Set(readdirSync(`/proc/${pidOf(w)}/fd`).map(Number));
  let free = 0;
  while (used.has(free)) free += 1;
  limit(w, free + spare);
}

// `prlimit` and `/proc` are Linux's.
describe.skipIf(!realDaemonAvailable() || process.platform !== 'linux')(
  'a daemon without an open file left',
  { timeout: 90_000 },
  () => {
    test('a task handed over meanwhile is checked a little later, without a card', async () => {
      const w = await world({
        agents: { worker: 'gated-commit', verifier: 'verify-pass' },
        env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
      });
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${'Write a file'} --phase approved --brief ${'b'} --acceptance ${'a'}`;
      await w.capJson`run start ${task.id}`;
      const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
      // It has committed and waits for the gate before it hands over.
      await sleep(3000);
      const gates = join(dirname(w.home), 'gates');
      mkdirSync(gates, { recursive: true });
      noFiles(w, 2);
      writeFileSync(join(gates, task.id), '');
      await until('the hand-over', async () => (await now()).intent === 'verify', 20_000);
      // Longer than git is asked again.
      await sleep(8000);
      limit(w, 4096);
      await until('done', async () => (await now()).intent === 'done', 40_000);
      expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
      expect((await checkInvariants(w)).violations).toEqual([]);
    });

    test('agents that a new daemon resumes meanwhile start later, without a card', async () => {
      const w = await world({ agents: { worker: 'idle' } });
      const ids: string[] = [];
      for (const title of ['One', 'Two', 'Three']) {
        const { task } = await w.capJson<{ task: Task }>`task new ${title} --brief ${'b'}`;
        await w.capJson`run start ${task.id}`;
        ids.push(task.id);
      }
      const atWork = async () => {
        const runs = (await w.capJson<{ items: Run[] }>`run list`).items;
        return ids.filter((id) => runs.some((r) => r.taskId === id && r.state === 'working'))
          .length;
      };
      await until('all at work', async () => (await atWork()) === 3, 30_000);
      await w.daemon.kill9();
      await w.daemon.start();
      // They start one after another.
      noFiles(w, 2);
      await sleep(4000);
      limit(w, 4096);
      await until('all back', async () => (await atWork()) === 3, 30_000);
      expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
    });
  },
);
