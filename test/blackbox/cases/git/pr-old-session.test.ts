// Exploratory test 12/30: a finished task's PR met trouble after its agent's conversation was gone
// (Claude deletes one after 30 days, the person can delete Codex's). The agent ended at its start,
// and the task stood at a card.
import { execFileSync } from 'node:child_process';
import { rmSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { sleep, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'the PR of a task whose conversation is gone goes to a new agent, which knows the task',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-more', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', FAKE_AGENT_CLAUDE_LOG: '1' },
    });
    const gh = w.github;
    if (gh === null) throw new Error('no fake GitHub');
    await w.capJson`source add gh-mine --kind github-pr`;
    gh.set([]);
    await w.capJson`source poll gh-mine`;
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief ${'say hello politely'} --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const past = async () =>
      (await w.capJson<{ items: { text: string }[] }>`task history ${task.id}`).items.map(
        (i) => i.text,
      );
    const workers = async () =>
      (await w.capJson<{ items: Run[] }>`run list --task-id ${task.id}`).items.filter(
        (r) => r.role === 'worker',
      );
    await until('its PR', async () => (await past()).some((t) => t.includes('PR attached')));
    await until('its worker to end', async () =>
      (await workers()).every((r) => r.state === 'exited' || r.state === 'killed'),
    );
    rmSync(join(w.env['HOME'] ?? '', '.claude', 'projects'), { recursive: true });

    const branch = branchOf(task);
    const sha = execFileSync('git', ['-C', w.remote, 'rev-parse', branch], { encoding: 'utf8' });
    gh.set([
      { repo: 'acme/app', number: 1, headRef: branch, headSha: sha.trim(), checks: 'FAILURE' },
    ]);
    await w.capJson`source poll gh-mine`;
    const heard = () =>
      w
        .agentLog()
        .filter((e) => e.t === 'input')
        .map((e) => String(e['text']))
        .filter((t) => t.includes('its CI fails') && t.includes('say hello politely'));
    await until('a new agent to hear', () => Promise.resolve(heard().length > 0));
    expect(heard()).toHaveLength(1);
    expect((await past()).some((t) => t.includes('a new agent'))).toBe(true);
    await sleep(1000);
    const cards = (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    expect(cards.map((a) => a.body).filter((b) => b.includes('ended right after'))).toEqual([]);
  },
);
