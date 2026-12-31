/**
 * What the leader of a task does with git in the task's own worktree, while its subtasks finish.
 * Subtasks were merged into whatever was checked out there: with `main`, into the person's own
 * `main`, and the task was done with nothing delivered. A file it was about to commit kept every
 * subtask out, for good (exploratory round 284, 12/31).
 */
import { execFileSync } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import type { Ask, Run } from '@captain/protocol';
import { afterAll, expect, test } from 'vitest';

import { closeAllWorlds, type World, world } from '../../harness.ts';
import { approve, approvedTree, node, release, sleep, until, working } from '../m3/live-tree.ts';

afterAll(closeAllWorlds);

const git = (cwd: string, ...args: string[]): string =>
  execFileSync('git', args, { cwd, encoding: 'utf8' }).trim();

const cards = async (w: World): Promise<Ask[]> =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;

/** `does` runs in the leader's worktree before the first subtask is done; `$GO` appears after that. */
const CASES: { name: string; does: string; waits?: true; leaves?: string }[] = [
  {
    name: 'has the default branch checked out',
    does: 'git checkout -q --ignore-other-worktrees main',
  },
  { name: 'left a file staged', does: 'echo l > leader.txt; git add -A', leaves: 'leader.txt' },
  {
    name: 'commits what it staged only later',
    does: 'echo l > leader.txt; git add -A; until [ -e "$GO" ]; do sleep 0.2; done; git commit -qm lead',
    waits: true,
  },
  {
    name: 'looks at another branch meanwhile',
    does: 'git switch -qc look main; until [ -e "$GO" ]; do sleep 0.2; done; git switch -q -',
    waits: true,
  },
];

test.concurrent.each(CASES)(
  'subtasks are delivered when their leader $name',
  async ({ does, waits, leaves }) => {
    const w = await world({
      agents: { worker: 'gated-commit', leader: 'leader-obeys', verifier: 'verify-pass' },
      env: { CAPTAIN_SCHEDULER: '1', CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const { root, kids } = await approvedTree(w, ['A', 'B']);
    const [a, b] = [kids['A'], kids['B']];
    if (a === undefined || b === undefined) throw new Error('no subtasks');
    await approve(w, root);
    await until('both at work', async () => (await working(w, a.id)) && (await working(w, b.id)));

    const leader = async (): Promise<Run | undefined> =>
      (await w.capJson<{ items: Run[] }>`run list --limit 50`).items.find(
        (r) => r.role === 'leader' && r.taskId === root.id,
      );
    const go = join(w.home, 'go');
    await until('leader idle', async () => (await leader())?.state === 'idle');
    await w.capJson`run send ${(await leader())?.id ?? ''} --text ${`DO GO='${go}'; ${does}`}`;
    const at = waits === true ? 'working' : 'idle';
    const heard = (): boolean =>
      w.agentLog().some((e) => e.t === 'input' && String(e['text']).includes('DO GO='));
    await until('the leader did it', async () => heard() && (await leader())?.state === at);

    const own = join(w.home, 'worktrees', root.id);
    const before = git(w.repo, 'rev-parse', 'main');
    for (const kid of [a, b]) {
      release(w, kid.id);
      await until('done', async () => (await node(w, kid.id)).intent === 'done');
    }
    if (waits === true) {
      await sleep(3000);
      expect(await cards(w)).toEqual([]);
      expect(git(w.repo, 'rev-parse', 'main')).toBe(before);
      writeFileSync(go, '');
    }
    await until('all done', async () => (await node(w, root.id)).intent === 'done', 60_000);

    const delivered = (): string[] => git(w.remote, 'ls-tree', '--name-only', 'main').split('\n');
    await until('delivered', () => Promise.resolve(delivered().includes(`${b.id}.txt`)), 30_000);
    expect(delivered()).toContain(`${a.id}.txt`);
    expect(await cards(w)).toEqual([]);
    if (leaves !== undefined) expect(existsSync(join(own, leaves))).toBe(true);
  },
  180_000,
);
