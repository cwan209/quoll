// Two tasks of one repository want the same port, or the person's own server has it: the page there
// is not the work that a verifier is to judge, and it looks just like it (12/27).
import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { CHROME } from '../../browser.ts';
import { closeAllWorlds, realDaemonAvailable, type World, world } from '../../harness.ts';

const servers: ChildProcess[] = [];
afterEach(async () => {
  for (const s of servers.splice(0)) s.kill();
  await closeAllWorlds();
});

const SERVE = `require('http').createServer((q, r) => { r.setHeader('content-type', 'text/html');
  r.end('<title>Shop</title><h1>' + process.argv[1] + '</h1>'); }).listen(+process.argv[2], '127.0.0.1', () => console.log('up'));`;

const freePort = (): Promise<number> =>
  new Promise((done) => {
    const s = createServer();
    s.listen(0, '127.0.0.1', () => {
      const at = s.address();
      s.close(() => {
        done(typeof at === 'object' && at !== null ? at.port : 0);
      });
    });
  });

/** A server started in `cwd`, as an agent or the person would start it. */
async function serve(cwd: string, text: string): Promise<string> {
  const port = await freePort();
  const child = spawn(process.execPath, ['-e', SERVE, text, String(port)], { cwd });
  servers.push(child);
  await new Promise((up) => child.stdout.once('data', up));
  return `http://localhost:${String(port)}/`;
}

async function started(w: World, title: string): Promise<{ task: Task; run: Run }> {
  const { task } = await w.capJson<{ task: Task }>`task new ${title}`;
  const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
  await w.capJson`wait --any ${run.id}:idle --timeout 60s`;
  return { task, run };
}

describe.skipIf(!realDaemonAvailable() || CHROME === null)('browser: whose page', () => {
  test('a verifier is not shown the page of other work', { timeout: 120_000 }, async () => {
    const w = await world({
      agents: { worker: 'captain-exec', verifier: 'verify-looks' },
      env: { CAPTAIN_CHROME: CHROME ?? '', CAPTAIN_BROWSER_HEADED: '0' },
    });
    const mine = await started(w, 'Shop');
    const other = await started(w, 'Other');
    writeFileSync(join(mine.run.cwd, 'shop.html'), 'shop');
    execFileSync('git', ['add', '-A'], { cwd: mine.run.cwd });
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    execFileSync('git', [...me, 'commit', '-qm', 'shop'], { cwd: mine.run.cwd });
    const pages = [
      await serve(other.run.cwd, 'other task'),
      await serve(w.repo, 'person'),
      await serve(mine.run.cwd, 'own'),
    ];
    writeFileSync(join(w.home, 'pages'), `${pages.join('\n')}\n`);
    await w.capJson`task verify ${mine.task.id}`;
    const looked = (n: number) => join(w.home, `looked-${String(n)}`);
    await expect
      .poll(() => existsSync(looked(3)) && readFileSync(looked(3), 'utf8'), { timeout: 60_000 })
      .toContain('{"ok"');
    const said = (n: number) => readFileSync(looked(n), 'utf8');
    for (const [n, whose] of [
      [1, other.run.cwd],
      [2, w.repo],
    ] as const) {
      expect(said(n)).toContain('"code":"conflict"');
      expect(said(n)).toContain(`was started in ${realpathSync(whose)}`);
      expect(said(n)).toContain('free port');
    }
    expect(said(3)).toContain('"ok":true');
  });
});
