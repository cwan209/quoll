// Exploratory test 12/30: an agent asked the person something, and its conversation was gone when
// Quoll came back. The new agent asked again, and an answer to the first card reached nobody.
import { rmSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const asks = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.reverse();
const heard = (w: World) =>
  w
    .agentLog()
    .filter((e) => e.t === 'input')
    .map((e) => String(e['text']));

async function asked() {
  const w = await world({ agents: { worker: 'asks-and-stops' } });
  const { task } = await w.capJson<{ task: Task }>`task new ${'Name it'} --phase approved`;
  const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
  await until('its question', async () => (await asks(w)).length === 1);
  await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
  const [question] = await asks(w);
  if (!question) throw new Error('no question');
  return { w, task, question };
}

/** Restarts Quoll with the conversations deleted; the run of the new agent. */
async function restarted(w: World, task: Task): Promise<Run> {
  await w.daemon.stop();
  rmSync(join(w.env['HOME'] ?? '', '.claude', 'projects'), { recursive: true });
  await w.daemon.start();
  await until('the new agent', () =>
    Promise.resolve(heard(w).some((t) => t.includes('asked before'))),
  );
  const { items } = await w.capJson<{ items: Run[] }>`run list --task-id ${task.id}`;
  const up = items.find((r) => ['starting', 'working', 'idle'].includes(r.state));
  if (!up) throw new Error(`no new agent: ${JSON.stringify(items)}`);
  return up;
}

describe.skipIf(!realDaemonAvailable())(
  'a question of an agent whose conversation is gone',
  { timeout: 90_000 },
  () => {
    test('the new agent knows that it is open, and gets the answer', async () => {
      const { w, task, question } = await asked();
      const fresh = await restarted(w, task);
      const brief = heard(w).at(-1);
      expect(brief).toContain('- Which file name?\n  Not answered yet');
      await until('the question to be its own', async () =>
        (await asks(w)).some((a) => a.id === question.id && a.runId === fresh.id),
      );
      await w.capJson`ask answer ${question.id} --text ${'name.txt'}`;
      await until('the answer to arrive', () =>
        Promise.resolve(
          heard(w).some((t) => t.includes('Answer to your question') && t.includes('name.txt')),
        ),
      );

      // The card about the lost conversation goes with the agent it is about.
      const about = async () => (await asks(w)).filter((a) => a.body.includes('could not resume'));
      expect(await about()).toHaveLength(1);
      await w.capJson`run stop ${fresh.id} --yes`;
      await until('the card to go', async () => (await about()).length === 0);
    });

    test('the new agent knows what was answered', async () => {
      const { w, task, question } = await asked();
      await w.capJson`ask answer ${question.id} --text ${'name.txt'}`;
      await until('the answer to arrive', () =>
        Promise.resolve(heard(w).some((t) => t.includes('Answer to your question'))),
      );
      await restarted(w, task);
      expect(heard(w).at(-1)).toContain('- Which file name?\n  Answer from the person: name.txt');
    });
  },
);
