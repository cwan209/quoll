// Exploratory test, 12/27: git leaves the submodules of a new worktree empty. Workers check them out
// themselves; a tree's own worktree has no worker, and the finished tree failed its check.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

async function draft(w: World, title: string, ...more: string[]): Promise<string> {
  const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
  const out = await w.capArgv(['task', 'new', title, ...more, ...what]);
  return (JSON.parse(out.stdout) as { data: { task: Task } }).data.task.id;
}

describe.skipIf(!realDaemonAvailable())('a tree with a submodule', { timeout: 120_000 }, () => {
  test('is checked with the submodule as its subtasks left it', async () => {
    const w = await world({
      agents: { worker: 'move-submodule', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    // The submodule's origin is a folder here, which git refuses unless told.
    const me = '[user]\n\tname = t\n\temail = t@example.com\n';
    writeFileSync(join(w.home, '..', '.gitconfig'), `${me}[protocol "file"]\n\tallow = always\n`);
    const file = [
      '-c',
      'protocol.file.allow=always',
      '-c',
      'user.name=t',
      '-c',
      'user.email=t@e.x',
    ];
    const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...file, ...args]);
    const lib = join(dirname(w.home), 'lib-origin');
    git('clone', '-q', '--bare', w.repo, lib);
    git('submodule', 'add', '-q', lib, 'lib');
    git('commit', '-q', '-m', 'add lib');
    git('push', '-q', 'origin', 'HEAD');
    const check =
      'test -e lib/README.md && test "$(git -C lib rev-parse HEAD)" = "$(git rev-parse HEAD:lib)"';
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands: [check] } }));
    const root = await draft(w, 'Tree');
    await draft(w, 'Moves lib', '--parent', root);
    await draft(w, 'Other', '--parent', root);
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('the tree is done', async () => (await node(w, root)).intent === 'done');

    const { stdout } = await w.cap`task history ${root}`;
    expect(stdout).toContain('Worktree setup: checked out the submodule `lib`.');
    expect(stdout).toContain('ran `git submodule update --init -- lib` before the check.');
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  });
});
