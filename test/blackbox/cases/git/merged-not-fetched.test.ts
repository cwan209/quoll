// Exploratory round 185 (12/28): a task that waits for the merge of a PR began on the old code when
// git could not reach GitHub just then (a key that is gone, a sign-in that ran out), without a word.
import { execFileSync } from 'node:child_process';
import { readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { node, sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('a merge git cannot fetch', { timeout: 180_000 }, () => {
  test('holds the next task up, says why, and lets it go later', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const gh = w.github;
    if (gh === null) throw new Error('no fake GitHub');
    const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
    const refused = join(w.home, 'ssh-refused');
    const ssh = `#!/bin/sh
[ -e "${refused}" ] && { echo 'git@github.com: Permission denied (publickey).' >&2; exit 255; }
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*) exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
    writeFileSync(join(bin, 'ssh'), ssh, { mode: 0o755 });
    const git = (cwd: string, ...args: string[]) =>
      execFileSync('git', ['-c', 'user.name=z', '-c', 'user.email=z@example.com', ...args], {
        cwd,
      });
    git(w.repo, 'remote', 'set-url', 'origin', 'git@github.com:acme/app.git');

    await w.capJson`source add gh-mine --kind github-pr`;
    // What the first look finds is no news.
    gh.set([]);
    await w.capJson`source poll gh-mine`;
    const make = async (title: string) =>
      (
        await w.capJson<{
          task: Task;
        }>`task new ${title} --phase approved --brief hi --acceptance ok --yes`
      ).task;
    const first = await make('Login');
    const then = await make('Logout');
    await w.capJson`task block ${first.id} ${then.id} --until-merged`;
    await w.capJson`run start ${first.id}`;
    await until('the PR', () =>
      Promise.resolve(gh.calls().some((a) => a[0] === 'pr' && a[1] === 'create')),
    );
    await until('the first to be done', async () => (await node(w, first.id)).intent === 'done');

    const other = join(w.home, 'other');
    git(w.home, 'clone', '-q', w.remote, other);
    git(other, 'merge', '-q', '--no-ff', '--no-edit', `origin/${branchOf(first)}`);
    git(other, 'push', '-q', 'origin', 'HEAD:main');
    writeFileSync(refused, '');
    const pr = { repo: 'acme/app', number: 1, headRef: branchOf(first), headSha: 'a1' };
    gh.set([{ ...pr, state: 'MERGED' }]);
    await w.capJson`source poll gh-mine`;

    const cards = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.filter((a) =>
        a.body.includes('Permission denied (publickey)'),
      );
    await until('the card', async () => (await cards()).length === 1);
    await sleep(2000);
    expect((await node(w, then.id)).currentRunId).toBeNull();

    rmSync(refused);
    await until('the second to be done', async () => (await node(w, then.id)).intent === 'done');
    const { items } = await w.capJson<{ items: Run[] }>`run list --limit 50`;
    const run = items.find((r) => r.taskId === then.id && r.role === 'worker');
    expect(readdirSync(run?.cwd ?? '').some((f) => f.includes(first.id))).toBe(true);
    expect(await cards()).toEqual([]);
  });
});
