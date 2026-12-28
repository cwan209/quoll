// Six small jobs in one message, six sessions side by side: the person was called six times (12/28).
import type { CaptainMessage, TaskNode } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

/** Three tasks that Quoll made from one message; the third is verified before it is done. */
async function three() {
  const w = await world({ agents: { captain: 'captain-exec' } });
  const make = (title: string, more: string) =>
    `capi task new ${title} --phase approved --brief b --acceptance a ${more}`;
  await w.capJson`captain send ${`RUN ${make('Slug', '--verify tests')}; ${make('Date', '--verify tests')}; ${make('Shop', '')}; ${make('Shop', '')}`}`;
  const nodes = async () => (await w.capJson<{ nodes: TaskNode[] }>`task tree`).nodes;
  await until('the tasks', async () => (await nodes()).length === 3);
  const rows = async () => (await w.capJson<{ items: CaptainMessage[] }>`captain history`).items;
  await until(
    'where they come from',
    async () => (await rows()).filter((m) => m.body.endsWith(' created')).length === 3,
  );
  const done = async (title: string) => {
    const t = (await nodes()).find((n) => n.title === title);
    await w.capJson`task set ${t?.id ?? ''} --intent done --expect-version ${String(t?.version ?? 0)}`;
  };
  const news = async () =>
    (await rows())
      .filter((m) => m.origin === 'agent' && m.kind === 'user_text')
      .map((m) => m.body)
      .filter((b) => b.includes('is now done'));
  return { w, done, news };
}

describe.skipIf(!realDaemonAvailable())(
  'the news of small tasks of one message',
  { timeout: 90_000 },
  () => {
    test('comes once, for all of them', async () => {
      const { done, news } = await three();
      await done('Slug');
      await done('Date');
      // Longer than the news takes to come.
      await new Promise((r) => setTimeout(r, 7000));
      expect(await news()).toEqual([]);
      await done('Shop');
      await until('the news of all', async () => (await news()).length === 1);
      expect((await news())[0]).toMatch(
        /"Slug"[\s\S]*"Date"[\s\S]*"Shop"[\s\S]*one single message/,
      );
    });

    test('leaves out one that was split into subtasks', async () => {
      const { w, done, news } = await three();
      const { nodes } = await w.capJson<{ nodes: TaskNode[] }>`task tree`;
      const shop = nodes.find((n) => n.title === 'Shop')?.id ?? '';
      await w.capJson`task new Part --parent ${shop} --brief b --acceptance a`;
      await done('Slug');
      await done('Date');
      await until('the news of the two', async () => (await news()).length === 1);
      expect((await news())[0]).not.toContain('Shop');
    });

    test('does not wait for one that takes far longer', async () => {
      const { w, done, news } = await three();
      await done('Slug');
      await w.clock.advance('11m');
      await until('the news', async () => (await news()).length === 1);
      expect((await news())[0]).toContain(
        'Still being worked on, you hear of it apart: "Date", "Shop"',
      );
      await done('Date');
      await done('Shop');
      await until('the rest', async () => (await news()).length === 2);
      expect((await news())[1]).not.toContain('Slug');
    });
  },
);
