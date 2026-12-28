// Exploratory test, 12/27: the web part of a repository is in a folder, and one subtask adds a
// dependency. Every subtask passed, and the finished tree failed its check with "vitest: not found":
// nobody had installed anything in the tree's own worktree.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const INSTALL =
  '`cd web && { npm ci --prefer-offline --no-audit --no-fund || npm ci --prefer-offline --no-audit --no-fund --ignore-scripts; }`';

function commitWeb(w: World): void {
  const web = join(w.repo, 'web');
  const packageJson = (dir: string, content: object) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'package.json'), JSON.stringify(content));
  };
  packageJson(web, { name: 'web', version: '1.0.0', dependencies: { lib: 'file:./lib' } });
  for (const name of ['lib', 'lib2']) packageJson(join(web, name), { name, version: '1.0.0' });
  execFileSync('npm', ['install', '--offline', '--package-lock-only'], { cwd: web });
  writeFileSync(join(w.repo, '.gitignore'), 'node_modules\n');
  commitAll(w);
}

function commitAll(w: World): void {
  const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
  const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...me, ...args]);
  git('add', '-A');
  git('commit', '-q', '-m', 'web');
  git('push', '-q', 'origin', 'HEAD');
}

async function draft(w: World, title: string, ...more: string[]): Promise<string> {
  const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
  const out = await w.capArgv(['task', 'new', title, ...more, ...what]);
  return (JSON.parse(out.stdout) as { data: { task: Task } }).data.task.id;
}

const notes = async (w: World, id: string) =>
  (await w.capJson<{ items: { text?: string | null }[] }>`task history ${id}`).items.map(
    (n) => n.text ?? '',
  );

describe.skipIf(!realDaemonAvailable())('a package in a folder', { timeout: 120_000 }, () => {
  test('the tree has what its subtasks need when it is checked', async () => {
    const w = await world({
      agents: { worker: 'add-dependency', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    commitWeb(w);
    // Each dependency that the package names is there.
    const check =
      'cd web && for d in lib lib2; do ! grep -q "\\"$d\\"" package.json || test -e node_modules/$d || exit 1; done';
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands: [check] } }));
    const root = await draft(w, 'Tree');
    await draft(w, 'Adds a dependency', '--parent', root);
    const other = await draft(w, 'Other', '--parent', root);
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('the tree is done', async () => (await node(w, root)).intent === 'done');

    expect(await notes(w, other)).toContainEqual(
      expect.stringContaining(`Worktree setup: ran ${INSTALL}`),
    );
    expect(await notes(w, root)).toContainEqual(
      `note: The subtasks changed the dependencies: ran ${INSTALL} before the check.`,
    );
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  });

  test("the person's own setup runs again once a subtask changed what it installs", async () => {
    const w = await world({
      agents: { worker: 'add-dependency', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    writeFileSync(join(w.repo, 'requirements.txt'), 'lib\n');
    writeFileSync(join(w.repo, '.gitignore'), 'installed.txt\n');
    commitAll(w);
    const install = 'cp requirements.txt installed.txt';
    const config = {
      setup: { repos: { [w.repo]: [install] } },
      verify: { commands: ['cmp requirements.txt installed.txt'] },
    };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify(config));
    const root = await draft(w, 'Tree');
    await draft(w, 'Adds a dependency', '--parent', root);
    const other = await draft(w, 'Other', '--parent', root);
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('the tree is done', async () => (await node(w, root)).intent === 'done');

    const again = `note: The subtasks changed the dependencies: ran \`${install}\` before the check.`;
    expect(await notes(w, root)).toContain(again);
    expect(await notes(w, other)).not.toContain(again);
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  });
});
