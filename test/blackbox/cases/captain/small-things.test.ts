// Quoll's chat runs small things itself (Luke 12/29). What auto mode stops is refused with what to do
// instead: a card would keep the chat silent until the person saw it.
import type { Ask } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('a command auto mode stops in the chat', () => {
  test('is refused at once, without a card', async () => {
    const w = await world({ agents: { captain: 'ask-stopped-command' } });
    await w.capJson`captain send ${'clear the uv cache'}`;
    const answers = () => w.agentLog().filter((e) => e.t === 'permission');
    await until('all answers', () => Promise.resolve(answers().length === 4), 30_000);
    expect(answers().map((e) => e['approved'])).toEqual([false, false, false, false]);
    const { items } = await w.capJson<{ items: Ask[] }>`ask list`;
    expect(items.filter((a) => a.kind === 'permission')).toEqual([]);
  }, 60_000);
});
