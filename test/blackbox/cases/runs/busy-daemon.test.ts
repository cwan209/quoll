// Load round 41 (12/23): with a slow disk the daemon answered after more than 2 s, and an agent's
// command said "captaind did not answer, report this and stop". Rust only.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import type { Run, Task } from '@captain/protocol';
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
});
