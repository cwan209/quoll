// Exploratory round 240 (12/29): a bad line, or a firewall, let git connect to GitHub and then cut it
// off. That was not taken for the network: no new try, and a card for every finished task.
import { execFileSync } from 'node:child_process';
import { rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'a push that is cut off on the way is tried again without a card',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
    const cut = join(w.home, 'cut-off');
    writeFileSync(cut, '');
    const ssh = `#!/bin/sh
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*)
    [ -e "${cut}" ] && { echo 'Connection closed by 140.82.112.3 port 22' >&2; exit 255; }
    exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
    writeFileSync(join(bin, 'ssh'), ssh, { mode: 0o755 });
    const url = 'git@github.com:acme/app.git';
    execFileSync('git', ['-C', w.repo, 'remote', 'set-url', 'origin', url]);

    const ids: string[] = [];
    for (const title of ['One', 'Two']) {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${title} --phase approved --brief go --acceptance ok`;
      ids.push(task.id);
      await w.capJson`run start ${task.id}`;
    }
    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    const waits = async (id: string) =>
      (await cards()).some((a) => a.taskId === id) ||
      (await w.cap`task history ${id}`).stdout.includes('the network was away');
    await until(
      'both to be tried',
      async () => (await Promise.all(ids.map(waits))).every(Boolean),
      60_000,
    );
    expect((await cards()).map((c) => c.body)).toEqual([]);

    rmSync(cut);
    const creates = () =>
      (w.github?.calls() ?? []).filter((a) => a[0] === 'pr' && a[1] === 'create').length;
    await until('both PRs', () => Promise.resolve(creates() === 2), 60_000);
    expect(await cards()).toEqual([]);
  },
);
