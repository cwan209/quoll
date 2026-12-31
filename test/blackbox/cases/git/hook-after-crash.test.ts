// Exploratory test, 12/31: Quoll was killed while the repository's pre-push hook ran its tests. The
// next one ran them again beside it, on the same port, and its worker was sent back for that.
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer, type AddressInfo } from 'node:net';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const freePort = () =>
  new Promise<number>((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address() as AddressInfo;
      s.close(() => {
        done(port);
      });
    });
  });

/**
 * Serves for five seconds, as an end-to-end test would. As lefthook does, it starts that in a process
 * group of its own and waits for it, also when asked to end.
 */
const hook = (log: string, port: number) => `#!/usr/bin/env node
const say = (t) => require('node:fs').appendFileSync(${JSON.stringify(log)}, t + ' ');
if (process.env.SERVES) {
  require('node:net').createServer()
    .on('error', () => { say('busy'); console.error('port in use'); process.exit(1); })
    .listen(${String(port)}, '127.0.0.1', () => { say('start'); setTimeout(() => { say('end'); process.exit(0); }, 5000); });
} else {
  process.on('SIGTERM', () => {});
  const env = { ...process.env, SERVES: '1' };
  require('node:child_process').spawn(process.execPath, [__filename], { env, detached: true, stdio: 'inherit' })
    .on('exit', (code) => process.exit(code ?? 1));
}
`;

test.skipIf(!realDaemonAvailable())(
  'the hook a killed Quoll left running is ended before it runs again',
  { timeout: 90_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-more', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const log = join(w.home, 'hook-ran');
    const hooks = join(w.repo, '.git/hooks');
    mkdirSync(hooks, { recursive: true });
    writeFileSync(join(hooks, 'pre-push'), hook(log, await freePort()));
    chmodSync(join(hooks, 'pre-push'), 0o755);
    const { task } = await w.capJson<{
      task: Task;
    }>`task new One --phase approved --brief go --acceptance ok`;
    await w.cap`run start ${task.id}`;
    await until('the hook to run', () => Promise.resolve(existsSync(log)));
    await w.daemon.kill9();
    await w.daemon.start();
    await until('the hook to end', () =>
      Promise.resolve(/busy|end/.test(readFileSync(log, 'utf8'))),
    );
    expect(readFileSync(log, 'utf8')).toBe('start start end ');
    await until('the PR', () =>
      Promise.resolve(w.github?.calls().some((c) => c[0] === 'pr' && c[1] === 'create') === true),
    );
  },
);
