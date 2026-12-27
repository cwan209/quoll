// Random plans, 12/27: GitHub can delete a branch as its PR is merged. When that happened while the
// PR stacked on it went out, GitHub refused that one, and all that waited for it stood still behind
// a card.
import { execFileSync } from 'node:child_process';
import { existsSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('the PR below is merged', { timeout: 120_000 }, () => {
  test('and its branch deleted while the next PR goes out: that one goes against main', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
    // Origin is at GitHub as far as git can tell: one on this disk would take the work without a PR.
    const ssh = `#!/bin/sh
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*) exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
    writeFileSync(join(bin, 'ssh'), ssh, { mode: 0o755 });
    const url = 'git@github.com:acme/app.git';
    execFileSync('git', ['-C', w.repo, 'remote', 'set-url', 'origin', url]);

    const { task: root } = await w.capJson<{
      task: Task;
    }>`task new Root --phase approved --brief go --acceptance ok --pr-per-subtask`;
    const sub = async (title: string) =>
      (
        await w.capJson<{
          task: Task;
        }>`task new ${title} --parent ${root.id} --phase approved --brief go --acceptance ok`
      ).task;
    const [a, b] = [await sub('A'), await sub('B')];
    await w.capJson`task block ${a.id} ${b.id}`;

    // `gh` says when it is asked for the upper PR, and goes on once the lower one is merged.
    const [asked, merged] = [join(w.home, 'asked'), join(w.home, 'merged')];
    const gh = join(bin, 'gh');
    renameSync(gh, `${gh}.real`);
    const script = `#!/bin/sh
case "$*" in
  "pr create "*"--base ${branchOf(a)} "*)
    touch "${asked}"
    while [ ! -e "${merged}" ]; do sleep 0.1; done
    echo 'pull request create failed: GraphQL: Base ref must be a branch (createPullRequest)' >&2
    exit 1 ;;
esac
exec "${gh}.real" "$@"
`;
    writeFileSync(gh, script, { mode: 0o755 });

    const creates = () => (w.github?.calls() ?? []).filter((x) => x[1] === 'create');
    await w.cap`run start ${a.id}`;
    await until('the lower PR', () => Promise.resolve(creates().length === 1));
    await w.cap`run start ${b.id}`;
    await until('the upper PR to go out', () => Promise.resolve(existsSync(asked)));

    const hub = join(w.home, '..', 'hub');
    execFileSync('git', ['clone', '-q', w.remote, hub]);
    const git = (...args: string[]) =>
      execFileSync(
        'git',
        ['-C', hub, '-c', 'user.name=hub', '-c', 'user.email=hub@example.com', ...args],
        { encoding: 'utf8' },
      ).trim();
    const headSha = git('rev-parse', `origin/${branchOf(a)}`);
    git('merge', '-q', '--squash', headSha);
    git('commit', '-q', '-m', 'A (#1)');
    git('push', '-q', 'origin', 'main', `:${branchOf(a)}`);
    const mergeSha = git('rev-parse', 'HEAD');
    const pr = { repo: 'acme/app', number: 1, headRef: branchOf(a), headSha, mergeSha };
    w.github?.set([{ ...pr, state: 'MERGED' }]);
    writeFileSync(merged, '');

    await until('the upper PR', () => Promise.resolve(creates().length === 2));
    const upper = creates()[1] ?? [];
    expect(upper[upper.indexOf('--head') + 1]).toBe(branchOf(b));
    expect(upper[upper.indexOf('--base') + 1]).toBe('main');
    git('fetch', '-q');
    expect(git('diff', '--name-only', 'main', `origin/${branchOf(b)}`)).toBe(`${b.id}.txt`);
    expect((await w.capJson<{ items: Ask[] }>`ask list --state open`).items).toEqual([]);
  });
});
