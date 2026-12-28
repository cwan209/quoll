// A thread's find, 12/28: `.venv` is ignored, so no worktree had one. Each agent installed everything
// again, and a tree's own worktree, where no agent works, failed its check for want of it.
import { execFileSync } from 'node:child_process';
import { appendFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const packages = (env: string) => {
  const [version = ''] = readdirSync(join(env, 'lib'));
  return join(env, 'lib', version, 'site-packages');
};

/** A project in `folder` whose environment has a package with a command, and the project as it stands. */
function project(w: World, folder: string): void {
  const dir = join(w.repo, folder);
  mkdirSync(join(dir, 'src'), { recursive: true });
  writeFileSync(join(dir, 'requirements.txt'), 'shapes\n');
  writeFileSync(join(dir, 'src/ours.py'), 'import os\nprint(os.path.abspath(__file__))\n');
  writeFileSync(join(w.repo, '.gitignore'), '.venv\ninstalled.txt\n');
  const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...args]);
  git('add', '-A');
  git('-c', 'user.name=t', '-c', 'user.email=t@example.com', 'commit', '-qm', 'python');
  git('push', '-q', 'origin', 'main');
  const env = join(dir, '.venv');
  execFileSync('python3', ['-m', 'venv', '--without-pip', env]);
  writeFileSync(join(packages(env), 'shapes.py'), 'def main(): print("shapes")\n');
  writeFileSync(join(packages(env), 'ours.pth'), `${join(dir, 'src')}\n`);
  // The same folder by another name, as after a move or through a link.
  const command = `#!${w.repo}/./${join(folder, '.venv')}/bin/python\nimport shapes, sys\nshapes.main()\nprint(sys.prefix)\n`;
  writeFileSync(join(env, 'bin/shapes'), command, { mode: 0o755 });
  // A pip that notes what it was to install, in the environment it runs in.
  mkdirSync(join(packages(env), 'pip'));
  const pip = 'import shutil, sys\nshutil.copy(sys.argv[-1], sys.prefix + "/installed.txt")\n';
  writeFileSync(join(packages(env), 'pip/__main__.py'), pip);
  const run = `#!${env}/bin/python\nimport runpy\nrunpy.run_module("pip", run_name="__main__")\n`;
  writeFileSync(join(env, 'bin/pip'), run, { mode: 0o755 });
}

async function tree(
  w: World,
  commands: string[],
  title = 'Part',
): Promise<{ root: string; part: string }> {
  writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands } }));
  const add = async (title: string, ...more: string[]) => {
    const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
    const out = await w.capArgv(['task', 'new', title, ...more, ...what]);
    return (JSON.parse(out.stdout) as { data: { task: Task } }).data.task.id;
  };
  const root = await add('Root');
  const part = await add(title, '--parent', root);
  await w.capJson`plan approve ${root} --expect-version 0`;
  return { root, part };
}

describe.skipIf(!realDaemonAvailable())('a Python project', { timeout: 120_000 }, () => {
  test.each(['', 'api'])('in "%s" has its environment in every worktree', async (folder) => {
    const w = await world({
      agents: { worker: 'commit-task', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    project(w, folder);
    const said = join(w.home, 'said');
    const { root, part } = await tree(w, [
      `cd ./${folder} && .venv/bin/shapes >> "${said}" && .venv/bin/python -c 'import ours' >> "${said}"`,
    ]);
    await until('the tree', async () => (await node(w, root)).intent === 'done');
    const lines = readFileSync(said, 'utf8').trim().split('\n');
    for (const id of [part, root]) {
      const here = join('worktrees', id, folder);
      // Its own environment, and its own code though the person's points at their checkout.
      expect(lines.some((l) => l.endsWith(join(here, '.venv')))).toBe(true);
      expect(lines.some((l) => l.endsWith(join(here, 'src/ours.py')))).toBe(true);
      const status = execFileSync('git', ['status', '--porcelain'], {
        cwd: join(w.home, 'worktrees', id),
        encoding: 'utf8',
      });
      expect(status).toBe('');
    }
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);

    const env = join(w.home, 'worktrees', part, folder, '.venv');
    appendFileSync(join(packages(env), 'more.py'), '');
    expect(readdirSync(packages(join(w.repo, folder, '.venv')))).not.toContain('more.py');
  });

  test('has the package a subtask added in the tree too', async () => {
    const w = await world({
      agents: { worker: 'add-dependency', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
    });
    project(w, '');
    const installed = 'cmp requirements.txt .venv/installed.txt';
    const { root } = await tree(
      w,
      [`! grep -q lib2 requirements.txt || ${installed}`],
      'Adds a dependency',
    );
    await until('the tree', async () => (await node(w, root)).intent === 'done');
    const { items } = await w.capJson<{ items: { text?: string }[] }>`task history ${root}`;
    const ran = '`.venv/bin/python -m pip install -r requirements.txt`';
    const said = `note: The subtasks changed the dependencies: ran ${ran} before the check.`;
    expect(items.filter((n) => n.text === said)).toHaveLength(1);
    expect(readdirSync(join(w.repo, '.venv'))).not.toContain('installed.txt');
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  });
});
