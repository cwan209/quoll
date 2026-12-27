// Exploratory round 180 (12/27): where the person installed the project with `pip install -e`, a
// task's checks ran the code of the person's checkout, and broken work passed.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

/** What `pip install -e .` leaves in the environment, without pip. */
function installAsItStands(w: World): void {
  const venv = join(dirname(w.home), 'venv');
  execFileSync('python3', ['-m', 'venv', '--without-pip', venv]);
  const python = join(venv, 'bin/python3');
  const where = ['-c', 'import site; print(site.getsitepackages()[0])'];
  const site = execFileSync(python, where, { encoding: 'utf8' }).trim();
  const info = join(site, 'zoo-1.dist-info');
  mkdirSync(info);
  writeFileSync(join(info, 'METADATA'), 'Metadata-Version: 2.1\nName: zoo\nVersion: 1\n');
  const url = JSON.stringify({ dir_info: { editable: true }, url: `file://${w.repo}` });
  writeFileSync(join(info, 'direct_url.json'), url);
  writeFileSync(join(site, '__editable__.zoo-1.pth'), `${join(w.repo, 'src')}\n`);
  const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
  writeFileSync(join(bin, 'python3'), `#!/bin/sh\nexec "${python}" "$@"\n`, { mode: 0o755 });
}

function commitPackage(w: World): void {
  mkdirSync(join(w.repo, 'src/zoo'), { recursive: true });
  writeFileSync(join(w.repo, 'src/zoo/__init__.py'), 'def animals(): return 1\n');
  writeFileSync(join(w.repo, 'pyproject.toml'), '[project]\nname = "zoo"\nversion = "1"\n');
  writeFileSync(join(w.repo, '.gitignore'), '__pycache__\nseen.txt\n');
  const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
  execFileSync('git', ['-C', w.repo, 'add', '-A']);
  execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'zoo']);
}

describe.skipIf(!realDaemonAvailable())('a Python project', { timeout: 120_000 }, () => {
  test("is tested with the task's code, not with the person's", async () => {
    const w = await world({
      agents: { worker: 'break-python', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    commitPackage(w);
    installAsItStands(w);
    const verify = { commands: ["python3 -c 'import zoo; assert zoo.animals() == 1'"] };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify }));
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Zoo --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;

    const verdicts = async () =>
      (await w.capJson<{ items: Verdict[] }>`verdict list ${task.id}`).items;
    await expect
      .poll(async () => (await verdicts()).length, { timeout: 60_000 })
      .toBeGreaterThan(0);
    expect((await verdicts())[0]?.result).toBe('fail');
    const seen = readFileSync(join(w.home, 'worktrees', task.id, 'seen.txt'), 'utf8');
    expect(seen.trim()).toBe('2');
  });
});
