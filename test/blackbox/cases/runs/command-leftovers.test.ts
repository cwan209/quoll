// Exploratory test, 12/27: what the person's own commands leave running, and an install that a
// daemon did not finish.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const worldWith = async (config: (w: World) => unknown) => {
  const w = await world({
    agents: { worker: 'commit-task', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1' },
  });
  writeFileSync(join(w.home, 'config.json'), JSON.stringify(config(w)));
  const { task } = await w.capJson<{
    task: Task;
  }>`task new One --phase approved --brief go --acceptance ok`;
  const done = () =>
    until('the task to be done', async () => {
      const now = await w.capJson<{ task: Task }>`task get ${task.id}`;
      return now.task.intent === 'done';
    });
  return { w, task, done };
};

const words = (file: string) =>
  existsSync(file) ? readFileSync(file, 'utf8').split(/\s+/).filter(Boolean) : [];

const runs = (pid: string) => {
  try {
    process.kill(Number(pid), 0);
    return true;
  } catch {
    return false;
  }
};

describe.skipIf(!realDaemonAvailable())('left running', { timeout: 120_000 }, () => {
  // It kept the port, and the next check of another task tested this one's code.
  test('a server that a check started is stopped with it', async () => {
    const { w, task, done } = await worldWith((w) => ({
      verify: {
        commands: [`sleep 600 >/dev/null 2>&1 & echo $! >> ${join(w.home, 'pids')}; true`],
      },
    }));
    await w.cap`run start ${task.id}`;
    await done();
    const pids = words(join(w.home, 'pids'));
    expect(pids).not.toEqual([]);
    expect(pids.filter(runs)).toEqual([]);
  });

  // It was waited for until the ten minutes for an install were over.
  test('a server among the setup commands does not hold the task up', async () => {
    const { w, task, done } = await worldWith((w) => ({
      setup: { repos: { [w.repo]: ['sleep 600 &'] } },
    }));
    await w.cap`run start ${task.id}`;
    await done();
    const { items } = await w.capJson<{
      items: { text?: string | null }[];
    }>`task history ${task.id}`;
    const note = items.map((n) => n.text).find((n) => n?.includes('Worktree setup'));
    expect(note ?? '').toContain('it left something running, which was stopped');
  });

  // The agent started beside the old install, or with half of the packages, and nobody said so.
  test('an install that a killed daemon left is ended and done again', async () => {
    const { w, task, done } = await worldWith((w) => {
      const log = join(w.home, 'installs');
      return {
        setup: {
          repos: { [w.repo]: [`echo start $$ >> ${log}; sleep 5; echo end $$ >> ${log}`] },
        },
      };
    });
    const log = join(w.home, 'installs');
    const first = w.cap`run start ${task.id}`.catch(() => undefined);
    await until('the install', () => Promise.resolve(words(log).length === 2));
    // The daemon notes the process once it has seen it.
    const note = join(w.home, 'git-in-progress', `setup-${task.id}`);
    await until('its note', () =>
      Promise.resolve(existsSync(note) && readFileSync(note, 'utf8').includes('pid')),
    );
    await w.daemon.kill9();
    await first;
    await w.daemon.start();
    await w.cap`run start ${task.id}`;
    await done();
    const [, one, , two] = words(log);
    expect(words(log)).toEqual(['start', one, 'start', two, 'end', two]);
    expect(existsSync(note)).toBe(false);
  });
});
