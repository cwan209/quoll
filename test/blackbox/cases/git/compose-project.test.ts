// Exploratory round 188 (12/28), with real Docker: with its Compose file in `infra/`, a task's
// project had the name of the person's. `docker compose up` in the worktree took the place of their
// running database, and `down -v` deleted its data.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('Docker Compose', { timeout: 120_000 }, () => {
  test("in a task and its checks has a project apart from the person's", async () => {
    const w = await world({
      agents: { worker: 'compose-project', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    mkdirSync(join(w.repo, 'infra'));
    writeFileSync(join(w.repo, 'infra/compose.yml'), 'services: {}\n');
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    execFileSync('git', ['-C', w.repo, 'add', '-A']);
    execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'infra']);
    const verify = { commands: ['test "$COMPOSE_PROJECT_NAME" = "$(cat project.txt)"'] };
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
    const project = readFileSync(join(w.home, 'worktrees', task.id, 'project.txt'), 'utf8');
    expect(project.trim()).toBe(task.id);
    expect(JSON.stringify(w.agentLog())).toContain(`COMPOSE_PROJECT_NAME is set to \`${task.id}\``);
  });
});
