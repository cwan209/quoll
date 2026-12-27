// Exploratory test, 12/27: `pre-commit install` in a task's worktree writes a hook for the whole
// repository that starts that worktree's Python.
import { execFileSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const script = (file: string, text: string) => {
  writeFileSync(file, `#!/bin/sh\n${text}\n`);
  chmodSync(file, 0o755);
};

describe.skipIf(!realDaemonAvailable())('hooks of the repository', { timeout: 120_000 }, () => {
  test('what an agent installed from its worktree goes with it, theirs is back', async () => {
    const w = await world({
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    const hooks = join(w.repo, '.git/hooks');
    mkdirSync(hooks, { recursive: true });
    script(join(hooks, 'commit-msg'), 'exit 0');
    const theirs = readFileSync(join(hooks, 'commit-msg'), 'utf8');
    const { task } = await w.capJson<{
      task: Task;
    }>`task new One --phase approved --brief go --acceptance ok`;
    await w.cap`run start ${task.id}`;
    await until('the task to be done', async () => {
      const now = await w.capJson<{ task: Task }>`task get ${task.id}`;
      return now.task.intent === 'done';
    });
    const worktree = join(w.home, 'worktrees', task.id);
    expect(existsSync(worktree)).toBe(true);
    for (const name of ['pre-commit', 'commit-msg'])
      script(join(hooks, name), `exec '${worktree}/.venv/bin/python' -m pre_commit`);
    // A test that runs inside a git hook has GIT_DIR set, so its `git init --bare` does this.
    const git = (...args: string[]) => execFileSync('git', args, { cwd: w.repo, encoding: 'utf8' });
    git('config', 'core.bare', 'true');
    expect(() => git('status')).toThrow();

    await w.cap`task archive ${task.id}`;
    expect(existsSync(worktree)).toBe(false);
    expect(existsSync(join(hooks, 'pre-commit'))).toBe(false);
    expect(readFileSync(join(hooks, 'commit-msg'), 'utf8')).toBe(theirs);
    expect(git('status', '--short')).toBe('');
  });
});
