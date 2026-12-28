// 1.28.0: `system.status` says which model a run gets when its task names none, so the desktop
// plan tree can show it on nodes without a model (desktop acceptance 12/20, line R).
import type { DaemonStatus } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

describe.skipIf(!realDaemonAvailable())('default model', () => {
  test('status names the default model, as configured', async () => {
    const w = await world({ env: { CAPTAIN_DEFAULT_MODEL: 'sonnet' } });
    const status = await w.capJson<DaemonStatus>`status`;
    expect(status.defaultModel).toBe('sonnet');
  });

  // 1.96.0: the app says "queued" of a task that waits for one of them.
  test('status says how many workers may be busy, unless nothing starts by itself', async () => {
    const env = { CAPTAIN_SCHEDULER: '1', CAPTAIN_MAX_WORKERS: '4' };
    const w = await world({ env });
    expect((await w.capJson<DaemonStatus>`status`).maxWorkers).toBe(4);
    const manual = await world({ env: { ...env, CAPTAIN_SCHEDULER: '0' } });
    expect((await manual.capJson<DaemonStatus>`status`).maxWorkers).toBeUndefined();
  });
});
