// Exploratory test, 12/27: the checks of three tasks started a server on the same port at the same
// time. One passed; the good work of the other two went back to their workers.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('checks at the same time', { timeout: 120_000 }, () => {
  test('that need the same thing all pass', async () => {
    const w = await world({
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    // Like a port: who comes second does not get it. All three are there before the first is done.
    const [port, came] = [join(w.home, 'port'), join(w.home, 'came')];
    const all = `i=0; while [ $(wc -l < ${came}) -lt 3 ] && [ $i -lt 200 ]; do i=$((i+1)); sleep 0.1; done`;
    const suite = `echo x >> ${came}; mkdir ${port} || { ${all}; exit 1; }; ${all}; rmdir ${port}`;
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands: [suite] } }));
    const ids: string[] = [];
    for (const title of ['A', 'B', 'C']) {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${title} --phase approved --brief go --acceptance ok`;
      ids.push(task.id);
    }
    await Promise.all(ids.map((id) => w.cap`run start ${id}`));
    const results = async (id: string) =>
      (
        await w.capJson<{ items: { stage: string; result: string }[] }>`verdict list ${id}`
      ).items.flatMap((v) => (v.stage === 'commands' ? [v.result] : []));
    for (const id of ids) {
      await until('its check', async () => (await results(id)).length > 0);
      expect(await results(id)).toEqual(['pass']);
    }
  });
});
