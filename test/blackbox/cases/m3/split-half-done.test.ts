// A task is split when its worker has only just begun: the worker is stopped and the subtasks take
// over. What it had not committed stayed behind, and a subtask that wrote the same file could not be
// merged back: the whole tree stood still (12/29).
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import {
  approve,
  approvedTree,
  child,
  node,
  release,
  until,
  workers,
  working,
} from './live-tree.ts';

afterEach(closeAllWorlds);

const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')));
const git = (cwd: string, ...args: string[]) =>
  execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', ...args], {
    cwd,
    env,
    encoding: 'utf8',
  });

describe.skipIf(!realDaemonAvailable())('a task split early', { timeout: 180_000 }, () => {
  test.each(['Quoll', 'the person'])(
    'hands its half-done files to its subtasks, its worker stopped by %s',
    async (who) => {
      const w = await world({
        agents: { worker: 'gated-commit', leader: 'idle', verifier: 'verify-pass' },
        env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
      });
      const { root, kids } = await approvedTree(w, ['a']);
      await approve(w, root);
      const a = kids['a']?.id ?? '';
      await until('a to work', () => working(w, a));
      const run = (await workers(w, a))[0];
      const at = run?.cwd ?? '';
      const committed = (cwd: string) => async () =>
        Promise.resolve(git(cwd, 'log', '-1', '--format=%s').startsWith('work on'));
      await until('its commit', committed(at));
      // Its 30 lines would keep it going.
      git(at, 'reset', '-q', '--hard', 'HEAD~1');
      writeFileSync(join(at, 'half.txt'), 'half\n');
      if (who === 'the person') await w.capJson`run stop ${run?.id ?? ''} --yes`;

      const a1 = await child(w, a, 'a1');
      await until('a1 to work', () => working(w, a1.id));
      const its = (await workers(w, a1.id))[0]?.cwd ?? '';
      await until('the commit of a1', committed(its));
      expect(existsSync(join(its, 'half.txt'))).toBe(true);
      writeFileSync(join(its, 'half.txt'), 'whole\n');
      git(its, 'commit', '-qam', 'whole');
      release(w, a1.id);
      await until('all done', async () => (await node(w, root.id)).intent === 'done', 90_000);
      expect(readFileSync(join(at, 'half.txt'), 'utf8')).toBe('whole\n');
    },
  );
});
