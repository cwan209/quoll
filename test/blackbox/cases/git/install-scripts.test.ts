// A thread's find, 12/28, with the real packages: worktrees were installed with scripts off, so Prisma
// had no client, better-sqlite3 and bcrypt no binary, and what the project's own `postinstall` makes
// was missing. An agent can mend that; in a tree's own worktree there is none.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const OFF = '--ignore-scripts';

/** A repository whose `native` package is built when it is installed, and whose own script is `own`. */
async function start(
  own: string,
  config: object,
  check: string,
  more: Record<string, string> = {},
) {
  const w = await world({
    agents: { worker: 'commit-task', verifier: 'verify-pass', leader: 'idle' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1', ...more },
  });
  const write = (file: string, content: object | string) => {
    const text = typeof content === 'string' ? content : JSON.stringify(content);
    writeFileSync(join(w.repo, file), text);
  };
  mkdirSync(join(w.repo, 'native'));
  const native = { name: 'native', version: '1.0.0', files: ['package.json'] };
  write('native/package.json', { ...native, scripts: { install: 'echo x > built' } });
  execFileSync('npm', ['pack', '--silent', './native'], { cwd: w.repo });
  write('package.json', {
    name: 'app',
    version: '1.0.0',
    scripts: { postinstall: own },
    dependencies: { native: 'file:native-1.0.0.tgz' },
  });
  execFileSync('npm', ['install', '--offline', '--package-lock-only', OFF], { cwd: w.repo });
  write('.gitignore', 'node_modules\ngenerated\n');
  const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
  const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...me, ...args]);
  git('add', '-A');
  git('commit', '-qm', 'app');
  git('push', '-q', 'origin', 'HEAD');
  const all = { ...config, verify: { commands: [check] } };
  writeFileSync(join(w.home, 'config.json'), JSON.stringify(all));

  const add = async (title: string, ...more: string[]) => {
    const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
    const out = await w.capArgv(['task', 'new', title, ...more, ...what]);
    return (JSON.parse(out.stdout) as { data: { task: Task } }).data.task.id;
  };
  const root = await add('Root');
  await add('Part', '--parent', root);
  const done = async (id: string) => {
    await w.capJson`plan approve ${id} --expect-version 0`;
    await until('the work', async () => (await node(w, id)).intent === 'done');
  };
  await done(root);
  expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
  return { w, add, done, at: join(w.home, 'worktrees', root) };
}

const hooks = (w: World) => existsSync(join(w.repo, 'hooks-set-up'));

describe.skipIf(!realDaemonAvailable())('install scripts', { timeout: 120_000 }, () => {
  test('run in every worktree, but set up no git hooks', async () => {
    const own = `[ "$HUSKY" = 0 ] || touch "$(git rev-parse --git-common-dir)/../hooks-set-up"; echo x > generated`;
    const check = 'test -e node_modules/native/built && test -e generated';
    const { w } = await start(own, {}, check);
    expect(hooks(w)).toBe(false);
  });

  test('that fail leave the packages there', async () => {
    const { at } = await start('exit 1', {}, 'test -e node_modules/native/package.json');
    expect(existsSync(join(at, 'node_modules/native/built'))).toBe(false);
  });

  test('that never end are left out, and waited for once', async () => {
    const env = { CAPTAIN_SETUP_TIMEOUT_S: '8' };
    const there = 'test -e node_modules/native/package.json';
    const { w, add, done, at } = await start('sleep 600', {}, there, env);
    const next = await add('Next');
    await done(next);
    const setUp = async (id: string) => {
      const { items } = await w.capJson<{ items: { text?: string }[] }>`task history ${id}`;
      return items.find((n) => n.text?.includes('Worktree setup'))?.text;
    };
    expect(await setUp(at.split('/').at(-1) ?? '')).toContain('did not end within');
    const later = await setUp(next);
    expect(later).toContain(`${OFF}\` (`);
    expect(later).not.toContain('did not end within');
  });

  test('do not run where agents have a sandbox', async () => {
    const config = { agents: { workerLimits: 'sandbox' } };
    const { w, at } = await start('echo x > generated', config, 'true');
    expect(existsSync(join(at, 'node_modules/native/package.json'))).toBe(true);
    expect(existsSync(join(at, 'generated'))).toBe(false);
    const root = at.split('/').at(-1) ?? '';
    const { items } = await w.capJson<{ items: { text?: string }[] }>`task history ${root}`;
    expect(items.some((n) => n.text?.includes(OFF))).toBe(true);
  });
});
