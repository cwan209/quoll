// Exploratory round 203 (12/29): when Claude's sign-in expired, every agent stopped with a card of
// its own, new ones went on starting into the same error, and after the sign-in each of them had
// to be told to go on. Rust only.
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Ask, Run } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import {
  FAKE_AGENT,
  closeAllWorlds,
  realDaemonAvailable,
  world,
  type World,
} from '../../harness.ts';
import { checkInvariants } from '../../invariants.ts';
import { approve, approvedTree, node, sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const openAsks = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
const workers = async (w: World) =>
  (await w.capJson<{ items: Run[] }>`run list --limit 200`).items.filter(
    (r) => r.role === 'worker',
  );

const KIDS = ['A', 'B', 'C', 'D', 'E'];

test.skipIf(!realDaemonAvailable())(
  'Claude is signed out: one card, no new agent, and one click has them all go on',
  { timeout: 240_000 },
  async () => {
    const dir = mkdtempSync(join(tmpdir(), 'signed-out-'));
    const out = join(dir, 'signed-out');
    const entry = join(dir, 'main.ts');
    writeFileSync(out, '');
    writeFileSync(
      entry,
      `import { existsSync } from 'node:fs';
const i = process.argv.indexOf('commit-task');
if (i > 0 && existsSync(${JSON.stringify(out)})) process.argv[i] = 'signed-out';
await import(${JSON.stringify(FAKE_AGENT)});
`,
    );
    const w = await world({
      agents: { worker: 'commit-task', leader: 'idle', verifier: 'verify-pass' },
      env: {
        CAPTAIN_TEST_FAKE_AGENT: entry,
        CAPTAIN_TEST_LIMIT_MS: '600000',
        CAPTAIN_SCHEDULER: '1',
        CAPTAIN_MAX_WORKERS: '3',
        CAPTAIN_AUTO_VERIFY: '1',
      },
    });
    const { root } = await approvedTree(w, KIDS);
    await approve(w, root);
    await until('a card', async () => (await openAsks(w)).length > 0);
    // Longer than Quoll waits before it asks for what only an agent's own status says.
    await sleep(7000);
    const [card, ...more] = await openAsks(w);
    expect(more.map((c) => c.body)).toEqual([]);
    expect(card?.body).toMatch(/^Claude does not accept the sign-in or the account\. /);
    expect(card?.body).toContain('Please run /login');
    expect((await workers(w)).length).toBeLessThan(KIDS.length);

    if (existsSync(out)) rmSync(out);
    await w.capJson`ask dismiss ${card?.id ?? ''}`;
    await until('done', async () => (await node(w, root.id)).intent === 'done', 150_000);
    expect(await workers(w)).toHaveLength(KIDS.length); // nobody started over
    expect(await openAsks(w)).toEqual([]);
    expect((await checkInvariants(w)).violations).toEqual([]);
  },
);
