// Exploratory round 182 (12/27): what a check wrote into the worktree (a formatter, a report) was
// taken for work its worker had left uncommitted, and every subtask got a verifier for it.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { child, node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('a check that writes', { timeout: 120_000 }, () => {
  test('is not held against the worker', async () => {
    const w = await world({
      agents: { worker: 'hand-over-text', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const commands = ['echo formatted >> README.md; mkdir -p coverage; date > coverage/index.html'];
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands } }));
    const flags = ['--brief', 'go', '--acceptance', 'ok', '--json'];
    const made = await w.capArgv(['task', 'new', 'Tree', ...flags]);
    const root = (JSON.parse(made.stdout) as { data: { task: { id: string } } }).data.task.id;
    const kids = [await child(w, root, 'A'), await child(w, root, 'B')];
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('the tree is done', async () => (await node(w, root)).intent === 'done');

    const { items } = await w.capJson<{ items: Run[] }>`run list --limit 100`;
    const verified = items.filter((r) => r.role === 'verifier').map((r) => r.taskId);
    expect(verified).toEqual([root]);
    expect(kids).toHaveLength(2);
  });
});
