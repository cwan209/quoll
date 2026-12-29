import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { afterEach, expect, test } from 'vitest';

import { closeAllWorlds, world } from '../../harness.ts';
import { child, node, release, until } from '../m3/live-tree.ts';

// Files committed with Windows line ends before `.gitattributes` asked for others are "modified" for
// git though nobody changed them. No subtask could be merged, and nothing landed (12/29).
afterEach(closeAllWorlds);

test('files whose line ends git would change stop neither a merge nor the landing', async () => {
  const w = await world({
    agents: { worker: 'gated-commit', leader: 'idle', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
  });
  const git = (at: string, ...args: string[]): string => {
    const me = ['-c', 'user.name=me', '-c', 'user.email=me@example.com'];
    return spawnSync('git', ['-C', at, ...me, ...args], { encoding: 'utf8' }).stdout.trim();
  };
  const win = join(w.repo, 'win.txt');
  git(w.repo, 'remote', 'remove', 'origin');
  writeFileSync(win, 'one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n');
  git(w.repo, 'add', '-A');
  git(w.repo, 'commit', '-qm', 'windows file');
  writeFileSync(join(w.repo, '.gitattributes'), '*.txt text\n');
  git(w.repo, 'add', '.gitattributes');
  git(w.repo, 'commit', '-qm', 'attributes');
  writeFileSync(win, readFileSync(win));
  expect(git(w.repo, 'status', '--porcelain')).toContain('win.txt');

  const root = (await w.capJson<{ task: { id: string } }>`task new ${'R'} --phase approved`).task;
  const tasks = [await child(w, root.id, 'A'), await child(w, root.id, 'B')];
  for (const [i, t] of tasks.entries()) {
    const dir = join(w.home, 'worktrees', t.id);
    const committed = () => existsSync(dir) && git(dir, 'log', '-1', '--format=%s');
    await until(`${t.title} commits`, async () =>
      Promise.resolve(String(committed()).startsWith('work on')),
    );
    const file = join(dir, 'win.txt');
    const [from, to] = i === 0 ? ['one', 'ONE'] : ['five', 'FIVE'];
    writeFileSync(file, readFileSync(file, 'utf8').replace(from, to));
    git(dir, 'commit', '-qam', `edit ${to}`);
    release(w, t.id);
  }
  await until('the tree is done', async () => (await node(w, root.id)).intent === 'done', 60_000);
  await until('it is in main', async () =>
    Promise.resolve(git(w.repo, 'show', 'main:win.txt') === 'ONE\ntwo\nthree\nfour\nFIVE'),
  );
  expect(git(w.repo, 'status', '--porcelain')).toBe('');
  expect((await w.capJson<{ items: unknown[] }>`ask list --state open`).items).toEqual([]);
}, 120_000);
