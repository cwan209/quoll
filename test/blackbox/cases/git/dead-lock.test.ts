// Exploratory round 183 (12/27): a git that was killed left its lock file, and the tree's merge
// stood still with a card that asked the person to delete a file inside `.git`.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { child, node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('locks of a killed git', { timeout: 120_000 }, () => {
  test('do not hold up a tree', async () => {
    const w = await world({
      agents: { worker: 'hand-over-text', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const made = await w.capArgv([
      ...['task', 'new', 'Tree', '--brief', 'go'],
      ...['--acceptance', 'ok', '--json'],
    ]);
    const root = (JSON.parse(made.stdout) as { data: { task: { id: string } } }).data.task.id;
    await child(w, root, 'A');
    await child(w, root, 'B');
    await w.capJson`plan approve ${root} --expect-version 0`;

    const git = join(w.repo, '.git');
    const own = join(git, 'worktrees', root);
    await until('the tree has its worktree', () =>
      Promise.resolve(existsSync(join(own, 'HEAD')) && existsSync(join(own, 'index'))),
    );
    const branch = readFileSync(join(own, 'HEAD'), 'utf8').trim().replace('ref: ', '');
    const locks = [join(own, 'index.lock'), join(own, 'HEAD.lock'), join(git, `${branch}.lock`)];
    for (const lock of locks) writeFileSync(lock, '');

    await until('the tree is done', async () => (await node(w, root)).intent === 'done');
    expect(locks.filter((l) => existsSync(l))).toEqual([]);
  });

  test('of a fetch do not keep new tasks on the old main', async () => {
    const w = await world({ agents: { worker: 'idle' } });
    const other = join(w.home, 'other');
    const git = (cwd: string, ...args: string[]) =>
      execFileSync('git', ['-c', 'user.name=z', '-c', 'user.email=z@example.com', ...args], {
        cwd,
      });
    git(w.home, 'clone', '-q', w.remote, other);
    writeFileSync(join(other, 'newer.txt'), 'x');
    git(other, 'add', '-A');
    git(other, 'commit', '-qm', 'newer');
    git(other, 'push', '-q', 'origin', 'HEAD:main');
    const refs = join(w.repo, '.git', 'refs', 'remotes', 'origin');
    mkdirSync(refs, { recursive: true });
    writeFileSync(join(refs, 'main.lock'), '');

    const made = await w.capArgv([
      ...['task', 'new', 'One', '--phase', 'approved', '--brief', 'go'],
      ...['--acceptance', 'ok', '--json'],
    ]);
    const { id } = (JSON.parse(made.stdout) as { data: { task: { id: string } } }).data.task;
    const { run } = await w.capJson<{ run: Run }>`run start ${id}`;
    expect(existsSync(join(run.cwd, 'newer.txt'))).toBe(true);
    expect(existsSync(join(refs, 'main.lock'))).toBe(false);
  });
});
