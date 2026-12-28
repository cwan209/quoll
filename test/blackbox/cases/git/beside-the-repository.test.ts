// Exploratory round 187 (12/28): a project built from a folder beside its repository (`file:../lib`)
// worked in the person's checkout and could not be installed in any task's worktree.
import { execFileSync } from 'node:child_process';
import { mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('a folder beside the repository', () => {
  test('is there for a task too', { timeout: 120_000 }, async () => {
    const w = await world({
      agents: { worker: 'hand-over-text', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    const lib = join(dirname(w.repo), 'lib');
    mkdirSync(lib);
    const packageJson = (dir: string, content: object) => {
      writeFileSync(join(dir, 'package.json'), JSON.stringify({ version: '1.0.0', ...content }));
    };
    packageJson(lib, { name: 'lib', main: 'i.js' });
    writeFileSync(join(lib, 'i.js'), 'module.exports = 1;\n');
    packageJson(w.repo, { name: 'app', dependencies: { lib: 'file:../lib' } });
    writeFileSync(join(w.repo, '.gitignore'), 'node_modules\n');
    execFileSync('npm', ['install', '--offline', '--package-lock-only'], { cwd: w.repo });
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    execFileSync('git', ['-C', w.repo, 'add', '-A']);
    execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'app']);
    const verify = { commands: [`node -e 'process.exit(require("lib") - 1)'`] };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify }));

    const { task } = await w.capJson<{
      task: Task;
    }>`task new App --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const verdicts = async () =>
      (await w.capJson<{ items: Verdict[] }>`verdict list ${task.id}`).items;
    await expect
      .poll(async () => (await verdicts()).length, { timeout: 60_000 })
      .toBeGreaterThan(0);
    expect((await verdicts())[0]?.result).toBe('pass');
    expect(realpathSync(join(w.home, 'worktrees', task.id, '../lib'))).toBe(realpathSync(lib));
    expect(JSON.stringify(w.agentLog())).toContain('built from folders beside it: `../lib`');
  });
});
