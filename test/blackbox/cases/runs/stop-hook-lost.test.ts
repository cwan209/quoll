// Luke, 12/29: with too many files open on the computer Claude could not start its hooks. The run
// read as working after its turn, and 15 min later a card sent the person to look at it.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

async function until(what: string, fn: () => Promise<boolean>, ms = 30_000): Promise<void> {
  const end = Date.now() + ms;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

describe.skipIf(!realDaemonAvailable())('a lost Stop hook', { timeout: 60_000 }, () => {
  test('the turn ends all the same, and the worker is told to hand over', async () => {
    const w = await world({
      agents: { worker: 'stop-hook-lost' },
      env: {
        CAPTAIN_WORKER_HANDOVER: '1',
        CAPTAIN_LOST_STOP_SECONDS: '1',
        CAPTAIN_UNHEARD_SECONDS: '0.5',
      },
    });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Notes'} --brief ${'b'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    const now = async () => (await w.capJson<{ run: Run }>`run get ${run.id}`).run;

    await until('the end of the turn', async () => (await now()).lastSignal === 'log:turn');
    expect(w.agentLog().some((e) => e.t === 'hook' && e['event'] === 'Stop')).toBe(false);
    const reminders = () =>
      w.agentLog().filter((e) => e.t === 'input' && String(e['text']).includes('is still todo'));
    await until('the reminder', () => Promise.resolve(reminders().length > 0));
    // It can run no command as long as that lasts: once more, later, and no card for the person.
    await until('the next reminder', () => Promise.resolve(reminders().length > 1));
    const { items } = await w.capJson<{ items: { body: string }[] }>`ask list --state open`;
    expect(items).toEqual([]);

    // What held the open files is kept: names of programs and numbers, nothing about the work.
    const file = join(w.home, 'logs', 'open-files.json');
    await until('the count of open files', () => Promise.resolve(existsSync(file)));
    const count = JSON.parse(readFileSync(file, 'utf8')) as Record<string, unknown>;
    expect(count).toMatchObject({ why: "an agent's hook did not run" });
    expect(count['daemon']).toBeGreaterThan(0);
    expect(count['startedByDaemon']).toBeGreaterThan(0);
    expect(count['programs']).not.toEqual([]);
  });

  // It has no terminal whose status could tell: its check stood still until the reaper came.
  test('a check whose verifier ended unheard goes on with a new one', async () => {
    const w = await world({
      agents: { verifier: 'verify-stop-lost' },
      env: { CAPTAIN_LOST_STOP_SECONDS: '1' },
    });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Notes'} --brief ${'b'} --acceptance ${'written'}`;
    await w.capJson`task set ${task.id} --intent verify --expect-version ${task.version}`;
    await w.capJson`task verify ${task.id}`;
    const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
    await until('the task to be done', async () => (await intent()) === 'done');
    const verifiers = (await w.capJson<{ items: Run[] }>`run list`).items.filter(
      (r) => r.role === 'verifier',
    );
    expect(verifiers).toHaveLength(2);
    // A new one, not the same asked for its verdict: that one still could run no command.
    expect(new Set(verifiers.map((r) => r.sessionRef)).size).toBe(2);
  });

  // Exploratory test, 12/31: a card said it had not started, and what the person wrote waited.
  test('an agent that waits after a restart hears the person, though no hook said it is up', async () => {
    const w = await world({ agents: { worker: 'session-start-hook-lost' } });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Notes'} --brief ${'b'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
    await w.daemon.stop();
    await w.daemon.start();
    const resumed = async () =>
      (await w.capJson<{ items: Run[] }>`run list`).items.find((r) => r.resumedFrom === run.id);
    await until('the worker again', async () => (await resumed())?.state === 'starting');
    const next = (await resumed())?.id ?? '';
    await w.capJson`run send ${next} --text ${'Call it notes.md'}`;
    await until('the words', () =>
      Promise.resolve(
        w.agentLog().some((e) => e.t === 'input' && String(e['text']).includes('Call it notes.md')),
      ),
    );
  });
});
