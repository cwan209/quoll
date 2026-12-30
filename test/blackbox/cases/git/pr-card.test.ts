// Luke, 12/30, of the card that a finished task's PR fails its checks: "I don't know what it wants
// from me". Its answers do the thing themselves.
import { execFileSync } from 'node:child_process';
import { renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr } from '../../../fake-gh/state.ts';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const RERUN = 'Run the checks again';
const FIX = 'Let its agent fix it';
const MINE = 'Leave it to me';

async function until(what: string, fn: () => Promise<boolean>, ms = 60_000): Promise<void> {
  const end = Date.now() + ms;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

const openAsks = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
const told = (w: World) =>
  w
    .agentLog()
    .filter((e) => e.t === 'input')
    .map((e) => String(e['text']));

/** A finished task whose agent looked at its PR's failed CI and changed nothing, and the card. */
async function asked() {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { worker: 'commit-once', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1', CAPTAIN_PR_LEFT_S: '1' },
  });
  const gh = w.github;
  if (gh === null) throw new Error('no fake GitHub');
  await w.capJson`source add gh-mine --kind github-pr`;
  gh.set([]);
  await w.capJson`source poll gh-mine`;
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Greeting --phase approved --brief hi --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
  await until('the task to be done', async () => (await intent()) === 'done');
  const branch = branchOf(task);
  const tip = () =>
    execFileSync('git', ['-C', w.remote, 'rev-parse', branch], { encoding: 'utf8' }).trim();
  await until('the PR', () => {
    const made = gh.calls().some((a) => a[0] === 'pr' && a[1] === 'create');
    return Promise.resolve(made);
  });
  const show = async (checks: string, actions = true) => {
    const pr: FakePr = { repo: 'acme/app', number: 1, headRef: branch, headSha: tip(), checks };
    gh.set([pr], { actions });
    await w.capJson`source poll gh-mine`;
  };
  await show('SUCCESS');
  await show('FAILURE');
  await until('the card', async () => (await openAsks(w)).length > 0);
  const [card] = await openAsks(w);
  if (card === undefined) throw new Error('no card');
  const answer = (text: string) => w.capJson`ask answer ${card.id} --text ${text}`;
  return { w, gh, card, intent, show, answer };
}

describe.skipIf(!realDaemonAvailable())("the card about a task's PR", { timeout: 120_000 }, () => {
  test('runs the checks again, and says nothing when they pass', async () => {
    const { w, gh, card, show, answer } = await asked();
    expect(card.options).toEqual([RERUN, FIX, MINE]);
    const before = told(w).length;
    await answer(RERUN);
    await until('the checks to run again', () =>
      Promise.resolve(gh.calls().some((a) => a.join(' ').endsWith('/rerun-failed-jobs'))),
    );
    await new Promise((r) => setTimeout(r, 3000));
    expect(await openAsks(w)).toEqual([]);
    await show('SUCCESS');
    expect(await openAsks(w)).toEqual([]);
    expect(told(w)).toHaveLength(before);
  });

  test('checks that fail once more after that go to the agent, then to the person', async () => {
    const { w, gh, show, answer } = await asked();
    await answer(RERUN);
    await until('the checks to run again', () =>
      Promise.resolve(gh.calls().some((a) => a.join(' ').endsWith('/rerun-failed-jobs'))),
    );
    await show('PENDING');
    await until('a card that comes back', async () => {
      await show('FAILURE');
      return (await openAsks(w)).length > 0;
    });
    expect(told(w).filter((t) => t.includes('its CI fails'))).toHaveLength(2);
  });

  test('gives the agent the PR with what the person wrote', async () => {
    const { w, intent, answer } = await asked();
    await answer('Raise the start timeout to 60 s');
    await until('the agent to be told', () =>
      Promise.resolve(
        told(w).some(
          (t) => t.includes('its CI fails') && t.includes('Raise the start timeout to 60 s'),
        ),
      ),
    );
    await until('it to be done again', async () => (await intent()) === 'done');
  });

  test('leaves it to the person who says so', async () => {
    const { w, intent, answer } = await asked();
    const before = told(w).length;
    await answer(MINE);
    await new Promise((r) => setTimeout(r, 3000));
    expect(told(w)).toHaveLength(before);
    expect(await openAsks(w)).toEqual([]);
    expect(await intent()).toBe('done');
  });

  test('says so when the failed check cannot be started from here', async () => {
    const { w, show, answer } = await asked();
    await show('FAILURE', false);
    await answer(RERUN);
    await until('the next card', async () => (await openAsks(w)).length > 0);
    const [card] = await openAsks(w);
    expect(card?.options).toEqual([FIX, MINE]);
    expect(card?.body).toContain('None of the failed checks is a GitHub Actions job');
  });

  // Exploratory test, 12/30: the card was gone, nothing was done, and nobody was told.
  const cutOff = (w: World, how: string) => {
    const gh = join(w.env['PATH']?.split(':')[0] ?? '', 'gh');
    renameSync(gh, `${gh}.real`);
    writeFileSync(gh, `#!/bin/sh\n${how}\n`, { mode: 0o755 });
    return () => {
      rmSync(gh);
      renameSync(`${gh}.real`, gh);
    };
  };

  test('does it once the network is back', async () => {
    const { w, gh, answer } = await asked();
    const back = cutOff(w, "echo 'error connecting to api.github.com' >&2; exit 1");
    await answer(RERUN);
    await new Promise((r) => setTimeout(r, 3000));
    expect(await openAsks(w)).toEqual([]);
    back();
    await until('the checks to run again', () =>
      Promise.resolve(gh.calls().some((a) => a.join(' ').endsWith('/rerun-failed-jobs'))),
    );
  });

  test.each(['stop', 'kill9'] as const)('does it after a %s in the middle of it', async (how) => {
    const { w, answer } = await asked();
    const about = () => told(w).filter((t) => t.includes('its CI fails'));
    const before = about().length;
    const back = cutOff(w, 'exec sleep 60');
    await answer('Raise the start timeout to 60 s');
    await new Promise((r) => setTimeout(r, 1000));
    await w.daemon[how]();
    back();
    await w.daemon.start();
    await until('the agent to be told', () => Promise.resolve(about().length > before));
    expect(about().at(-1)).toContain('Raise the start timeout to 60 s');
    await new Promise((r) => setTimeout(r, 2000));
    expect(about()).toHaveLength(before + 1);
  });
});
