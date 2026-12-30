// Random walk, 12/30: one PR a subtask, and one was merged after a change on GitHub. Another subtask
// built on what was merged then. The tree's branch had the merged one as it was before, and a card
// asked which PR goes first, of two that had no conflict.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'work on top of a merged PR joins the tree, without a card',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const gh = w.github;
    if (gh === null) throw new Error('no fake GitHub');
    await w.capJson`source add gh-mine --kind github-pr`;
    const { task: root } = await w.capJson<{
      task: Task;
    }>`task new Root --phase approved --brief go --acceptance ok --pr-per-subtask`;
    const make = async (title: string) => {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${title} --parent ${root.id} --phase approved --brief go --acceptance ok`;
      await w.capJson`run start ${task.id}`;
      await until(`the PR of ${title}`, async () => {
        const past = await w.capJson<{ items: { text: string }[] }>`task history ${task.id}`;
        return past.items.some((i) => i.text.includes('opened by Quoll, draft'));
      });
      return task;
    };
    const [first, second] = [await make('First'), await make('Second')];
    const as = ['-c', 'user.name=w', '-c', 'user.email=w@example.com'];
    const git = (at: string, ...args: string[]) =>
      execFileSync('git', ['-C', at, ...as, ...args], { encoding: 'utf8' }).trim();
    const tree = (what: string) => {
      try {
        return git(w.repo, 'show', `${branchOf(root)}:${what}`);
      } catch {
        return '';
      }
    };
    const [shared, own] = [`${first.id}.txt`, `${second.id}.txt`];
    await until('both to be in the tree', () =>
      Promise.resolve(tree(shared) !== '' && tree(own) !== ''),
    );

    // Changed on GitHub, then merged.
    const hub = join(w.home, '..', 'hub');
    execFileSync('git', ['clone', '-q', w.remote, hub]);
    git(hub, 'checkout', '-q', '-b', 'x', `origin/${branchOf(first)}`);
    writeFileSync(join(hub, shared), 'as merged\n');
    git(hub, 'commit', '-qam', 'Say it better');
    git(hub, 'push', '-q', 'origin', `x:${branchOf(first)}`);
    const headSha = git(hub, 'rev-parse', 'x');
    git(hub, 'checkout', '-q', 'main');
    git(hub, 'merge', '-q', '--squash', 'x');
    git(hub, 'commit', '-qm', 'First (#1)');
    git(hub, 'push', '-q', 'origin', 'main');
    const pr = { repo: 'acme/app', number: 1, headRef: branchOf(first), headSha };
    const open = { repo: 'acme/app', number: 2, headRef: branchOf(second) };
    gh.set([{ ...pr, state: 'MERGED', mergeSha: git(hub, 'rev-parse', 'main') }, open]);
    await w.capJson`source poll gh-mine`;

    const set = async (intent: string) => {
      const { version } = await node(w, second.id);
      await w.capJson`task set ${second.id} --intent ${intent} --expect-version ${version}`;
    };
    await set('todo');
    const at = join(w.home, 'worktrees', second.id);
    git(at, 'fetch', '-q', 'origin');
    git(at, 'merge', '-q', '--no-edit', 'origin/main');
    writeFileSync(join(at, shared), 'on top of it\n');
    git(at, 'commit', '-qam', 'Go on from there');
    await set('done');

    await until('it to be in the tree', () => Promise.resolve(tree(shared) === 'on top of it'));
    expect(tree(own)).not.toBe('');
    const asks = await w.capJson<{ items: Ask[] }>`ask list --state open`;
    expect(asks.items.map((a) => a.body)).toEqual([]);
  },
);
