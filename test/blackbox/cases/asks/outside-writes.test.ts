// An agent files a ticket with an MCP tool of the person's. Refused by auto mode, it asked the person
// to do it by hand (Luke 12/30): now one card asks for the call, and the agent makes it.
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const calls = (w: World) => w.agentLog().filter((e) => e.t === 'mcp_write');
const asks = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list`).items.filter((a) => a.kind === 'permission');

const heard = (w: World, words: string) =>
  until(
    words,
    () => Promise.resolve(w.agentLog().some((e) => JSON.stringify(e).includes(words))),
    40_000,
  );

async function theCard(w: World): Promise<Ask> {
  let open: Ask | undefined;
  await until(
    'a card',
    async () => (open = (await asks(w)).find((a) => a.state === 'open')) !== undefined,
    30_000,
  );
  if (open === undefined) throw new Error('no card');
  return open;
}

async function worker(script: string, connector = false): Promise<{ w: World; run: Run }> {
  const w = await world({ agents: { worker: script } });
  if (connector) await w.capJson`connector add tickets https://mcp.example.com/mcp --roles worker`;
  const { task } = await w.capJson<{ task: Task }>`task new ${'File the ticket'}`;
  const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
  return { w, run };
}

describe.skipIf(!realDaemonAvailable())('a ticket filed by an agent', { timeout: 60_000 }, () => {
  test('refused by auto mode, it takes one yes', async () => {
    const { w, run } = await worker('creates-ticket');
    const card = await theCard(w);
    expect(card.body).toContain('Tickets: create issue\n\n');
    expect(card.body).toContain('summary: Add retries');
    expect(card.body).toContain('Why\nWhat');
    await w.capJson`ask decide ${card.id} --decision allow`;
    await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
    expect(calls(w)).toMatchObject([
      { ran: false, asked: null, retry: true },
      { ran: true, asked: 'allow' },
    ]);
    expect(await asks(w)).toHaveLength(1);
  });

  test('the person says no', async () => {
    const { w } = await worker('creates-ticket-once');
    const card = await theCard(w);
    await w.capJson`ask decide ${card.id} --decision deny --message ${'wrong project'}`;
    await heard(w, 'Their decision is no: wrong project');
    // The fake agent logs the hook's answer first, and the call a moment later.
    await until('the call', () => Promise.resolve(calls(w).length === 1), 30_000);
    expect(calls(w)).toMatchObject([{ ran: false, asked: null, retry: false }]);
  });

  test('an agent that gave up hears of the yes', async () => {
    const { w } = await worker('creates-ticket-once');
    await w.capJson`ask decide ${(await theCard(w)).id} --decision allow`;
    await heard(w, 'Make exactly the same call again');
    expect(await asks(w)).toHaveLength(1);
  });

  // Told of a no that nobody had said, the agent left the ticket after each update of Quoll.
  test('Quoll stops while the card is open: it is asked again', async () => {
    const { w } = await worker('creates-ticket');
    const first = await theCard(w);
    await w.daemon.stop();
    await w.daemon.start();
    const again = async () => (await asks(w)).filter((a) => a.state === 'open');
    await until('the card again', async () => (await again()).some((a) => a.id !== first.id));
    expect(await again()).toHaveLength(1);
    await w.capJson`ask decide ${(await theCard(w)).id} --decision allow`;
    await until('the ticket', () => Promise.resolve(calls(w).some((c) => c['ran'] === true)));
    expect(JSON.stringify(w.agentLog())).not.toContain('Their decision is no');
  });

  test('Quoll crashes while the chat asks: one card is there afterwards', async () => {
    const w = await world({ agents: { captain: 'creates-ticket' } });
    await w.capJson`captain send ${'file a ticket for the retries'}`;
    const first = await theCard(w);
    await w.daemon.kill9();
    await w.daemon.start();
    const open = async () => (await asks(w)).filter((a) => a.state === 'open').map((a) => a.id);
    await until('the card again', async () => (await open()).some((id) => id !== first.id));
    expect(await open()).toHaveLength(1);
    for (const c of calls(w)) expect(String(c['why'])).not.toContain('ask the person to do it');
  });

  test('what auto mode allows needs no card', async () => {
    const { w, run } = await worker('creates-tickets-freely');
    await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
    expect(calls(w)).toMatchObject([{ ran: true, asked: null }]);
    expect(await asks(w)).toEqual([]);
  });

  test('a connector asks for a tool its settings do not approve', async () => {
    const { w, run } = await worker('creates-ticket-by-connector', true);
    await w.capJson`ask decide ${(await theCard(w)).id} --decision allow`;
    await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
    expect(calls(w)).toMatchObject([{ ran: true, asked: 'allow' }]);
  });

  test('the chat asks each time, and hears what the person writes meanwhile', async () => {
    const w = await world({ agents: { captain: 'creates-ticket' } });
    await w.capJson`captain send ${'file a ticket for the retries'}`;
    await theCard(w);
    await w.capJson`captain send ${'wait, other project'}`;
    await until('the first answer', () => Promise.resolve(calls(w).length === 1), 30_000);
    expect(calls(w)[0]).toMatchObject({ ran: false, asked: 'deny' });
    expect(String(calls(w)[0]?.['why'])).toContain('wrote you a message');
    const again = await theCard(w);
    await w.capJson`ask decide ${again.id} --decision allow`;
    await until('the second answer', () => Promise.resolve(calls(w).length === 2), 30_000);
    expect(calls(w)[1]).toMatchObject({ ran: true, asked: 'allow' });
  });
});
