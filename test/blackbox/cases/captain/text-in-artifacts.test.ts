// A walkthrough's text was written into its worker's own worktree (12/31, 1 of 3 real runs), as the
// chat's brief said `Artifacts/…` without saying where. Quoll fills in the workspace.
import type { Task } from '@captain/protocol';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())(
  'where a text for the person goes',
  { timeout: 60_000 },
  () => {
    test('a new task of Quoll names the whole path, not one inside a worktree', async () => {
      const w = await world({
        agents: { captain: 'captain-exec' },
        env: { CAPTAIN_SCHEDULER: '0' },
      });
      const script = join(w.home, 'order.sh');
      writeFileSync(
        script,
        `capi task new 'Explain' --phase draft --brief 'Write Artifacts/pr/a.md' > ${w.home}/out.txt 2>&1`,
      );
      await w.capJson`captain send ${`go on\nRUN sh ${script}`}`;
      const brief = async () => {
        const { nodes } = await w.capJson<{ nodes: Task[] }>`task list`;
        const id = nodes.find((t) => t.title === 'Explain')?.id;
        return id && (await w.capJson<{ task: Task }>`task get ${id}`).task.brief;
      };
      await expect.poll(brief, { timeout: 30_000 }).toBe(`Write ${w.repo}/Artifacts/pr/a.md`);
    });
  },
);
