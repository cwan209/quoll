// Luke 12/24: the person merges a task's PR, or marks it ready for review, from Captain. With the
// person's `gh` login, through the daemon, and no agent may.
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr } from '../../../fake-gh/state.ts';
import {
  branchOf,
  closeAllWorlds,
  realDaemonAvailable,
  shellQuoted,
  world,
  type World,
} from '../../harness.ts';

afterEach(closeAllWorlds);

const URL = 'https://github.com/acme/app/pull/1';

async function until(what: string, fn: () => Promise<boolean>, ms = 60_000): Promise<void> {
  const end = Date.now() + ms;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

const notes = async (w: World, id: string) =>
  (await w.capJson<{ items: { text: string }[] }>`task history ${id}`).items.map((i) => i.text);

const calls = (w: World, verb: string) => (w.github?.calls() ?? []).filter((a) => a[1] === verb);

/** A finished task with Captain's draft PR. */
async function shipped(w: World): Promise<Task> {
  const { task } = await w.capJson<{
    task: Task;
  }>`task new ${'Add greeting'} --phase approved --brief hi --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  await until('the PR', async () =>
    (await w.capJson<{ items: { url: string }[] }>`task prs ${task.id}`).items.some(
      (p) => p.url === URL,
    ),
  );
  return task;
}

describe.skipIf(!realDaemonAvailable())('the person and a PR', { timeout: 120_000 }, () => {
  test('ready for review, then merged the way the repository merges', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const task = await shipped(w);

    // Nothing is merged without --yes, nor what GitHub refuses, nor what the person did not see.
    const unasked = await w.cap`task merge-pr ${task.id} ${URL}`;
    expect(unasked.code).not.toBe(0);
    expect(calls(w, 'merge')).toEqual([]);
    const draft = await w.cap`task merge-pr ${task.id} ${URL} --yes`;
    expect(draft.stderr + draft.stdout).toContain('GitHub refused');
    expect(draft.stderr + draft.stdout).toContain('still a draft');

    await w.capJson`task ready-pr ${task.id} ${URL}`;
    expect(calls(w, 'ready')).toEqual([['pr', 'ready', URL]]);
    const moved = await w.cap`task merge-pr ${task.id} ${URL} --head-sha 0123abc --yes`;
    expect(moved.stderr + moved.stdout).toContain('Head branch was modified');

    const done = await w.capJson<{
      merged: boolean;
      how: string;
    }>`task merge-pr ${task.id} ${URL} --yes`;
    expect(done).toMatchObject({ merged: true, how: 'squash' });
    expect(calls(w, 'merge').at(-1)).toEqual(['pr', 'merge', URL, '--squash']);
    const said = await notes(w, task.id);
    expect(said.some((t) => t.includes('Marked ready for review by the person'))).toBe(true);
    expect(said.some((t) => t.includes('Merged by the person in Quoll'))).toBe(true);
  });

  // Exploratory test, 1/1: the PR was open on GitHub, and nothing in Quoll named it.
  test('a task archived while its PR is opened still shows that PR', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1' },
    });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Add greeting'} --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    await until(
      'the work',
      async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent === 'done',
    );
    const begun = join(w.repo, '.git/begun');
    writeFileSync(
      join(w.repo, '.git/hooks/pre-push'),
      `#!/bin/sh\n: > ${shellQuoted(begun)}\nsleep 3\n`,
      {
        mode: 0o755,
      },
    );
    const opening = w.capJson`task pr ${task.id}`;
    await until('the push', () => Promise.resolve(existsSync(begun)));
    await w.capJson`task archive ${task.id}`;
    expect(await opening).toMatchObject({ url: URL, created: true });
    const { items } = await w.capJson<{ items: { url: string }[] }>`task prs ${task.id}`;
    expect(items.map((p) => p.url)).toEqual([URL]);
  });

  test('one stacked on another waits for it: its merge would not reach main', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const { task: root } = await w.capJson<{ task: Task }>`task new Root --phase draft`;
    await w.capJson`task set ${root.id} --pr-per-subtask --expect-version ${root.version}`;
    const sub = async (title: string) =>
      (
        await w.capJson<{
          task: Task;
        }>`task new ${title} --parent ${root.id} --brief go --acceptance ok`
      ).task;
    const [below, above] = [await sub('Below'), await sub('Above')];
    await w.capJson`task block ${below.id} ${above.id}`;
    const { task: now } = await w.capJson<{ task: Task }>`task get ${root.id}`;
    await w.capJson`plan approve ${root.id} --expect-version ${now.version}`;
    const urls = async () =>
      (await w.capJson<{ items: { url: string }[] }>`task prs ${root.id}`).items.map((p) => p.url);
    for (const [n, t] of [below, above].entries()) {
      await w.cap`run start ${t.id}`;
      await until(`PR ${String(n + 1)}`, async () => (await urls()).length === n + 1);
    }
    const second = URL.replace(/1$/, '2');
    await w.capJson`task ready-pr ${root.id} ${second}`;
    const early = await w.cap`task merge-pr ${root.id} ${second} --yes`;
    expect(early.stderr + early.stdout).toContain(`builds on ${URL}: merge that one first`);
    expect(calls(w, 'merge')).toEqual([]);

    await w.capJson`task ready-pr ${root.id} ${URL}`;
    await w.capJson`task merge-pr ${root.id} ${URL} --yes`;
  });

  // Exploratory test, 1/1: `gh` only said to add `--auto` or `--admin`.
  test('a branch that must have the newest main first gets it', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const task = await shipped(w);
    const headSha = 'a'.repeat(40);
    const show = (pr: Partial<FakePr>) =>
      w.github?.set([{ repo: 'acme/app', number: 1, headRef: branchOf(task), headSha, ...pr }]);
    const merge = () => w.cap`task merge-pr ${task.id} ${URL} --yes`;

    show({ behind: true });
    const first = await merge();
    expect(first.stderr + first.stdout).toContain('merge it once its checks have passed');
    const done = await w.capJson<{ merged: boolean }>`task merge-pr ${task.id} ${URL} --yes`;
    expect(done.merged).toBe(true);

    // Where the repository lets it, GitHub merges by itself then: no second press.
    show({ behind: true, autoMerge: true });
    const left = await w.capJson<{ merged: boolean }>`task merge-pr ${task.id} ${URL} --yes`;
    expect(left.merged).toBe(false);
    expect(calls(w, 'merge').at(-1)).toEqual(['pr', 'merge', URL, '--squash', '--auto']);

    show({ reviewDecision: 'REVIEW_REQUIRED' });
    const early = await merge();
    expect(early.stderr + early.stdout).toContain('a rule of this repository');
  });

  // Exploratory test, 1/1: "skipped" on a draft reads as passed, and the app offered the merge at once.
  test('checks that begin once it is no draft are waited for', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const task = await shipped(w);
    const pr = { repo: 'acme/app', number: 1, headRef: branchOf(task), headSha: 'a'.repeat(40) };
    w.github?.set([{ ...pr, draft: true, checks: 'SKIPPED', checksOnceReady: true }]);
    await w.capJson`source add gh-mine --kind github-pr`;
    await w.capJson`source poll gh-mine`;
    const pending = { ...pr, checks: 'PENDING' };
    w.github?.set([pending]);
    const early = await w.cap`task merge-pr ${task.id} ${URL} --yes`;
    expect(early.stderr + early.stdout).toContain('its checks have just begun');
    expect(calls(w, 'merge')).toEqual([]);

    w.github?.set([{ ...pending, checks: 'SUCCESS' }]);
    const done = await w.capJson<{ merged: boolean }>`task merge-pr ${task.id} ${URL} --yes`;
    expect(done.merged).toBe(true);
  });

  test("only the task's own PRs", async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: {} });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Other'} --phase approved`;
    const r = await w.cap`task merge-pr ${task.id} ${URL} --yes`;
    expect(r.code).not.toBe(0);
    expect(r.stderr + r.stdout).toContain('is not a PR of this task');
    expect(w.github?.calls() ?? []).toEqual([]);
  });
});
