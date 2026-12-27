// Exploratory test, 12/27: a secret a subtask committed came out only when GitHub refused the whole
// tree, whose merged commits no agent can write anew.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const git = (w: World, ...args: string[]) =>
  execFileSync('git', ['-C', w.repo, ...args], { encoding: 'utf8' }).trim();

/** Origin is at GitHub as far as git can tell. */
function atGithub(w: World): void {
  const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
  const script = `#!/bin/sh
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*) exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
  writeFileSync(join(bin, 'ssh'), script, { mode: 0o755 });
  git(w, 'remote', 'set-url', 'origin', 'git@github.com:acme/app.git');
}

describe.skipIf(!realDaemonAvailable())('a token in a subtask', { timeout: 120_000 }, () => {
  test('goes back to its agent before it is merged into the tree', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-token', leader: 'says-lead', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    atGithub(w);
    const { task: top } = await w.capJson<{
      task: Task;
    }>`task new Site --brief go --acceptance ok`;
    const { task: sub } = await w.capJson<{
      task: Task;
    }>`task new Form --parent ${top.id} --brief go --acceptance ok`;
    await w.cap`plan approve ${top.id}`;
    await until(
      'the PR',
      () =>
        Promise.resolve((w.github?.calls() ?? []).some((a) => a[0] === 'pr' && a[1] === 'create')),
      90_000,
    );
    const { items } = await w.capJson<{ items: { summary: string }[] }>`verdict list ${sub.id}`;
    expect(items.some((v) => v.summary.includes('an npm token in work.txt'))).toBe(true);
    const pushed = git(w, 'log', '-p', '--format=%s', `main..${branchOf(top)}`);
    expect(pushed).toContain('read from NPM_TOKEN');
    expect(pushed).not.toContain('npm_');
    expect((await w.capJson<{ items: unknown[] }>`ask list --state open`).items).toEqual([]);
  });
});
