// Exploratory test, 12/27: the tests of a repository read `.env`, which git ignores. No task's
// worktree had it, so every check failed, and nothing said why.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

async function start(files: Record<string, string>): Promise<{ w: World; id: string }> {
  const w = await world({
    agents: { worker: 'hand-over-text', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });
  const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
  const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...me, ...args]);
  for (const [name, text] of Object.entries(files)) writeFileSync(join(w.repo, name), text);
  git('add', '-A');
  git('commit', '-q', '-m', 'settings');
  git('push', '-q', 'origin', 'HEAD');
  const check = 'test -s .env || { echo "DATABASE_URL is not set"; exit 1; }';
  writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands: [check] } }));
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Work --phase approved --brief go --acceptance ok`;
  await w.cap`run start ${task.id}`;
  return { w, id: task.id };
}

const SETTINGS = { '.gitignore': '.env\n', '.env': 'DATABASE_URL=s3cret\n' };

describe.skipIf(!realDaemonAvailable())('settings git ignores', { timeout: 90_000 }, () => {
  test('.worktreeinclude brings them into the worktree', async () => {
    const { w, id } = await start({ ...SETTINGS, '.worktreeinclude': '.env\n' });
    await until('done', async () => (await node(w, id)).intent === 'done');
    expect((await w.cap`task history ${id}`).stdout).toContain(
      'Worktree setup: copied `.env` (`.worktreeinclude`).',
    );
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  });

  test('without it, the failed check says which one is missing, and not its value', async () => {
    const { w, id } = await start(SETTINGS);
    const failed = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list`).items.filter((a) => a.kind === 'verify_fail');
    await until('a failed check', async () => (await failed()).length > 0);
    const [card] = await failed();
    expect(card?.taskId).toBe(id);
    expect(card?.body).toContain(`\`DATABASE_URL\` is set in ${join(w.repo, '.env')}`);
    expect(card?.body).toContain('`.worktreeinclude`');
    expect(card?.body).not.toContain('s3cret');
  });

  test('a check that wants a variable of the shell says why it has none', async () => {
    const { w } = await start({ '.gitignore': '.env\n' });
    const failed = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list`).items.find((a) => a.kind === 'verify_fail');
    await until('a failed check', async () => (await failed()) !== undefined);
    expect((await failed())?.body).toContain("`DATABASE_URL` is set in the person's terminal");
  });

  test('a waiting task is checked again once the person lists the file', async () => {
    const { w, id } = await start(SETTINGS);
    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    await until('a failed check', async () => (await cards()).length > 0);
    writeFileSync(join(w.repo, '.worktreeinclude'), '.env\n');
    await until('done', async () => (await node(w, id)).intent === 'done');
    expect(await cards()).toEqual([]);
  });
});
