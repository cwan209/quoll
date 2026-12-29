// Exploratory round 203 (12/29): the repository could not be used for a while (its disk not mounted,
// its folder moved). Each task whose turn came then left a card, and none began once the repository
// was there again: the person had to try each by hand.
import { mkdirSync, renameSync, rmdirSync } from 'node:fs';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'tasks that found no repository start by themselves once it is there again',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      agents: { worker: 'gated-commit' },
      env: { CAPTAIN_SCHEDULER: '1', CAPTAIN_MAX_WORKERS: '1' },
    });
    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    const started = async () =>
      new Set((await w.capJson<{ items: Run[] }>`run list`).items.map((r) => r.taskId));
    const approved = async (title: string) => {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${title} --phase draft --brief ${'write a file'} --acceptance ${'file exists'}`;
      await w.capJson`plan approve ${task.id} --expect-version ${task.version} --yes`;
      return task.id;
    };
    const first = await approved('First');
    await until('the first to start', async () => (await started()).has(first), 30_000);
    const next = [await approved('Second'), await approved('Third')];

    renameSync(w.repo, `${w.repo}-moved`);
    mkdirSync(w.repo); // the test's own capi runs in it
    const { task } = await w.capJson<{ task: Task }>`task get ${first}`;
    await w.capJson`task set ${first} --intent cancelled --expect-version ${task.version} --yes`;
    await until('a card for each', async () => (await cards()).length === 2, 30_000);
    for (const card of await cards()) {
      expect(card.body).toContain('Once the repository can be used, Quoll starts the task');
      expect(card.body).not.toContain('only then');
    }

    rmdirSync(w.repo);
    renameSync(`${w.repo}-moved`, w.repo);
    // One worker at a time: the other one waits for its turn, without a card.
    await until(
      'one of them to start',
      async () => {
        const all = await started();
        return next.some((id) => all.has(id));
      },
      30_000,
    );
    await until('no card', async () => (await cards()).length === 0, 20_000);
  },
);
