// Luke 12/29: he typed once into a worker's terminal and left it. Its check then failed one point,
// and what the check said waited for a hand-back that never came: the worker sat idle for 13 hours,
// with no card.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { ptyCapi } from '../../pty.ts';
import { sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const SAID = 'README not updated';

const inputs = (w: World, text: string): number =>
  w.agentLog().filter((e) => e.t === 'input' && String(e['text']).includes(text)).length;
const get = async (w: World, id: string) => (await w.capJson<{ run: Run }>`run get ${id}`).run;

/** A worker the person took over while its task is checked; `verdict` lets the check fail it. */
async function taken(quiet: string): Promise<{ w: World; id: string; verdict: () => void }> {
  const w = await world({
    agents: { worker: 'complete-then-menu', verifier: 'verify-gated-partial' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_HAND_BACK_SECONDS: quiet },
  });
  const { task } = await w.capJson<{
    task: Task;
  }>`task new ${'Notes'} --phase approved --brief ${'b'} --acceptance ${'1. a 2. b'}`;
  const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
  const checked = async () =>
    (await w.capJson<{ items: Run[] }>`run list --limit 200`).items.some(
      (r) => r.role === 'verifier' && r.state === 'working',
    );
  await until('the check', checked, 60_000);
  await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
  await w.capJson`run takeover ${run.id} --on`;
  const verdict = () => {
    const gates = join(dirname(w.home), 'gates');
    mkdirSync(gates, { recursive: true });
    writeFileSync(join(gates, `verify-${task.id}`), '');
  };
  return { w, id: run.id, verdict };
}

describe.skipIf(!realDaemonAvailable())('a run the person typed into', { timeout: 120_000 }, () => {
  test('goes back to Quoll once they stop, and hears what its check said', async () => {
    const { w, id, verdict } = await taken('3');
    verdict();
    await until('the feedback', () => Promise.resolve(inputs(w, SAID) === 1), 30_000);
    expect((await get(w, id)).takenOver).toBe(false);
  });

  test('a menu left open keeps it theirs, and a card says what waits', async () => {
    const { w, id, verdict } = await taken('1');
    const term = ptyCapi(w, ['run', 'attach', id], { cols: 100, rows: 30 });
    await term.waitFor('Handed over.');
    term.write('open menu\r');
    await term.waitFor('Select model');
    verdict();
    const cards = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.filter(
        (a) => a.reason === 'not_delivered' && a.body.includes('Verification of'),
      );
    await until('a card', async () => (await cards()).length === 1);
    expect(inputs(w, SAID)).toBe(0);
    expect((await get(w, id)).takenOver).toBe(true);
    // The menu closes: the message goes, and so does the card.
    await until('the feedback', () => Promise.resolve(inputs(w, SAID) === 1), 30_000);
    await until('no card', async () => (await cards()).length === 0);

    // The terminal is still open: the next key takes it over again.
    await until('it to rest', async () => (await get(w, id)).state === 'idle');
    expect((await get(w, id)).takenOver).toBe(false);
    term.write('one more\r');
    await until('the words', () => Promise.resolve(inputs(w, 'one more') === 1));
    term.write('\x1d');
    await term.exited;
  });

  // The watch on taken-over runs looked between the two halves of a takeover and undid the first.
  test('is theirs as soon as they take it, whenever Quoll looks', async () => {
    const w = await world({
      agents: { worker: 'busy-long' },
      env: { CAPTAIN_HAND_BACK_SECONDS: '0.01' },
    });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Notes'} --brief ${'b'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    await w.capJson`wait --any ${run.id}:working --timeout 60s`;
    const theirs: boolean[] = [];
    for (let i = 0; i < 40; i++) {
      const on = await w.capJson<{ run: Run }>`run takeover ${run.id} --on`;
      theirs.push(on.run.takenOver);
      await w.capJson`run takeover ${run.id} --no-on`;
    }
    expect(theirs).toEqual(theirs.map(() => true));
  });

  test('what Quoll sends does not wait for the quiet', async () => {
    const w = await world({
      agents: { captain: 'captain-exec', worker: 'answers-each' },
      env: { CAPTAIN_HAND_BACK_SECONDS: '600' },
    });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Notes'} --brief ${'b'}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
    await w.capJson`wait --any ${run.id}:idle --timeout 60s`;
    await w.capJson`run takeover ${run.id} --on`;
    await w.capJson`captain send ${`RUN capi run send ${run.id} --text 'too early'`}`;
    await sleep(3000);
    expect(inputs(w, 'too early')).toBe(1); // Quoll's own order only.
    await sleep(9000);
    await w.capJson`captain send ${`RUN capi run send ${run.id} --text 'go on now'`}`;
    await until('both words', () =>
      Promise.resolve(inputs(w, 'too early') === 2 && inputs(w, 'go on now') === 2),
    );
    expect((await get(w, run.id)).takenOver).toBe(false);
  });
});
