// The check command of a finished tree rewrote a tracked file and made a new one in the tree's
// worktree. A subtask added after that changed the same files, and git refused to merge it: the tree
// stood still (12/29).
import { execFileSync } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { child, node, release, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')));
const git = (cwd: string, ...args: string[]) =>
  execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', ...args], {
    cwd,
    env,
    encoding: 'utf8',
  });

describe.skipIf(!realDaemonAvailable())('files that a check left', { timeout: 180_000 }, () => {
  test('are not in the way of a later subtask', async () => {
    const w = await world({
      agents: { worker: 'gated-commit', leader: 'idle', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const commands = ['echo checked >> README.md; echo checked > report.txt'];
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands } }));
    const { task: root } = await w.capJson<{ task: Task }>`task new ${'Root'} --phase approved`;
    const at = join(w.home, 'worktrees', root.id);
    const done = async () => (await node(w, root.id)).intent === 'done';
    const a = await child(w, root.id, 'a');
    release(w, a.id);
    await until('the tree to be done', done, 90_000);
    expect(existsSync(join(at, 'report.txt'))).toBe(true);

    const b = await child(w, root.id, 'b');
    const its = join(w.home, 'worktrees', b.id);
    const begun = async () =>
      Promise.resolve(
        existsSync(its) && git(its, 'log', '-1', '--format=%s').startsWith('work on'),
      );
    await until('b to commit', begun);
    writeFileSync(join(its, 'README.md'), 'from b\n');
    writeFileSync(join(its, 'report.txt'), 'from b\n');
    git(its, 'add', '-A');
    git(its, 'commit', '-qm', 'both files');
    release(w, b.id);
    await until('b to be done', async () => (await node(w, b.id)).intent === 'done');
    await until('the tree to be done again', done, 90_000);
    expect(git(at, 'show', 'HEAD:README.md')).toBe('from b\n');
    expect(git(at, 'show', 'HEAD:report.txt')).toBe('from b\n');
  });
});
