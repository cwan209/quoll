// The chat can run on Claude or on Codex, and the person may change it in the middle of a
// conversation: it holds from their next message, and a new program first reads what was said.
import type { Run } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const TAKES_OVER = '[system] You take over this chat from';

const inputsOf = (w: World, runId: string): string => {
  const pid = w.agentLog().find((e) => e.t === 'start' && e['runId'] === runId)?.pid;
  const own = w.agentLog().filter((e) => e.t === 'input' && e.pid === pid);
  return own.map((e) => String(e['text'])).join('\n');
};

async function answered(w: World, runId: string, words: string): Promise<Run> {
  const end = Date.now() + 30_000;
  for (;;) {
    const { run } = await w.capJson<{ run: Run | null }>`captain status`;
    if (run?.id === runId && run.state === 'idle' && inputsOf(w, runId).includes(words)) return run;
    if (Date.now() > end) throw new Error(`no answer to ${words}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

async function send(w: World, words: string): Promise<Run> {
  const { runId } = await w.capJson<{ runId: string }>`captain send ${words}`;
  return answered(w, runId, words);
}

describe.skipIf(!realDaemonAvailable())('the program of the chat', { timeout: 120_000 }, () => {
  test('a new choice holds from the next message, and the conversation goes on', async () => {
    const w = await world({ agents: { captain: 'captain' } });
    const first = await send(w, 'hello one');
    expect(first.adapter).toBe('claude-code');
    expect(inputsOf(w, first.id)).not.toContain(TAKES_OVER);

    await w.capJson`agents choose chat haiku`;
    // Nothing moves before the person writes again.
    const still = await w.capJson<{ run: Run | null }>`captain status`;
    expect(still.run?.id).toBe(first.id);
    // Another model of the same program goes on in the same session. The app writes to the run it
    // knows, and has to get there as well.
    await w.capJson`run send ${first.id} --text ${'hello two'}`;
    const next = async () =>
      (await w.capJson<{ run: Run | null }>`captain status`).run?.id ?? first.id;
    await expect.poll(next, { timeout: 30_000 }).not.toBe(first.id);
    const second = await answered(w, await next(), 'hello two');
    expect([second.model, second.sessionRef]).toEqual(['haiku', first.sessionRef]);
    expect(inputsOf(w, second.id)).not.toContain(TAKES_OVER);

    await w.capJson`agents choose chat codex`;
    // The fake agent does not speak Codex's hooks: what it was started with is all there is to see.
    const { runId } = await w.capJson<{ runId: string }>`captain send ${'hello three'}`;
    const { run } = await w.capJson<{ run: Run }>`run get ${runId}`;
    expect([run.adapter, run.resumedFrom]).toEqual(['codex', null]);
    const started = () => w.agentLog().find((e) => e.t === 'start' && e['runId'] === runId);
    await expect.poll(started, { timeout: 30_000 }).toBeDefined();
    const args = JSON.stringify(started()?.['args']);
    expect(args).toContain(`${TAKES_OVER} Claude`);
    expect(args).toContain('hello three');
  });
});
