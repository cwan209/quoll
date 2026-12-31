// Exploratory 275 (12/31): a computer sets its clock back now and then, after sleep for one. What
// happened after that counted as older than what was before it: a worker never heard that its task
// had changed, and a cancelled tree went on. Also found there: an agent whose session was gone after
// a restart got its task as it was at the restart, and nobody told it what changed since. Rust only.
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())(
  'a brief changed right after a restart',
  { timeout: 90_000 },
  () => {
    test.each([
      ['by a clock set back ten minutes', '10m', false],
      ['by a new agent, the session of the old one gone', '1ms', true],
    ])('is heard: %s', async (_, ahead, gone) => {
      const w = await world({
        agents: { captain: 'idle', worker: 'answer' },
        env: { CAPTAIN_TEST_COMMENT_BATCH_MS: '2000', CAPTAIN_SCHEDULER: '0' },
      });
      // The daemon that starts below knows nothing of this step: its clock is that much behind.
      await w.clock.advance(ahead);
      const create = async (title: string): Promise<Task> =>
        (
          await w.capJson<{
            task: Task;
          }>`task new ${title} --phase approved --brief ${'say hi'} --acceptance ${'file exists'}`
        ).task;
      const task = await create('One');
      const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
      const inputs = (): string[] =>
        w
          .agentLog()
          .filter((e) => e.t === 'input')
          .map((e) => String(e['text']));
      await expect.poll(() => inputs().length, { timeout: 30_000 }).toBeGreaterThan(0);
      await w.capJson`wait --any ${run.id}:idle --timeout 30s`;

      await w.daemon.stop();
      if (gone) w.forgetSession(run.sessionRef ?? '');
      await w.daemon.start();
      const { version } = (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
      await w.capJson`task set ${task.id} --brief ${'say bye'} --expect-version ${String(version)}`;
      const told = (): string[] => inputs().filter((t) => t.includes('changed while you were'));
      await expect.poll(told, { timeout: 30_000 }).toHaveLength(1);
      expect((await create('Two')).createdAt > task.createdAt).toBe(true);
    });
  },
);
