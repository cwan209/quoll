// The check at the end of most cases that no agent was left behind (`invariants.ts`) went by the
// number of a process alone, and called strangers that had got such a number orphans (12/27, 12/28).
import { spawn } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { checkInvariants } from '../../invariants.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'a process an agent left behind is found, a stranger with its number is not',
  { timeout: 60_000 },
  async () => {
    const w = await world();
    const logs = join(w.home, '..', 'agent-logs');
    const ours = spawn('sleep', ['60'], { env: { ...process.env, FAKE_AGENT_LOG_DIR: logs } });
    const stranger = spawn('sleep', ['60']);
    try {
      const left = [ours, stranger].map((p) => ({ ts: 1, t: 'spawned', pid: p.pid }));
      writeFileSync(join(logs, 'x.jsonl'), left.map((e) => `${JSON.stringify(e)}\n`).join(''));
      const { violations } = await checkInvariants(w);
      expect(violations).toHaveLength(1);
      expect(violations[0]).toContain(`orphan process ${String(ours.pid)} `);
    } finally {
      ours.kill();
      stranger.kill();
    }
  },
);
