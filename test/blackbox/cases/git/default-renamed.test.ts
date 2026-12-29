// GitHub lets the default branch be renamed. Until the person does the same here, `git fetch` of the
// old name failed as if offline: tasks started from the old code, and GitHub refused their PRs (12/29).
import { execFileSync, spawnSync } from 'node:child_process';
import { renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';

import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { release, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('main renamed on GitHub', { timeout: 120_000 }, () => {
  test('work under way and new work go to the new name', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'gated-commit', verifier: 'verify-pass' },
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
    const git = (at: string, ...args: string[]): string => {
      const me = ['-c', 'user.name=me', '-c', 'user.email=me@example.com'];
      return execFileSync('git', ['-C', at, ...me, ...args], { encoding: 'utf8' }).trim();
    };
    git(w.repo, 'remote', 'set-url', 'origin', 'git@github.com:acme/app.git');
    const gh = join(bin, 'gh');
    renameSync(gh, `${gh}.real`);
    const script = `#!/bin/sh
case "$*" in
  "pr create "*"--base main "*)
    echo 'pull request create failed: GraphQL: Base ref must be a branch (createPullRequest)' >&2
    exit 1 ;;
esac
exec "${gh}.real" "$@"
`;
    const start = async (title: string): Promise<Task> => {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${title} --phase approved --brief go --acceptance ok`;
      await w.capJson`run start ${task.id}`;
      const log = ['-C', join(w.home, 'worktrees', task.id), 'log', '-1', '--format=%s'];
      await until(`${title} commits`, () =>
        Promise.resolve(spawnSync('git', log, { encoding: 'utf8' }).stdout.startsWith('work on')),
      );
      return task;
    };
    const opened = async (t: Task): Promise<string | undefined> => {
      release(w, t.id);
      const mine = () =>
        w.github
          ?.calls()
          .findLast((c) => c[1] === 'create' && c.includes(branchOf(t)) && !c.includes('main'));
      await until(`the PR of ${t.title}`, () => Promise.resolve(mine() !== undefined));
      return mine()?.[(mine()?.indexOf('--base') ?? -2) + 1];
    };

    const underWay = await start('Under way');
    git(w.remote, 'symbolic-ref', 'HEAD', 'refs/heads/trunk');
    git(w.remote, 'branch', '-m', 'main', 'trunk');
    writeFileSync(gh, script, { mode: 0o755 });
    const other = join(dirname(w.home), 'other');
    execFileSync('git', ['clone', '-q', w.remote, other]);
    git(other, 'commit', '-q', '--allow-empty', '-m', 'newer');
    git(other, 'push', '-q', 'origin', 'HEAD:trunk');

    const later = await start('Later');
    expect(git(w.repo, 'log', '--format=%s', branchOf(later))).toContain('newer');
    expect(await opened(underWay)).toBe('trunk');
    expect(await opened(later)).toBe('trunk');
    const { items } = await w.capJson<{ items: Ask[] }>`ask list --state open`;
    expect(items).toEqual([]);
    expect(git(w.repo, 'symbolic-ref', '--short', 'HEAD')).toBe('main');
  });
});
