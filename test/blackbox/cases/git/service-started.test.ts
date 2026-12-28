// A thread's find, 12/28: the tests need a database that is not running. The person starts it, and
// every task that failed for want of it still waited for them to start its check.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { createServer, type AddressInfo, type Server } from 'node:net';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

let database: Server | undefined;
afterEach(async () => {
  database?.close();
  await closeAllWorlds();
});

const listen = (port: number) =>
  new Promise<Server>((resolve) => {
    const server = createServer((socket) => socket.end());
    server.listen(port, '127.0.0.1', () => {
      resolve(server);
    });
  });

const CHECK = `require('node:net').connect(Number(process.argv[2]), '127.0.0.1')
  .on('connect', () => process.exit(0))
  .on('error', (e) => { console.error(e.message); process.exit(1); });
`;

test.skipIf(!realDaemonAvailable())(
  'a check that found no database runs again once it is started',
  { timeout: 90_000 },
  async () => {
    const free = await listen(0);
    const { port } = free.address() as AddressInfo;
    await new Promise((closed) => free.close(closed));
    const w = await world({
      agents: { worker: 'hand-over-text', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    writeFileSync(join(w.repo, 'check.cjs'), CHECK);
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...me, ...args]);
    git('add', '-A');
    git('commit', '-qm', 'check');
    git('push', '-q', 'origin', 'HEAD');
    const config = { verify: { commands: [`node check.cjs ${String(port)}`] } };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify(config));
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Work --phase approved --brief go --acceptance ok`;
    await w.cap`run start ${task.id}`;

    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    await until('a failed check', async () => (await cards()).length > 0);
    expect((await cards())[0]?.body).toContain(`Nothing answers at port ${String(port)}`);
    // Long enough for the daemon to look once.
    await new Promise((later) => setTimeout(later, 4000));
    expect((await node(w, task.id)).intent).toBe('todo');
    database = await listen(port);
    await until('done', async () => (await node(w, task.id)).intent === 'done');
    expect(await cards()).toEqual([]);
  },
);
