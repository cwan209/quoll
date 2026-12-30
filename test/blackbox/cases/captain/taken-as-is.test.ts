// Real Claude, 12/30: "take it as it is" in the chat about a card whose check had not passed. Quoll
// could only mark the task done, and a minute later a second card asked what to do with its work.
import type { Ask, Task } from '@captain/protocol';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

async function until(what: string, fn: () => Promise<boolean>): Promise<void> {
  const end = Date.now() + 60_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

const asks = async (w: World, id: string) =>
  (await w.capJson<{ items: Ask[] }>`ask list --task-id ${id}`).items;
const now = async (w: World, id: string) => (await w.capJson<{ task: Task }>`task get ${id}`).task;

/** The person writes `words` about a card, and Quoll marks its task done. */
async function doneAfter(words: string) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker: 'commit-once', verifier: 'verify-partial' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_WORKER_HANDOVER: '1' },
  });
  const { task } = await w.capJson<{
    task: Task;
  }>`task new ${'Order list total'} --phase approved --brief hi --acceptance ${'1. a\n2. b'}`;
  await w.capJson`run start ${task.id}`;
  await until('the card', async () =>
    (await asks(w, task.id)).some((a) => a.kind === 'verify_fail' && a.state === 'open'),
  );
  const version = String((await now(w, task.id)).version);
  const script = join(w.home, 'order.sh');
  writeFileSync(script, `capi task set ${task.id} --intent done --expect-version ${version}\n`);
  await w.capJson`captain send ${`${words}\n> RUN sh ${script}`}`;
  await until('Quoll to do it', async () => (await now(w, task.id)).intent === 'done');
  const created = () => (w.github?.calls() ?? []).filter((a) => a[1] === 'create');
  const open = async () => (await asks(w, task.id)).filter((a) => a.state === 'open');
  return { w, task, created, open };
}

describe.skipIf(!realDaemonAvailable())('taken as it is in the chat', { timeout: 120_000 }, () => {
  test('their plain words count as the button of the card', async () => {
    const { w, task, created, open } = await doneAfter('just accept the order total as it is');
    await until('the draft PR', () => Promise.resolve(created().length === 1));
    expect(created()[0]).toEqual(expect.arrayContaining(['--draft', '--head', branchOf(task)]));
    await until('no card', async () => (await open()).length === 0);
    const { items } = await w.capJson<{
      items: { result: string; summary: string }[];
    }>`verdict list ${task.id}`;
    expect(items[0]?.result).toBe('pass');
    expect(items[0]?.summary).toMatch(/^Accepted as is by the person/);
  });

  test('with a condition in them the person is asked', async () => {
    const { created, open } = await doneAfter('accept the order total as it is once it is blue');
    await until('the card', async () =>
      (await open()).some((a) => a.body.includes('was marked done without passing verification')),
    );
    expect(created()).toEqual([]);
  });

  // Its worker had set it blocked. Quoll set it to verify and said "I check it now", nothing ever did, and the card
  // of the worker went on asking (real Claude, 12/30).
  test('what its worker left blocked is checked, and its card goes', async () => {
    const w = await world({
      agents: { captain: 'captain-exec', worker: 'blocks-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_WORKER_HANDOVER: '1' },
    });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Fees on a tablet'} --phase approved --brief hi --acceptance ${'1. a\n2. b'}`;
    await w.capJson`run start ${task.id}`;
    const open = async () => (await asks(w, task.id)).filter((a) => a.state === 'open');
    await until('the card', async () => (await open()).some((a) => a.kind === 'stuck'));
    const version = String((await now(w, task.id)).version);
    const script = join(w.home, 'order.sh');
    writeFileSync(script, `capi task set ${task.id} --intent verify --expect-version ${version}\n`);
    await w.capJson`captain send ${`I accept the fees page, close it\n> RUN sh ${script}`}`;
    await until('the check', async () => (await now(w, task.id)).intent === 'done');
    const card = (await asks(w, task.id)).find((a) => a.kind === 'stuck');
    expect(card?.closeReason).toBe('its task is being checked');
    expect(await open()).toEqual([]);
  });

  // "Please open it on a real iPad" stood there for 9 min after "I look at that later, finish it" (real Claude, 12/30).
  test('what its worker asked them is settled by it too', async () => {
    const w = await world({
      agents: { captain: 'captain-exec', worker: 'asks-and-stops', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_WORKER_HANDOVER: '1' },
    });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Buttons on a tablet'} --phase approved --brief hi --acceptance ${'1. a\n2. b'}`;
    await w.capJson`run start ${task.id}`;
    await until('the question', async () =>
      (await asks(w, task.id)).some((a) => a.kind === 'question' && a.state === 'open'),
    );
    const version = String((await now(w, task.id)).version);
    const script = join(w.home, 'order.sh');
    writeFileSync(script, `capi task set ${task.id} --intent verify --expect-version ${version}\n`);
    await w.capJson`captain send ${`I look at it later, finish it\n> RUN sh ${script}`}`;
    await until('the check', async () => (await now(w, task.id)).intent === 'done');
    const card = (await asks(w, task.id)).find((a) => a.kind === 'question');
    expect(card?.closeReason).toBe('its task is being checked');
  });
});
