// Exploratory round 179 (12/27): Playwright's usual settings take a server that already answers on
// the port for the check's own. With the person's dev server up, broken work passed on their code.
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, writeFileSync } from 'node:fs';
import { createServer, type AddressInfo } from 'node:net';
import { join } from 'node:path';
import type { Task, Verdict } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

const stop: (() => void)[] = [];
afterEach(async () => {
  for (const s of stop.splice(0)) s();
  await closeAllWorlds();
});

async function freePort(): Promise<number> {
  const s = createServer().listen(0, '127.0.0.1');
  await once(s, 'listening');
  const { port } = s.address() as AddressInfo;
  s.close();
  await once(s, 'close');
  return port;
}

/** What Playwright does with these settings, without a browser. */
const CHECK = `const { webServer } = require('./playwright.config.cjs');
const get = () => fetch(webServer.url).then((r) => r.text(), () => '');
void (async () => {
  let text = await get();
  if (text && !webServer.reuseExistingServer) throw new Error(webServer.url + ' is already used');
  if (!text) require('./server.cjs');
  while (!text) text = await get();
  console.log('the page says ' + text);
  process.exit(text === 'served' ? 0 : 1);
})();
`;

async function setUp(w: World, port: number): Promise<void> {
  const put = (name: string, text: string) => {
    writeFileSync(join(w.repo, name), text);
  };
  put('check.cjs', CHECK);
  put(
    'server.cjs',
    `require('http').createServer((_, r) => r.end('served')).listen(${port}, '127.0.0.1');\n`,
  );
  const url = `http://127.0.0.1:${port}`;
  put(
    'playwright.config.cjs',
    `module.exports = { webServer: { url: '${url}', reuseExistingServer: !process.env.CI } };\n`,
  );
  const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
  execFileSync('git', ['-C', w.repo, 'add', '-A']);
  execFileSync('git', ['-C', w.repo, ...me, 'commit', '-q', '-m', 'checks']);
  const verify = { commands: ['node check.cjs'] };
  writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify }));
  const theirs = spawn('node', ['server.cjs'], { cwd: w.repo, stdio: 'ignore' });
  stop.push(() => theirs.kill());
  await expect
    .poll(() =>
      fetch(url).then(
        (r) => r.ok,
        () => false,
      ),
    )
    .toBe(true);
}

describe.skipIf(!realDaemonAvailable())('a check with a server', { timeout: 120_000 }, () => {
  test("does not take the person's for its own, and says who has the port", async () => {
    const w = await world({
      agents: { worker: 'hand-over-text', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    const port = await freePort();
    await setUp(w, port);
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Page --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;

    const verdicts = async () =>
      (await w.capJson<{ items: Verdict[] }>`verdict list ${task.id}`).items;
    await expect
      .poll(async () => (await verdicts()).length, { timeout: 60_000 })
      .toBeGreaterThan(0);
    const [first] = await verdicts();
    expect(first?.result).toBe('fail');
    expect(first?.summary).toContain('is already used');
    if (!['/usr/sbin/lsof', '/usr/bin/lsof'].some((p) => existsSync(p))) return;
    expect(first?.summary).toContain(`Port ${port} is held by \`node\``);
    expect(first?.summary).toContain("not this task's");
  });
});
