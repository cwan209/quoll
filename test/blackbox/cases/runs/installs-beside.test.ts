// Exploratory test, 12/27: three tasks began at once in a repository that uses yarn 1, and all three
// installs failed: yarn 1 breaks when another one fills the same cache.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

/** Starts three tasks at once: what each notes about its setup. */
async function three(w: World): Promise<string[]> {
  const ids: string[] = [];
  for (const title of ['A', 'B', 'C']) {
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${title} --phase approved --brief go --acceptance ok`;
    ids.push(task.id);
  }
  await Promise.all(ids.map((id) => w.cap`run start ${id}`));
  const notes = async (id: string) =>
    (await w.capJson<{ items: { text?: string | null }[] }>`task history ${id}`).items
      .map((n) => n.text ?? '')
      .filter((n) => n.includes('Worktree setup'))
      .join('\n');
  return Promise.all(ids.map(notes));
}

/** Fails when another one is at work. Each takes a second, so that they meet. */
const collides = (w: World) => {
  const busy = join(w.home, 'busy');
  return `mkdir ${busy} || exit 1; sleep 1; rmdir ${busy}`;
};

describe.skipIf(!realDaemonAvailable())('installs at the same time', { timeout: 120_000 }, () => {
  test('yarn 1 installs one after the other', async () => {
    const w = await world({ agents: { worker: 'commit-task' } });
    const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
    const log = join(w.home, 'yarns');
    const yarn = `#!/bin/sh\necho "$1" >> ${log}\n${collides(w)}\n`;
    writeFileSync(join(bin, 'yarn'), yarn, { mode: 0o755 });
    writeFileSync(join(w.repo, 'package.json'), '{}\n');
    writeFileSync(join(w.repo, 'yarn.lock'), '# yarn lockfile v1\n');
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    const git = (...args: string[]) =>
      execFileSync('git', ['-C', w.repo, ...me, ...args], { encoding: 'utf8' });
    git('add', '-A');
    git('commit', '-q', '-m', 'yarn');
    git('push', '-q', 'origin', 'HEAD');
    for (const note of await three(w)) expect(note).toContain('ran `yarn install');
    // None had to be done twice.
    expect(execFileSync('cat', [log], { encoding: 'utf8' })).toBe('install\n'.repeat(3));
  });

  test("the person's own setup that failed beside another one is done again", async () => {
    const w = await world({ agents: { worker: 'commit-task' } });
    writeFileSync(
      join(w.home, 'config.json'),
      JSON.stringify({ setup: { repos: { [w.repo]: [collides(w)] } } }),
    );
    for (const note of await three(w)) expect(note).toContain('Worktree setup: ran');
  });
});
