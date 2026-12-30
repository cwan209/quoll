// Exploratory round 245 (12/29): the database was put back from an older copy, as after an upgrade
// that went wrong. A task whose worktree was made since could not be started any more.
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'a worktree that an older database does not know goes on being its task’s',
  { timeout: 90_000 },
  async () => {
    const w = await world({ agents: { worker: 'gated-commit' } });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief go --acceptance ok`;
    const files = () => readdirSync(w.home).filter((f) => f.startsWith('captain.db'));
    await w.daemon.stop();
    copyFileSync(join(w.home, 'captain.db'), join(w.home, 'older'));
    await w.daemon.start();

    await w.capJson`run start ${task.id}`;
    const dir = join(w.home, 'worktrees', task.id);
    await until('the worktree', () => Promise.resolve(existsSync(join(dir, 'README.md'))));
    const git = (...args: string[]) =>
      execFileSync('git', ['-C', dir, '-c', 'user.name=a', '-c', 'user.email=a@b.test', ...args], {
        encoding: 'utf8',
      });
    writeFileSync(join(dir, 'done.md'), 'done');
    git('add', 'done.md');
    git('commit', '-qm', 'done since');
    writeFileSync(join(dir, 'open.md'), 'open');

    await w.daemon.stop();
    for (const f of files()) rmSync(join(w.home, f));
    copyFileSync(join(w.home, 'older'), join(w.home, 'captain.db'));
    await w.daemon.start();
    const again = await w.capArgv(['run', 'start', task.id]);
    expect(again.stderr).toBe('');
    expect(git('log', '--format=%s')).toContain('done since');
    expect(existsSync(join(dir, 'open.md'))).toBe(true);
    // What was committed before counts as the task's: its work begins at main.
    const main = git('rev-parse', 'main').trim();
    expect((await w.cap`task commits ${task.id}`).stdout).toContain(`baseSha: ${main}`);
  },
);
