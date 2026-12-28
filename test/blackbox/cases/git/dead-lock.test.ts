// Exploratory round 183 (12/27): a git that was killed left its lock file, and the tree's merge
// stood still with a card that asked the person to delete a file inside `.git`.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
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
});
