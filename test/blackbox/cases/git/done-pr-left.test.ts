// Luke, 12/30: "Conflicts 也没有自动修". Two finished tasks stood there with a PR in conflict and
// one with red CI, and no agent was on either.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr } from '../../../fake-gh/state.ts';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

async function until(what: string, fn: () => Promise<boolean>, ms = 40_000): Promise<void> {
  const end = Date.now() + ms;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

const notes = async (w: World, id: string) =>
  (await w.capJson<{ items: { text: string }[] }>`task history ${id}`).items.map((i) => i.text);
const has = async (w: World, id: string, text: string) =>
  (await notes(w, id)).some((t) => t.includes(text));
const openAsks = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.map((a) => a.body);
const intentOf = async (w: World, id: string) =>
  (await w.capJson<{ task: Task }>`task get ${id}`).task.intent;
const told = (w: World, text: string) =>
  w.agentLog().filter((e) => e.t === 'input' && String(e['text']).includes(text)).length;

/** A task whose worker has begun, in a repository on the fake GitHub. */
async function begun(worker: string) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { worker, verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_PR_LEFT_S: '0.2' },
  });
  const gh = w.github;
  if (gh === null) throw new Error('no fake GitHub');
  await w.capJson`source add gh-mine --kind github-pr`;
  gh.set([]);
  await w.capJson`source poll gh-mine`;
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Greeting --phase approved --brief hi --acceptance ok`;
  const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
  const poll = async (pr: FakePr) => {
    gh.set([pr]);
    await w.capJson`source poll gh-mine`;
  };
  const hub = join(w.home, '..', 'hub');
  execFileSync('git', ['clone', '-q', w.remote, hub]);
  const git = (...args: string[]) =>
    execFileSync(
      'git',
      ['-C', hub, '-c', 'user.name=hub', '-c', 'user.email=hub@example.com', ...args],
      { encoding: 'utf8' },
    ).trim();
  return { w, task, run, poll, git };
}

describe.skipIf(!realDaemonAvailable())(
  'a PR in trouble that nobody took up',
  { timeout: 120_000 },
  () => {
    /** Done, with a PR that its agent opened from `feature/greeting`. */
    async function ownBranch() {
      const { w, task, run, poll, git } = await begun('opens-own-branch-pr');
      await until('the PR to attach', () => has(w, task.id, 'opened by its agent'));
      const tip = () => execFileSync('git', ['-C', w.remote, 'rev-parse', 'feature/greeting']);
      const pr = (): FakePr => ({
        repo: 'acme/app',
        number: 9,
        headRef: 'feature/greeting',
        headSha: tip().toString().trim(),
      });
      await poll(pr());
      await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
      await w.capJson`run send ${run.id} --text ${'hand it over'}`;
      await until('the task to be done', async () => (await intentOf(w, task.id)) === 'done');
      return { w, task, poll, git, pr };
    }

    test('one its agent opened from a branch of its own naming goes back to it', async () => {
      const { w, task, poll, git, pr } = await ownBranch();
      writeFileSync(join(w.home, '..', 'hub', 'greeting.txt'), 'theirs\n');
      git('add', '-A');
      git('commit', '-q', '-m', 'Theirs (#8)');
      git('push', '-q', 'origin', 'HEAD:main');

      await poll({ ...pr(), mergeable: 'CONFLICTING' });
      await until('its agent to hear', () =>
        Promise.resolve(told(w, 'it conflicts with main') > 0),
      );
      expect(told(w, 'goes out from the branch feature/greeting')).toBe(1);
      await until('the task to be done again', async () => (await intentOf(w, task.id)) === 'done');
      git('fetch', '-q');
      git('merge-base', '--is-ancestor', 'origin/main', 'origin/feature/greeting');
      expect(await openAsks(w)).toEqual([]);
      const created = w.github?.calls().filter((a) => a[0] === 'pr' && a[1] === 'create');
      expect(created).toEqual([]);
    });

    test('and when its agent changes nothing there, the person hears', async () => {
      const { w, task, poll, pr } = await ownBranch();
      await poll({ ...pr(), checks: 'FAILURE' });
      await until('its agent to hear', () => Promise.resolve(told(w, 'its CI fails') > 0));
      const { items } = await w.capJson<{ items: Run[] }>`run list --task-id ${task.id}`;
      const on = items.find((r) => r.role === 'worker');
      await w.capJson`wait --any ${on?.id ?? ''}:idle --timeout 30s`;
      await w.capJson`run send ${on?.id ?? ''} --text ${'hand it over'}`;
      await until('the card', async () =>
        (await openAsks(w)).some((t) => t.includes('its agent changed nothing')),
      );
      expect(await openAsks(w)).toHaveLength(1);
    });

    test('one that a script opened from its work goes back to it too', async () => {
      const { w, task, run, poll } = await begun('script-opens-pr');
      await w.capJson`wait --any ${run.id}:idle --timeout 30s`;
      const tip = execFileSync('git', ['-C', w.remote, 'rev-parse', 'feature/greeting']);
      const pr: FakePr = {
        repo: 'acme/app',
        number: 9,
        headRef: 'feature/greeting',
        headSha: tip.toString().trim(),
      };
      await poll(pr);
      await w.capJson`run send ${run.id} --text ${'hand it over'}`;
      await until('the task to be shipped', () => has(w, task.id, 'and nothing else'));
      expect(await has(w, task.id, 'opened by its agent')).toBe(false);
      await until('its agent to hear', async () => {
        await poll({ ...pr, checks: 'FAILURE' });
        return told(w, 'its CI fails') > 0;
      });
      expect(told(w, 'goes out from the branch feature/greeting')).toBe(1);
    });

    test('news that came while the task was open is not lost once it is done', async () => {
      const { w, task, poll } = await begun('commit-more');
      await until('the PR', () => has(w, task.id, 'opened by Quoll, draft'));
      const headSha = execFileSync('git', ['-C', w.remote, 'rev-parse', branchOf(task)]);
      const pr: FakePr = {
        repo: 'acme/app',
        number: 1,
        headRef: branchOf(task),
        headSha: headSha.toString().trim(),
      };
      await poll({ ...pr, checks: 'PENDING' });
      const set = async (intent: string) => {
        const { task: now } = await w.capJson<{ task: Task }>`task get ${task.id}`;
        await w.capJson`task set ${task.id} --intent ${intent} --expect-version ${now.version}`;
      };
      await set('blocked');
      await poll({ ...pr, checks: 'FAILURE' });
      await set('done');
      // GitHub says nothing new, and the source says each thing once.
      const again = async () => {
        await poll({ ...pr, checks: 'FAILURE' });
        return told(w, 'its CI fails') > 0;
      };
      await until('its agent to hear', again);
      await until('the task to be done again', async () => (await intentOf(w, task.id)) === 'done');
      for (let i = 0; i < 8; i += 1) await again();
      expect(told(w, 'its CI fails')).toBe(1);
    });
  },
);
