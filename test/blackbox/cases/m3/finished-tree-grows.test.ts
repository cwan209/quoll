// Luke 12/23: a follow-up goes into the tree it belongs to, a finished one too. Captain adds it as
// an approved subtask; the tree must open again, run it, and be checked and done again.
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { checkInvariants } from '../../invariants.ts';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import {
  approve,
  approvedTree,
  child,
  node,
  release,
  until,
  workers,
  working,
} from './live-tree.ts';

afterEach(closeAllWorlds);

const start = () =>
  world({
    agents: { worker: 'gated-commit', leader: 'idle', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
  });

const done = (w: World, id: string) =>
  until(`${id} done`, async () => (await node(w, id)).intent === 'done', 60_000);

const checks = async (w: World, id: string) =>
  (await w.capJson<{ items: Run[] }>`run list --limit 200`).items.filter(
    (r) => r.role === 'verifier' && r.taskId === id,
  ).length;

const leaders = async (w: World) =>
  (await w.capJson<{ items: Run[] }>`run list --limit 200`).items.filter((r) => r.role === 'leader')
    .length;

/** Adds a subtask under the finished `root` and follows it until the tree is done again. */
async function grow(w: World, root: string): Promise<void> {
  const [ran, checked] = [(await workers(w, root)).length, await checks(w, root)];
  const led = await leaders(w);
  const more = await child(w, root, 'more', ['--phase', 'approved']);
  await until('the new subtask to work', () => working(w, more.id));
  expect((await node(w, root)).intent).not.toBe('done');
  release(w, more.id);
  await done(w, more.id);
  await done(w, root);
  // One worker's task needs nobody to lead it.
  expect(await leaders(w)).toBe(led);
  // Checked again as a whole; its own old work is not done over.
  expect(await checks(w, root)).toBe(checked + 1);
  expect(await workers(w, root)).toHaveLength(ran);
  expect((await checkInvariants(w)).violations).toEqual([]);
}

describe.skipIf(!realDaemonAvailable())(
  'a finished tree takes one more subtask',
  { timeout: 180_000 },
  () => {
    test('a tree with subtasks', async () => {
      const w = await start();
      const { root, kids } = await approvedTree(w, ['a']);
      await approve(w, root);
      release(w, kids['a']?.id ?? '');
      await done(w, root.id);
      await grow(w, root.id);
    });

    test('a task one worker did alone', async () => {
      const w = await start();
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${'Alone'} --phase approved --brief b --acceptance a`;
      await w.capJson`run start ${task.id}`;
      release(w, task.id);
      await done(w, task.id);
      await grow(w, task.id);
    });

    // Luke 12/31: "一个 task marked done，但是要做一个 PR walkthrough".
    test('one that changes no file costs no second look at the whole', async () => {
      const w = await world({
        agents: { worker: 'complete-task', leader: 'idle', verifier: 'verify-pass' },
        env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
      });
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${'Export'} --phase approved --brief b --acceptance a`;
      await w.capJson`run start ${task.id}`;
      await done(w, task.id);
      const checked = await checks(w, task.id);
      const look = await child(w, task.id, 'walkthrough', ['--phase', 'approved']);
      expect((await node(w, task.id)).intent).toBe('todo');
      await done(w, look.id);
      await done(w, task.id);
      expect(await checks(w, task.id)).toBe(checked);
      expect(await leaders(w)).toBe(0);
      expect((await checkInvariants(w)).violations).toEqual([]);
      // The same under a finished part: neither the part nor the whole is looked at again.
      const seen = [await checks(w, task.id), await checks(w, look.id)];
      const drawing = await child(w, look.id, 'drawing', ['--phase', 'approved']);
      expect((await node(w, look.id)).intent).toBe('todo');
      for (const id of [drawing.id, look.id, task.id]) await done(w, id);
      expect([await checks(w, task.id), await checks(w, look.id)]).toEqual(seen);
      expect(await leaders(w)).toBe(0);
      expect((await checkInvariants(w)).violations).toEqual([]);
    });

    test('a finished part with one more wish goes back to its worker, without a leader', async () => {
      const w = await start();
      const { root, kids } = await approvedTree(w, ['a', 'b']);
      const [a, b] = [kids['a']?.id ?? '', kids['b']?.id ?? ''];
      await approve(w, root);
      for (const id of [a, b]) release(w, id);
      await done(w, root.id);
      const [led, checked] = [await leaders(w), await checks(w, root.id)];
      const { version } = await node(w, a);
      await w.capJson`task set ${a} --brief ${'do it, and say who did it'} --acceptance ${'it is done, and says by whom'} --intent todo --expect-version ${version}`;
      expect((await node(w, root.id)).intent).toBe('todo');
      await done(w, a);
      await done(w, root.id);
      expect(await leaders(w)).toBe(led);
      expect(await checks(w, root.id)).toBeGreaterThan(checked);
      expect((await checkInvariants(w)).violations).toEqual([]);
    });

    test.each(['a tree', 'one task'])(
      'the one more is taken away again, and %s is done as before',
      async (kind) => {
        const w = await start();
        const alone = kind === 'one task';
        const { root, kids } = alone
          ? {
              root: (
                await w.capJson<{
                  task: Task;
                }>`task new ${'Alone'} --phase approved --brief b --acceptance a`
              ).task,
              kids: {},
            }
          : await approvedTree(w, ['a']);
        if (alone) await w.capJson`run start ${root.id}`;
        else await approve(w, root);
        const first = Object.values(kids)[0]?.id ?? root.id;
        release(w, first);
        await done(w, root.id);
        const checked = await checks(w, root.id);
        for (const away of ['archive', 'delete']) {
          const more = await child(w, root.id, 'more', ['--phase', 'approved']);
          await until('it to work', () => working(w, more.id));
          expect((await node(w, root.id)).intent).toBe('todo');
          await w.capJson`task archive ${more.id} --stop-runs --yes`;
          if (away === 'delete') await w.capJson`task delete ${more.id} --yes`;
          await done(w, root.id);
        }
        expect(await checks(w, root.id)).toBe(checked);
        expect((await checkInvariants(w)).violations).toEqual([]);
      },
    );
  },
);
