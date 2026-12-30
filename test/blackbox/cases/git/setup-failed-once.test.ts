// Exploratory round 244 (12/29): the network was away for a moment as a tree began, so the person's
// setup command failed in the tree's own worktree. No agent works there: nobody ran it again, and the
// finished tree failed its check with "command not found".
import { existsSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  "a tree's setup that failed runs again before its check",
  { timeout: 90_000 },
  async () => {
    const w = await world({
      agents: { worker: 'commit-task', verifier: 'verify-pass', leader: 'idle' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_SCHEDULER: '1' },
    });
    const at = (what: string) => `"${w.home}/${what}-$(basename "$PWD")"`;
    const install = `if [ -e ${at('away')} ]; then touch ${at('failed')}; echo ENOTFOUND; exit 1; fi; touch .installed`;
    const config = {
      setup: { repos: { [w.repo]: [install] } },
      verify: { commands: ['test -e .installed'] },
    };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify(config));
    writeFileSync(join(w.repo, '.git/info/exclude'), '.installed\n');

    const add = async (title: string, ...more: string[]) => {
      const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
      const out = await w.capArgv(['task', 'new', title, ...more, ...what]);
      return (JSON.parse(out.stdout) as { data: { task: Task } }).data.task.id;
    };
    const root = await add('Root');
    await add('Part', '--parent', root);
    const away = join(w.home, `away-${root}`);
    writeFileSync(away, '');
    await w.capJson`plan approve ${root} --expect-version 0`;
    await until('the setup to fail', () =>
      Promise.resolve(existsSync(join(w.home, `failed-${root}`))),
    );
    rmSync(away);

    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    const done = async () =>
      (await w.capJson<{ task: Task }>`task get ${root}`).task.intent === 'done';
    await until('its end', async () => (await done()) || (await cards()).length > 0, 60_000);
    expect((await cards()).map((c) => c.body)).toEqual([]);
    const said = (await w.cap`task history ${root}`).stdout;
    expect(said).toContain('The setup of this worktree had failed: ran');
  },
);
