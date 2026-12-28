// Exploratory round 186 (12/28): Express answers 404 for every file it is asked to send by a path
// with a hidden folder in it, so correct code failed in each task's worktree under `~/.captain`.
import { existsSync, lstatSync, mkdirSync, readdirSync, realpathSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Ask, Run } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { child, node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('a worktree', { timeout: 120_000 }, () => {
  test('is in no hidden folder, and a tree works there from start to end', async () => {
    const w = await world({
      hiddenHome: true,
      agents: { worker: 'hand-over-text', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const made = await w.capArgv([
      ...['task', 'new', 'Tree', '--brief', 'go'],
      ...['--acceptance', 'ok', '--json'],
    ]);
    const root = (JSON.parse(made.stdout) as { data: { task: { id: string } } }).data.task.id;
    const { id: part } = await child(w, root, 'A');
    await child(w, root, 'B');
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('the tree is done', async () => (await node(w, root)).intent === 'done');

    const { items } = await w.capJson<{ items: Run[] }>`run list`;
    const cwd = items.find((r) => r.taskId === part)?.cwd;
    expect(cwd).toBe(join(w.home, 'worktrees', part));
    const place = join(realpathSync(dirname(w.home)), 'Library/Quoll/captain/worktrees');
    expect(realpathSync(join(w.home, 'worktrees'))).toBe(place);
    expect(existsSync(join(place, root))).toBe(true);

    await w.daemon.stop();
    await w.daemon.start();
    expect(realpathSync(join(w.home, 'worktrees'))).toBe(place);
    await w.capJson`task archive ${root} --yes`;
    expect(readdirSync(place)).toEqual([]);
  });

  test('that was in one goes on in its new place', async () => {
    const w = await world({
      hiddenHome: true,
      agents: { worker: 'hand-over-text', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const [library, worktrees] = [join(dirname(w.home), 'Library'), join(w.home, 'worktrees')];
    // As an older Quoll left it.
    await w.daemon.stop();
    rmSync(library, { recursive: true });
    rmSync(worktrees);
    await w.daemon.start();

    const made = await w.capArgv([
      ...['task', 'new', 'Tree', '--brief', 'go'],
      ...['--acceptance', 'ok', '--json'],
    ]);
    const root = (JSON.parse(made.stdout) as { data: { task: { id: string } } }).data.task.id;
    const { id: part } = await child(w, root, 'A');
    await child(w, root, 'B');
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('a subtask has its worktree', () =>
      Promise.resolve(existsSync(join(worktrees, part, '.git'))),
    );
    expect(lstatSync(worktrees).isSymbolicLink()).toBe(false);
    await w.daemon.stop();
    mkdirSync(library);
    await w.daemon.start();

    expect(readdirSync(join(library, 'Quoll/captain/worktrees'))).toContain(part);
    await until('the tree is done', async () => (await node(w, root)).intent === 'done');
    // Every agent went on in its conversation, which is filed under the old place.
    expect((await w.capJson<{ items: Ask[] }>`ask list --state open`).items).toEqual([]);
    // The last agent may still be on its way out.
    await w.capJson`task archive ${root} --stop-runs --yes`;
    expect(readdirSync(worktrees)).toEqual([]);
  });
});
