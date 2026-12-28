// Exploratory round 188 (12/28), with real Docker: with its Compose file in `infra/`, a task's
// project had the name of the person's. `docker compose up` in the worktree took the place of their
// running database, and `down -v` deleted its data. Round 189, with real Maven: `mvn install` in a
// task put its unmerged modules into `~/.m2`, where the person's own builds took them.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())(
  'what tools keep outside the folder',
  { timeout: 120_000 },
  () => {
    test("is the task's own in Docker Compose and Maven, for its agents and its checks", async () => {
      const w = await world({
        agents: { worker: 'own-places', verifier: 'verify-pass' },
        env: { CAPTAIN_AUTO_VERIFY: '1' },
      });
      mkdirSync(join(w.repo, 'infra'));
      writeFileSync(join(w.repo, 'infra/compose.yml'), 'services: {}\n');
      writeFileSync(join(w.repo, 'pom.xml'), '<project/>\n');
      mkdirSync(join(w.repo, 'db/migrate'), { recursive: true });
      writeFileSync(join(w.repo, 'db/migrate/1_a.rb'), '');
      const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
      execFileSync('git', ['-C', w.repo, 'add', '-A']);
      execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'infra']);
      const same = (name: string, file: string) => `test "$${name}" = "$(cat ${file})"`;
      const commands = [
        same('COMPOSE_PROJECT_NAME', 'project.txt'),
        same('MAVEN_ARGS', 'maven.txt'),
      ];
      const verify = { commands };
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
      const maven = readFileSync(join(w.home, 'worktrees', task.id, 'maven.txt'), 'utf8');
      expect(maven).toContain(`-Dmaven.repo.local=${join(w.home, 'maven', task.id)} `);
      const told = JSON.stringify(w.agentLog());
      expect(told).toContain(`COMPOSE_PROJECT_NAME is set to \`${task.id}\``);
      expect(told).toContain('MAVEN_ARGS is set');
      expect(told).toContain('A database server on this machine');
    });
  },
);
