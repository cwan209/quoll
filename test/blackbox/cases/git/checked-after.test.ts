// A verifier held up six small fixes for two to five minutes and found nothing (12/28). It comes after
// them now, and what it finds is mended without the person.
import { execFileSync } from 'node:child_process';
import type { Ask, CaptainMessage, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

async function small(worker: string, github: boolean) {
  const w = await world({
    ...(github ? { github: { viewer: 'luke' } } : {}),
    agents: { captain: 'captain', worker, verifier: 'verify-no-broken' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });
  await w.capJson`captain send ${'hello'}`;
  const { task } = await w.capJson<{
    task: Task;
  }>`task new ${'Slug'} --phase approved --brief b --acceptance ok --verify tests`;
  await w.capJson`run start ${task.id}`;
  const notes = async () =>
    (await w.capJson<{ items: { text: string }[] }>`task history ${task.id}`).items.map(
      (i) => i.text,
    );
  const count = async (what: string) => (await notes()).filter((t) => t.includes(what)).length;
  const verifiers = async () =>
    (await w.capJson<{ items: Run[] }>`run list --task-id ${task.id}`).items.filter(
      (r) => r.role === 'verifier',
    ).length;
  const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
  const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
  const heard = async (what: string) =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history`).items.filter(
      (m) => m.origin === 'agent' && m.kind === 'user_text' && m.body.includes(what),
    ).length;
  const files = (branch: string) =>
    execFileSync('git', ['-C', w.remote, 'ls-tree', '--name-only', branch], {
      encoding: 'utf8',
    }).split('\n');
  return { w, task, count, verifiers, intent, cards, heard, files };
}

describe.skipIf(!realDaemonAvailable())(
  'a small task done on its tests',
  { timeout: 120_000 },
  () => {
    test('is on main before a verifier looks, and one that finds nothing is no news', async () => {
      const { w, count, verifiers, intent, cards, heard } = await small('small-job', false);
      await until('it to land', async () => (await count('No PR host: merged')) === 1);
      expect(await verifiers()).toBe(0);
      await w.clock.advance('61s');
      await until('the check', async () => (await count('task.verdict_recorded')) === 2);
      expect(await verifiers()).toBe(1);
      await w.clock.advance('5m');
      await new Promise((r) => setTimeout(r, 6000));
      expect(await intent()).toBe('done');
      expect(await heard('is now done')).toBe(1);
      expect(await cards()).toEqual([]);
    });

    test('what it finds is mended on main, without a card', async () => {
      const { w, count, verifiers, intent, cards, heard } = await small('small-with-fault', false);
      const onMain = () =>
        execFileSync('git', ['-C', w.repo, 'ls-tree', '--name-only', 'main'], {
          encoding: 'utf8',
        }).split('\n');
      await until('it to land', async () => (await count('No PR host: merged')) === 1);
      expect(onMain()).toContain('broken');
      await w.clock.advance('61s');
      await until('Quoll to hear it', async () => (await heard('Say nothing now')) === 1);
      await until('the repair to land', async () => (await count('No PR host: merged')) === 2);
      expect(onMain()).not.toContain('broken');
      // The repair was checked before it landed, and not once more after.
      expect(await verifiers()).toBe(2);
      await w.clock.advance('61s');
      await new Promise((r) => setTimeout(r, 6000));
      expect(await verifiers()).toBe(2);
      expect(await intent()).toBe('done');
      expect(await cards()).toEqual([]);
    });

    test('an open PR is mended where it is', async () => {
      const { w, task, count, cards, heard, files } = await small('small-with-fault', true);
      await until('the PR', async () => (await count('opened by Quoll')) > 0);
      expect(files(branchOf(task))).toContain('broken');
      await w.clock.advance('61s');
      await until('Quoll to hear it', async () => (await heard('not to merge this one')) === 1);
      await until('the PR to be mended', () =>
        Promise.resolve(!files(branchOf(task)).includes('broken')),
      );
      expect(await cards()).toEqual([]);
    });
  },
);
