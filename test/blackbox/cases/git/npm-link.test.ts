// Exploratory round 189 (12/28), with real npm: an agent's `npm link` turned the person's own command
// to the task's worktree. They ran unmerged code, and once the task was archived the command was gone.
import { execFileSync } from 'node:child_process';
import { chmodSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('npm link in a task', { timeout: 120_000 }, () => {
  test("leaves the person's command on their own checkout", async () => {
    const w = await world({
      agents: { worker: 'npm-link', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    // Before anything runs: never the real global folder of this machine.
    const prefix = join(dirname(w.home), 'npm-prefix');
    writeFileSync(join(dirname(w.home), '.npmrc'), `prefix=${prefix}\n`);
    const pkg = { name: 'mytool', version: '1.0.0', bin: { mytool: 'cli.js' } };
    writeFileSync(join(w.repo, 'package.json'), JSON.stringify(pkg));
    writeFileSync(join(w.repo, 'cli.js'), '#!/usr/bin/env node\nconsole.log("person")\n');
    chmodSync(join(w.repo, 'cli.js'), 0o755);
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    execFileSync('git', ['-C', w.repo, 'add', '-A']);
    execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'tool']);
    const mytool = () => execFileSync(join(prefix, 'bin/mytool'), { encoding: 'utf8' }).trim();

    const { task } = await w.capJson<{
      task: Task;
    }>`task new App --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const verdicts = async () =>
      (await w.capJson<{ items: Verdict[] }>`verdict list ${task.id}`).items;
    await expect
      .poll(async () => (await verdicts()).length, { timeout: 60_000 })
      .toBeGreaterThan(0);
    const said = readFileSync(join(w.home, 'worktrees', task.id, 'said.txt'), 'utf8');
    expect(said).toBe('person\ntask\n');
    expect(mytool()).toBe('person');
    await w.capJson`task archive ${task.id} --stop-runs --yes`;
    expect(mytool()).toBe('person');
  });
});
