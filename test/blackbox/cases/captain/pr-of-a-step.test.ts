// The task of Luke's photo (12/31): a step split the work into two PRs, opened one, and he pushed the
// other. A walkthrough, a drawing, a restack and conflicts of them stood beside the steps of the
// plan. Quoll knows which step they came out of.
import type { CaptainMessage, Run, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

/** Quoll runs `command` in a turn of its own. */
async function quoll(w: World, said: string, command: string): Promise<void> {
  const ended = async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.filter(
      (m) => m.body === 'ran it',
    ).length;
  const before = await ended();
  const script = join(w.home, 'order.sh');
  writeFileSync(script, `${command}\n`);
  await w.capJson`captain send ${`${said}\nRUN sh ${script}`}`;
  await expect.poll(ended, { timeout: 30_000 }).toBeGreaterThan(before);
}

describe.skipIf(!realDaemonAvailable())('work on a PR of one step', { timeout: 120_000 }, () => {
  test('goes under that step, also for a PR the person opened of a branch it made', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'idle' },
      env: { CAPTAIN_SCHEDULER: '0' },
    });
    await w.capJson`source add gh-mine --kind github-pr`;
    const make = async (title: string, under?: Task) =>
      (under
        ? await w.capJson<{
            task: Task;
          }>`task new ${title} --phase approved --parent ${under.id}`
        : await w.capJson<{ task: Task }>`task new ${title} --phase approved`
      ).task;
    const root = await make('Refactor store');
    await make('Decompose', root);
    const split = await make('Split into two PRs', root);
    await w.capJson`run start ${split.id}`;
    const { items } = await w.capJson<{ items: Run[] }>`run list --limit 200`;
    const path = items.find((r) => r.taskId === split.id)?.cwd;
    const git = (...args: string[]) =>
      execFileSync('git', args, { cwd: path, encoding: 'utf8' }).trim();
    git('branch', 'store-fetchers');
    const headSha = git('rev-parse', 'HEAD');
    const pr = (number: number, headRef: string) => ({
      repo: 'acme/app',
      number,
      headRef,
      headSha,
    });
    w.github?.set([pr(9811, 'store-fetchers'), pr(9812, branchOf(split))]);
    await w.capJson`source poll gh-mine`;
    const { task } = await w.capJson<{ task: Task }>`task get ${split.id}`;
    await w.capJson`task set ${split.id} --intent done --expect-version ${String(task.version)}`;

    const under = async (title: string) => {
      const { nodes } = await w.capJson<{ nodes: Task[] }>`task tree ${root.id}`;
      return nodes.find((t) => t.title === title)?.parentId;
    };
    for (const title of ['Restack #9812', 'Video walkthrough of 9811', 'Draw 9811 three ways']) {
      await quoll(w, 'go on', `capi task new '${title}' --parent ${root.id} --phase approved`);
      expect(await under(title), title).toBe(split.id);
    }
    // A new tree of that name is refused, and names the one it belongs to.
    const said = join(w.home, 'said.txt');
    await quoll(
      w,
      '讲讲 9811',
      `capi task new 'Explain 9811' --phase approved > ${said} 2>&1 || true`,
    );
    expect(readFileSync(said, 'utf8')).toContain('named: its PR #9811');
    await quoll(w, 'go on', `capi task new 'Rename flags' --parent ${root.id} --phase approved`);
    expect(await under('Rename flags')).toBe(root.id);
  });
});
