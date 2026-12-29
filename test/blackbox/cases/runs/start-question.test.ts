// Exploratory round 204 (12/29): a new MCP server in the repository. Claude asks about it before it
// starts and keeps the answer, but of tasks started together each stood at the question: a card and
// the same answer in its own terminal for every one.
import type { Ask, Run, Task } from '@captain/protocol';
import { afterAll, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { pressKeys } from '../../keys.ts';
import { until } from '../m3/live-tree.ts';

afterAll(closeAllWorlds);

const cards = async (w: World) => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
const runs = async (w: World) => (await w.capJson<{ items: Run[] }>`run list`).items;

/** Agents that each stand at the question; one starts 15 s after the other. */
async function atTheQuestion(...titles: string[]): Promise<World> {
  const w = await world({
    agents: { worker: 'asks-first' },
  });
  for (const title of titles) {
    const { task } = await w.capJson<{ task: Task }>`task new ${title}`;
    await w.capJson`run start ${task.id}`;
  }
  await until(
    'all to stand at the question',
    async () => (await runs(w)).filter((r) => r.state === 'stuck').length === titles.length,
    60_000,
  );
  return w;
}

describe.skipIf(!realDaemonAvailable())(
  'what Claude asks before it starts',
  { timeout: 120_000 },
  () => {
    test.concurrent(
      'is one card for all agents of the repository, and one answer sets them all going',
      async () => {
        const w = await atTheQuestion('One', 'Two', 'Three');
        const [card, ...more] = await cards(w);
        expect(more.map((a) => a.body)).toEqual([]);
        expect(card?.body).toContain('New MCP server found in this project: db');

        await pressKeys(w, card?.runId ?? '', '1\r');
        await until(
          'all three to have done their work',
          async () => (await runs(w)).filter((r) => r.state === 'idle').length === 3,
          60_000,
        );
        expect((await cards(w)).map((a) => a.body)).toEqual([]);
        expect(w.agentLog().filter((e) => e.t === 'start_question')).toHaveLength(1);
      },
    );

    test.concurrent('another agent asks it when the one with the card is stopped', async () => {
      const w = await atTheQuestion('One', 'Two');
      const [first] = await cards(w);
      await w.cap`run stop ${first?.runId ?? ''} --yes`;
      await until(
        'the card of another',
        async () => {
          const [now, ...more] = await cards(w);
          return now !== undefined && more.length === 0 && now.runId !== first?.runId;
        },
        30_000,
      );
    });
  },
);
