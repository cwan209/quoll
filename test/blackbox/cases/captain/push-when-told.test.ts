// Luke 12/28: told "I meant you can still push", Quoll was refused `capi task pr` and handed the
// command back. It pushes a finished task itself now, on the person's words and not without them.
import type { CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

async function until(what: string, fn: () => Promise<boolean>): Promise<void> {
  const end = Date.now() + 30_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

const rows = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

/** The person writes `text`, and Quoll runs `command`, which stands in a file: not in their words. */
async function say(w: World, text: string, command: string): Promise<void> {
  const before = (await rows(w)).filter((m) => m.body === 'ran it').length;
  const script = join(w.home, 'order.sh');
  writeFileSync(script, `${command}\n`);
  await w.capJson`captain send ${`${text}\nRUN sh ${script}`}`;
  await until('the end of that turn', async () => {
    return (await rows(w)).filter((m) => m.body === 'ran it').length > before;
  });
}

describe.skipIf(!realDaemonAvailable())('push when told to', { timeout: 120_000 }, () => {
  test('Quoll pushes a finished task on their words, never without them', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'commit-once' },
      env: { CAPTAIN_AUTO_VERIFY: '0', CAPTAIN_AUTO_PR: '1' },
    });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Connection stalls'} --phase approved --brief hi --acceptance ok`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await w.capJson`run start ${task.id}`;
    await until('the work', async () => (await now()).intent === 'verify');
    const version = String((await now()).version);
    await w.capJson`task set ${task.id} --intent done --expect-version ${version}`;
    const created = () => (w.github?.calls() ?? []).filter((a) => a[1] === 'create');
    const heads = () =>
      execFileSync('git', ['ls-remote', '--heads', w.remote], { encoding: 'utf8' });

    await say(w, "don't push that yet", `capi task pr ${task.id} --words 'push that'`);
    await say(w, 'looks good', `capi task pr ${task.id} --words 'you can push'`);
    expect(created()).toEqual([]);
    expect(heads()).not.toContain(branchOf(task));

    const words = 'I meant you can still push';
    await say(w, words, `capi task pr ${task.id} --words '${words}'`);
    expect(created()).toHaveLength(1);
    expect(created()[0]).toEqual(expect.arrayContaining(['--draft', '--head', branchOf(task)]));
    expect(heads()).toContain(branchOf(task));
    const past = await w.capJson<{ items: { text: string }[] }>`task history ${task.id}`;
    expect(past.items.some((i) => i.text.includes('opened as the person asked, draft'))).toBe(true);
    // The card that offered the same has nothing left to ask.
    await until('the card to close', async () => {
      const open = await w.capJson<{ items: unknown[] }>`ask list --state open`;
      return open.items.length === 0;
    });
  });
});
