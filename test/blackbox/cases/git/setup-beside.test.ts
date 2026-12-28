// A thread's find, 12/28: the first agent of a tree waited for the install of every layer above its
// task, one after the other, and tasks that could go side by side waited for each other's. A parent is
// set up beside its subtask now, and waited for where its dependencies are needed.
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { node, sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

async function add(w: World, title: string, ...more: string[]): Promise<string> {
  const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
  const out = await w.capArgv(['task', 'new', title, ...more, ...what]);
  return (JSON.parse(out.stdout) as { data: { task: Task } }).data.task.id;
}

const hold = (w: World, id: string) => join(w.home, `hold-${id}`);
const setups = (w: World, id: string) => {
  const file = join(w.home, `setup-${id}`);
  return existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n') : [];
};

/** A world where the setup of a task lasts for as long as its `hold` file is there. */
async function slow(env: Record<string, string> = {}): Promise<World> {
  const w = await world({
    agents: { worker: 'commit-task', verifier: 'verify-pass', leader: 'idle' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1', ...env },
  });
  const at = (what: string) => `"${w.home}/${what}-$(basename "$PWD")"`;
  const wait = `while [ -e ${at('hold')} ]; do sleep 0.1; done`;
  const install = `echo start >> ${at('setup')}; ${wait}; touch .installed; echo end >> ${at('setup')}`;
  const config = {
    setup: { repos: { [w.repo]: [install] } },
    verify: { commands: ['test -e .installed'] },
  };
  writeFileSync(join(w.home, 'config.json'), JSON.stringify(config));
  writeFileSync(join(w.repo, '.git/info/exclude'), '.installed\n');
  return w;
}

const approve = (w: World, id: string) => w.capJson`plan approve ${id} --expect-version 0`;
const begun = (w: World, ids: string[]) => ids.filter((id) => setups(w, id).length > 0);

/** A tree whose root is not set up before its `hold` file goes, with its subtask set up. */
async function started() {
  const w = await slow();
  const root = await add(w, 'Root');
  const part = await add(w, 'Part', '--parent', root);
  writeFileSync(hold(w, root), '');
  await approve(w, root);
  await until('its setup', () => Promise.resolve(setups(w, part).length > 1));
  expect(setups(w, part)).toEqual(['start', 'end']);
  await until('the root being set up', () => Promise.resolve(setups(w, root).length > 0));
  return { w, root, part };
}

describe.skipIf(!realDaemonAvailable())(
  'a parent that is still being set up',
  { timeout: 120_000 },
  () => {
    test('holds up no subtask, and is waited for before the merge', async () => {
      const { w, root, part } = await started();
      await until('the subtask', async () => (await node(w, part)).intent === 'done');
      await sleep(1000);
      expect(setups(w, root)).toEqual(['start']);
      rmSync(hold(w, root));
      await until('the tree', async () => (await node(w, root)).intent === 'done');
      expect(setups(w, root)).toEqual(['start', 'end']);
      expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
    });

    test('is set up from the start after the daemon was killed', async () => {
      const { w, root } = await started();
      await w.daemon.kill9();
      rmSync(hold(w, root));
      await w.daemon.start();
      await until('the tree', async () => (await node(w, root)).intent === 'done');
      expect(setups(w, root).at(-1)).toBe('end');
      expect(existsSync(join(w.home, 'worktrees', root, '.installed'))).toBe(true);
    });

    test('can be archived meanwhile', async () => {
      const { w, root, part } = await started();
      const out = await w.capArgv(['task', 'archive', root, '--stop-runs', '--yes']);
      expect(out.code, out.stderr).toBe(0);
      for (const id of [root, part]) expect(existsSync(join(w.home, 'worktrees', id))).toBe(false);
      rmSync(hold(w, root));
      await sleep(1000);
      expect(setups(w, root)).toEqual(['start']);
      expect(existsSync(join(w.home, 'worktrees', root))).toBe(false);
    });
  },
);

describe.skipIf(!realDaemonAvailable())('tasks that begin together', { timeout: 120_000 }, () => {
  test('are set up side by side, and one that was cancelled meanwhile does not start', async () => {
    const w = await slow();
    const ids = [await add(w, 'A'), await add(w, 'B'), await add(w, 'C')];
    const [a = '', b = '', c = ''] = ids;
    for (const id of ids) writeFileSync(hold(w, id), '');
    for (const id of ids) await approve(w, id);
    await until('all being set up', () => Promise.resolve(begun(w, ids).length === 3));
    const { version } = await node(w, b);
    await w.capJson`task set ${b} --intent cancelled --expect-version ${version}`;
    rmSync(hold(w, c));
    await until('the last one', async () => (await node(w, c)).intent === 'done');
    expect(setups(w, a)).toEqual(['start']);
    for (const id of [a, b]) rmSync(hold(w, id));
    await until('the first one', async () => (await node(w, a)).intent === 'done');
    const { items } = await w.capJson<{ items: Run[] }>`run list`;
    expect(items.map((r) => r.taskId)).not.toContain(b);
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  });

  test('are no more than may work at once', async () => {
    const w = await slow({ CAPTAIN_MAX_WORKERS: '1' });
    const ids = [await add(w, 'A'), await add(w, 'B')];
    for (const id of ids) writeFileSync(hold(w, id), '');
    for (const id of ids) await approve(w, id);
    await until('one being set up', () => Promise.resolve(begun(w, ids).length === 1));
    await sleep(2000);
    expect(begun(w, ids)).toHaveLength(1);
    for (const id of ids) rmSync(hold(w, id));
    for (const id of ids) await until(id, async () => (await node(w, id)).intent === 'done');
  });
});
