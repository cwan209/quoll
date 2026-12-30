// Load round 41 (12/23): with a slow disk the daemon answered after more than 2 s, and an agent's
// command said "captaind did not answer, report this and stop". Rust only.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import type { Ask, Run, Task } from '@captain/protocol';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

function pidOf(w: World): number {
  return Number(readFileSync(join(w.home, 'captaind.pid'), 'utf8').trim());
}

describe.skipIf(!realDaemonAvailable())('a daemon that is slow to answer', () => {
  test('a command waits for it instead of calling it gone', { timeout: 60_000 }, async () => {
    const w = await world();
    const pid = pidOf(w);
    process.kill(pid, 'SIGSTOP');
    const asked = [w.cap`task list --json`, w.cap`daemon status`];
    try {
      await sleep(4000);
    } finally {
      process.kill(pid, 'SIGCONT');
    }
    const [list, status] = await Promise.all(asked);
    expect(list?.code).toBe(0);
    expect(status?.stdout).toContain('captaind is running');
  });

  // Exploratory 215, 12/29: the hooks of an agent give up after a second. What they had to say was
  // only read by the next daemon, and the agent counted as starting for good.
  test('an agent that starts meanwhile is known to work', { timeout: 60_000 }, async () => {
    const w = await world({ agents: { worker: 'idle' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'One'} --brief ${'b'}`;
    await w.capJson`run start ${task.id}`;
    const pid = pidOf(w);
    process.kill(pid, 'SIGSTOP');
    try {
      await sleep(5000);
    } finally {
      process.kill(pid, 'SIGCONT');
    }
    const state = async () => (await w.capJson<{ items: Run[] }>`run list`).items[0]?.state;
    await until('at work', async () => (await state()) === 'working', 15_000);
  });

  // Exploratory 216, 12/29: the question was lost, and the agent stood at a dialog nobody knew of.
  test('what an agent asks meanwhile is on a card afterwards', { timeout: 60_000 }, async () => {
    const w = await world({ agents: { worker: 'ask-permission' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'One'} --brief ${'b'}`;
    await w.capJson`run start ${task.id}`;
    const pid = pidOf(w);
    process.kill(pid, 'SIGSTOP');
    try {
      await sleep(6000);
    } finally {
      process.kill(pid, 'SIGCONT');
    }
    const asked = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    await until('the card', async () => (await asked()).length === 1, 15_000);
    const [card] = await asked();
    expect(card).toMatchObject({ kind: 'permission', taskId: task.id });
    await w.capJson`ask decide ${card?.id ?? ''} --decision allow`;
    const decided = () => w.agentLog().filter((e) => e.t === 'permission');
    await until('the answer', () => Promise.resolve(decided().length === 1), 15_000);
    expect(decided()[0]).toMatchObject({ answer: 'hook', approved: true });
  });

  // Exploratory 272, 12/30: the daemon got to an older hook after the request, and that closed the
  // new card as "answered in the terminal". The agent stood there, and nobody was asked.
  test('a hook from before the question does not close its card', { timeout: 60_000 }, async () => {
    const w = await world({ agents: { worker: 'ask-permission-late-hook' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'One'} --brief ${'b'}`;
    await w.capJson`run start ${task.id}`;
    const late = join(w.home, '..', 'late-hook.txt');
    const heard = () => existsSync(late) && readFileSync(late, 'utf8').includes('sent=0');
    await until('the late hook', () => Promise.resolve(heard()), 20_000);
    const { items } = await w.capJson<{ items: Ask[] }>`ask list`;
    expect(items).toMatchObject([{ kind: 'permission', state: 'open' }]);
    await w.capJson`ask decide ${items[0]?.id ?? ''} --decision allow`;
    const decided = () => w.agentLog().filter((e) => e.t === 'permission');
    await until('the answer', () => Promise.resolve(decided().length === 1), 15_000);
    expect(decided()[0]).toMatchObject({ answer: 'hook', approved: true });
  });
});
