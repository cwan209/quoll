// Exploratory round 204 (12/29): the GitHub token could push but not open PRs, and every finished
// task raised a card of its own and wanted its own "Try again".
import { execFileSync } from 'node:child_process';
import { renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'one card for all finished tasks, and one click sends them all',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
    const denied = join(w.home, 'token-without-the-right');
    writeFileSync(denied, '');
    const gh = join(bin, 'gh');
    renameSync(gh, `${gh}.real`);
    const why =
      'pull request create failed: GraphQL: Resource not accessible by personal access token (createPullRequest)';
    const fake = `#!/bin/sh
[ -e "${denied}" ] && [ "$1 $2" = "pr create" ] && { echo '${why}' >&2; exit 1; }
exec "${gh}.real" "$@"
`;
    writeFileSync(gh, fake, { mode: 0o755 });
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

    const ids: string[] = [];
    for (const title of ['One', 'Two', 'Three']) {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${title} --phase approved --brief go --acceptance ok`;
      ids.push(task.id);
      await w.capJson`run start ${task.id}`;
    }
    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    const waits = async (id: string) =>
      (await cards()).some((a) => a.taskId === id) ||
      (await w.cap`task history ${id}`).stdout.includes('may not deliver here');
    await until(
      'all three to wait for the right',
      async () => (await Promise.all(ids.map(waits))).every(Boolean),
      60_000,
    );
    const [card, ...more] = await cards();
    expect(more).toEqual([]);
    expect(card?.body).toContain('Resource not accessible');

    rmSync(denied);
    await w.cap`ask answer ${card?.id ?? ''} --text ${'Try again'}`;
    const creates = () =>
      (w.github?.calls() ?? []).filter((a) => a[0] === 'pr' && a[1] === 'create').length;
    await until('three PRs', () => Promise.resolve(creates() === 3), 60_000);
    await until('no card', async () => (await cards()).length === 0, 30_000);
  },
);
