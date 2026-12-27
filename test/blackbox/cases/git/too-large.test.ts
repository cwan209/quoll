// Exploratory test, 12/27: GitHub refuses a push with a file over 100 MB in any commit. That came
// out after all the checks, as a card for the person.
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

describe.skipIf(!realDaemonAvailable())('a file GitHub does not take', { timeout: 120_000 }, () => {
  test('goes back to the agent, and the PR has the work without it', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-large', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    atGithub(w);
    const { task } = await w.capJson<{
      task: Task;
    }>`task new One --phase approved --brief go --acceptance ok`;
    await w.cap`run start ${task.id}`;
    await until(
      'the PR',
      () =>
        Promise.resolve((w.github?.calls() ?? []).some((a) => a[0] === 'pr' && a[1] === 'create')),
      60_000,
    );
    const pushed = git(w, 'log', '--format=', '--name-only', `main..${branchOf(task)}`);
    expect(pushed).toBe('work.txt');
    expect((await w.capJson<{ items: unknown[] }>`ask list --state open`).items).toEqual([]);
  });
});
