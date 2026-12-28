// Exploratory round 193 (12/28), with real nvm: nothing read a repository's `.nvmrc`, so its tasks
// ran on the Node that was first in PATH when Quoll was installed.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, world } from '../../harness.ts';

afterEach(closeAllWorlds);

test('a task runs on the Node that its repository asks for', { timeout: 60_000 }, async () => {
  const w = await world({
    agents: { worker: 'which-node', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1' },
  });
  const nvm = join(dirname(w.home), '.nvm/versions/node');
  for (const v of ['v20.11.1', 'v99.0.0']) {
    mkdirSync(join(nvm, v, 'bin'), { recursive: true });
    symlinkSync(process.execPath, join(nvm, v, 'bin/node'));
  }
  writeFileSync(join(w.repo, '.nvmrc'), '20\n');
  const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
  execFileSync('git', ['-C', w.repo, 'add', '-A']);
  execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'node 20']);
  const setup = { repos: { [w.repo]: ['command -v node > setup.txt'] } };
  const verify = { commands: ['command -v node > check.txt'] };
  writeFileSync(join(w.home, 'config.json'), JSON.stringify({ setup, verify }));

  const { task } = await w.capJson<{
    task: Task;
  }>`task new App --phase approved --brief go --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  const verdicts = async () =>
    (await w.capJson<{ items: Verdict[] }>`verdict list ${task.id}`).items;
  await expect.poll(async () => (await verdicts()).length, { timeout: 30_000 }).toBeGreaterThan(0);
  for (const who of ['setup', 'agent', 'check']) {
    const node = readFileSync(join(w.home, 'worktrees', task.id, `${who}.txt`), 'utf8').trim();
    expect(node, who).toBe(join(nvm, 'v20.11.1/bin/node'));
  }
});
