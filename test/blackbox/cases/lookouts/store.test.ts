// Luke 1/1: watching a page is a switch, on or off, and no task.
import type { Lookout, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

interface Listed {
  lookout: Lookout;
  calling: unknown[];
}

const list = async (w: World) => (await w.capJson<{ items: Listed[] }>`lookout list`).items;

describe.skipIf(!realDaemonAvailable())('a lookout', () => {
  test('is on once it is added, goes off and on, and is no task', async () => {
    const w = await world();
    const { lookout } = await w.capJson<{ lookout: Lookout }>`lookout add --name Incidents
      --asked ${'Watch the incident page'} --url https://status.example.com
      --call-when ${'customers cannot use it'}`;
    expect(lookout).toMatchObject({ on: true, intervalSec: 300 });
    expect((await w.capJson<{ nodes: Task[] }>`task list`).nodes).toEqual([]);

    await w.capJson`lookout set ${lookout.id} --no-on`;
    expect((await list(w)).map((i) => i.lookout.on)).toEqual([false]);
    await w.capJson`lookout set ${lookout.id} --on --call-when ${'nobody can pay'}`;
    expect(await list(w)).toMatchObject([
      { lookout: { on: true, callWhen: 'nobody can pay' }, calling: [] },
    ]);

    await w.capJson`lookout remove ${lookout.id} --yes`;
    expect(await list(w)).toEqual([]);
  });
});
