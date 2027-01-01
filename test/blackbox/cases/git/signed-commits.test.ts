// Exploratory test, 1/1: a repository that takes only signed commits. The agents' were signed, as
// the person's git says; the merges between them were not, so nothing made of subtasks went out.
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

/** What GitHub's rule "require signed commits" does, for each commit that is new there. */
const RULE = `#!/bin/bash
while read -r _ new _; do
  for c in $(git rev-list "$new" --not --all); do
    git cat-file commit "$c" | grep -q '^gpgsig' || { echo "not signed: $(git log -1 --format=%s "$c")"; exit 1; }
  done
done
`;

test.skipIf(!realDaemonAvailable())(
  'work made of subtasks reaches a repository that takes only signed commits',
  { timeout: 90_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-more', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const key = join(w.home, 'sign-key');
    execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', key]);
    for (const [name, value] of [
      ['gpg.format', 'ssh'],
      ['user.signingkey', key],
      ['commit.gpgsign', 'true'],
    ] as const)
      execFileSync('git', ['config', name, value], { cwd: w.repo });
    const hooks = join(w.remote, 'hooks');
    mkdirSync(hooks, { recursive: true });
    writeFileSync(join(hooks, 'pre-receive'), RULE);
    chmodSync(join(hooks, 'pre-receive'), 0o755);

    const { task } = await w.capJson<{
      task: Task;
    }>`task new Whole --phase approved --brief go --acceptance ok`;
    const parts: string[] = [];
    for (const name of ['Left', 'Right']) {
      const made = await w.capJson<{
        task: Task;
      }>`task new ${name} --parent ${task.id} --phase approved --brief go --acceptance ok`;
      parts.push(made.task.id);
    }
    await w.cap`run start ${parts[0] ?? ''}`;
    await until('the pull request', () =>
      Promise.resolve(w.github?.calls().some((c) => c[0] === 'pr' && c[1] === 'create') ?? false),
    );
    const sent = execFileSync('git', ['log', '--all', '--merges', '--format=%s'], {
      cwd: w.remote,
      encoding: 'utf8',
    });
    expect(sent).toContain('Merge branch');
  },
);
