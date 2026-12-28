// Exploratory round 188 (12/28), with real Docker: containers, volumes and images of a task went on
// after it was archived. This `docker` has two projects of the task's, one of its variants', and the
// person's.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('Docker Compose', { timeout: 120_000 }, () => {
  test('keeps nothing of an archived task', async () => {
    const w = await world({ agents: { worker: 'idle' } });
    writeFileSync(join(w.repo, 'compose.yml'), 'services: {}\n');
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    execFileSync('git', ['-C', w.repo, 'add', '-A']);
    execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'compose']);
    const { task } = await w.capJson<{
      task: Task;
    }>`task new App --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;

    const calls = join(w.home, 'docker-calls');
    const shim = `#!/bin/sh
echo "$*" >> '${calls}'
case "$*" in
  *.Label*) printf '%s\\n' infra ${task.id} ${task.id}-two ${task.id}-try-1 ;;
  'ps '*) echo c1 ;;
  'volume ls '*) printf '%s\\n' ${task.id}_data ${task.id}-two_data pgdata ;;
esac
`;
    writeFileSync(join((w.env['PATH'] ?? '').split(':')[0] ?? '', 'docker'), shim, { mode: 0o755 });
    await w.capJson`task archive ${task.id} --stop-runs --yes`;

    expect(existsSync(join(w.home, 'worktrees', task.id))).toBe(false);
    const said = readFileSync(calls, 'utf8').split('\n');
    const about = said.filter((c) => c.includes('project='));
    expect(about.filter((c) => c.startsWith('ps')).map((c) => c.split('project=')[1])).toEqual([
      task.id,
      `${task.id}-two`,
    ]);
    expect(said.filter((c) => c.startsWith('rm'))).toEqual(
      Array(2).fill('rm --force --volumes c1'),
    );
    const volumes = said.filter((c) => c.startsWith('volume rm'));
    expect(volumes[0]).toContain(`${task.id}_data`);
    expect(volumes.join()).not.toContain('pgdata');
  });
});
