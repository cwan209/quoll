// The person had pushed one of a task's two PRs themselves. Told that it belongs to the task, Quoll
// answered that it had no way to put it there (Luke, 12/31).
import type { CaptainMessage, ResultOf, Run, Task } from '@captain/protocol';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const url = (n: number) => `https://github.com/acme/app/pull/${String(n)}`;
const prs = async (w: World, id: string) =>
  (await w.capJson<ResultOf<'task.prs'>>`task prs ${id}`).items;

/** Quoll runs `command` in a turn of its own. */
async function quoll(w: World, command: string): Promise<void> {
  const ended = async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.filter(
      (m) => m.body === 'ran it',
    ).length;
  const before = await ended();
  const script = join(w.home, 'order.sh');
  writeFileSync(script, `${command}\n`);
  await w.capJson`captain send ${`it should be there too\nRUN sh ${script}`}`;
  await expect.poll(ended, { timeout: 30_000 }).toBeGreaterThan(before);
}

describe.skipIf(!realDaemonAvailable())('a PR put on a task', { timeout: 120_000 }, () => {
  test('Quoll puts the PR they pushed on the task, follows it, and takes it off again', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'idle' },
    });
    await w.capJson`source add gh-mine --kind github-pr`;
    await w.capJson`source poll gh-mine`;
    const { task } = await w.capJson<{ task: Task }>`task new ${'Login page'}`;
    await w.capJson<{ run: Run }>`run start ${task.id}`;
    const own = { repo: 'acme/app', number: 9812, headRef: branchOf(task) };
    // Another login's: "my open PRs" never has it, so only its place on the task makes it followed.
    const theirs = {
      repo: 'acme/app',
      number: 9811,
      headRef: 'login-api',
      title: 'Login API',
      author: 'luke-work',
    };
    w.github?.set([own, theirs]);
    await w.capJson`source poll gh-mine`;
    const urls = async () => (await prs(w, task.id)).map((p) => p.url).sort();
    await expect.poll(urls).toEqual([url(9812)]);

    // A number GitHub does not know puts nothing there.
    await quoll(w, `capi task attach-pr ${task.id} 9899`);
    expect(await urls()).toEqual([url(9812)]);

    await quoll(w, `capi task attach-pr ${task.id} '#9811'`);
    expect(await urls()).toEqual([url(9811), url(9812)]);
    const pr = async () => (await prs(w, task.id)).find((p) => p.url === url(9811));
    await w.capJson`source poll gh-mine`;
    await expect.poll(pr).toMatchObject({ title: 'Login API', status: { state: 'OPEN' } });
    const again = await w.capJson<
      ResultOf<'task.attachPr'>
    >`task attach-pr ${task.id} ${url(9811)}`;
    expect(again.changed).toBe(false);

    // Its merge says nothing of the task's own work.
    const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
    const before = await intent();
    w.github?.set([own, { ...theirs, state: 'MERGED' }]);
    await w.capJson`source poll gh-mine`;
    await expect.poll(async () => (await pr())?.status?.state).toBe('MERGED');
    expect(await intent()).toBe(before);

    // The one with the task's work stays; the other goes, for good.
    await quoll(w, `capi task attach-pr ${task.id} 9812 --off`);
    expect(await urls()).toEqual([url(9811), url(9812)]);
    await quoll(w, `capi task attach-pr ${task.id} 9811 --off`);
    expect(await urls()).toEqual([url(9812)]);
    await w.capJson`source poll gh-mine`;
    expect(await urls()).toEqual([url(9812)]);
  });
});
