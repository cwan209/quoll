// A task had a second PR, which the person had opened from a subtask's branch. "Send it for review" came back
// as `git push` and `gh pr ready` for them to run (Luke, 12/31).
import type { Ask, CaptainMessage, ResultOf, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const url = (n: number) => `https://github.com/acme/app/pull/${String(n)}`;
const git = (at: string, ...args: string[]) =>
  execFileSync('git', ['-C', at, '-c', 'user.name=l', '-c', 'user.email=l@x.y', ...args], {
    encoding: 'utf8',
  }).trim();

/** The person writes `text`, and Quoll runs `command`, which stands in a file: not in their words. */
async function say(w: World, text: string, command: string): Promise<string> {
  const ended = async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.filter(
      (m) => m.body === 'ran it',
    ).length;
  const before = await ended();
  const [script, out] = [join(w.home, 'order.sh'), join(w.home, 'order.out')];
  writeFileSync(script, `${command} > '${out}' 2>&1\n`);
  await w.capJson`captain send ${`${text}\nRUN sh ${script}`}`;
  await expect.poll(ended, { timeout: 30_000 }).toBeGreaterThan(before);
  return execFileSync('cat', [out], { encoding: 'utf8' });
}

const intent = async (w: World, id: string) =>
  (await w.capJson<{ task: Task }>`task get ${id}`).task.intent;

/** A tree's part with one commit on its own branch; they pushed that branch without it, and opened PR 9811. */
async function split() {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker: 'commit-once' },
    env: { CAPTAIN_AUTO_VERIFY: '0', CAPTAIN_AUTO_PR: '0' },
  });
  const { task: root } = await w.capJson<{ task: Task }>`task new ${'Split the login'}`;
  const { task: part } = await w.capJson<{
    task: Task;
  }>`task new ${'Login API'} --parent ${root.id} --phase approved --brief go --acceptance ok`;
  await w.capJson`run start ${part.id}`;
  await expect.poll(() => intent(w, part.id), { timeout: 30_000 }).toBe('verify');
  const branch = branchOf(part);
  const tip = git(w.repo, 'rev-parse', branch);
  const old = git(w.repo, 'rev-parse', `${tip}~1`);
  git(w.repo, 'push', '-q', 'origin', `${old}:refs/heads/${branch}`);
  const pr = { repo: 'acme/app', number: 9811, headRef: branch, headSha: old, draft: true };
  w.github?.set([pr, { repo: 'acme/app', number: 9812, headRef: 'other', draft: true }]);
  return {
    w,
    part,
    tip,
    old,
    there: () => git(w.remote, 'rev-parse', branch),
    readied: () => (w.github?.calls() ?? []).filter((a) => a[1] === 'ready').map((a) => a[2]),
  };
}

describe.skipIf(!realDaemonAvailable())('a PR sent out for review', { timeout: 120_000 }, () => {
  test("one order pushes the subtask's new commits and marks its PR ready", async () => {
    const { w, part, tip, old, there, readied } = await split();
    const order = (n: number, words: string) =>
      `capi captain ready-pr ${url(n)} --words '${words}'`;

    // Not checked yet: it waits.
    const early = await say(w, 'ok', order(9811, 'send 9811 out for review'));
    expect(early).toContain('still being worked on');
    expect(readied()).toEqual([]);
    expect(there()).toBe(old);
    const { version } = (await w.capJson<{ task: Task }>`task get ${part.id}`).task;
    await w.capJson`task set ${part.id} --intent done --expect-version ${String(version)}`;
    // No command holds it against their words: the repository says what is allowed (Luke, 12/31).
    await say(w, 'and now?', order(9811, 'as they wanted'));
    expect(there()).toBe(tip);
    expect(readied()).toEqual([url(9811)]);
    const { items } = await w.capJson<ResultOf<'task.prs'>>`task prs ${part.id}`;
    expect(items.map((p) => p.url)).toEqual([url(9811)]);
    const open = await w.capJson<{ items: Ask[] }>`ask list --state open`;
    expect(open.items.filter((a) => a.body.includes('9811'))).toEqual([]);
  });

  test('a subtask archived in its check is not said to go out later', async () => {
    const { w, part, old, there, readied } = await split();
    await w.capJson`task archive ${part.id} --stop-runs`;
    const words = 'send 9811 out for review';
    const said = await say(w, words, `capi captain ready-pr ${url(9811)} --words '${words}'`);
    expect(said).toContain('was archived before its new commits were checked');
    expect(said).not.toContain('still being worked on');
    expect(readied()).toEqual([]);
    expect(there()).toBe(old);
  });

  test('a PR put on the subtask by hand takes a push and is its own then', async () => {
    const { w, part, tip, old, there, readied } = await split();
    await say(w, 'it should be there too', `capi task attach-pr ${part.id} ${url(9811)}`);
    const push = `capi task push-to-pr ${part.id} ${url(9811)}`;
    expect(there()).toBe(old);
    await say(w, 'thanks', push);
    expect(there()).toBe(tip);
    expect(readied()).toEqual([]);
    // It is the task's own now, so it does not come off by hand any more.
    await say(w, 'take it off', `capi task attach-pr ${part.id} ${url(9811)} --off`);
    const { items } = await w.capJson<ResultOf<'task.prs'>>`task prs ${part.id}`;
    expect(items.map((p) => p.url)).toEqual([url(9811)]);
  });

  test("a conflict solved in the PR's own task needs no word of theirs", async () => {
    const { w, part, old, there } = await split();
    const dir = join(w.home, 'worktrees', part.id);
    git(dir, 'reset', '-q', '--hard', old);
    git(w.repo, 'commit', '-q', '--allow-empty', '-m', 'landed meanwhile');
    git(w.repo, 'push', '-q', 'origin', 'HEAD:main');
    git(dir, 'fetch', '-q', 'origin');
    git(dir, 'merge', '-q', '--no-ff', '--no-edit', 'origin/main');
    const solved = git(dir, 'rev-parse', 'HEAD');
    const push = `capi task push-to-pr ${part.id} ${url(9811)}`;
    expect(there()).toBe(old);
    await say(w, 'why is 9811 still in conflict?', push);
    expect(there()).toBe(solved);
  });

  // The person got two `git push` commands for what a subtask had solved in the PRs of two others (12/31).
  test("a subtask's merges reach the PR of a sibling and the one stacked on it", async () => {
    const { w, part, old, there } = await split();
    const rootId = part.parentId ?? '';
    const root = (await w.capJson<{ task: Task }>`task get ${rootId}`).task;
    const above = join(w.home, 'worktrees', root.id);
    git(above, 'merge', '-q', '--no-edit', old);
    git(above, 'commit', '-q', '--allow-empty', '-m', 'work of the PR above');
    const upper = git(above, 'rev-parse', 'HEAD');
    git(above, 'push', '-q', 'origin', `${upper}:refs/heads/${branchOf(root)}`);
    const pr = { repo: 'acme/app', number: 9811, headRef: branchOf(part), headSha: old };
    w.github?.set([
      pr,
      { repo: 'acme/app', number: 9812, headRef: branchOf(root), headSha: upper },
      { repo: 'acme/app', number: 9814, headRef: 'theirs', state: 'CLOSED' },
    ]);

    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Solve the conflicts'} --parent ${root.id} --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    await expect.poll(() => intent(w, task.id), { timeout: 30_000 }).toBe('verify');
    const dir = join(w.home, 'worktrees', task.id);
    const push = async (n: number) => {
      const r = await w.cap`task push-to-pr ${task.id} ${url(n)} --json`;
      return r.stdout + r.stderr;
    };
    expect(await push(9811)).toContain('also has work of its tree');
    expect(await push(9814)).toContain('is no open PR');
    git(dir, 'reset', '-q', '--hard', upper);

    git(w.repo, 'commit', '-q', '--allow-empty', '-m', 'landed meanwhile');
    git(w.repo, 'push', '-q', 'origin', 'HEAD:main');
    git(dir, 'fetch', '-q', 'origin');
    const aside = join(w.home, 'aside');
    git(dir, 'worktree', 'add', '-q', '--detach', aside, old);
    git(aside, 'merge', '-q', '--no-ff', '--no-edit', 'origin/main');
    const solved = git(aside, 'rev-parse', 'HEAD');
    git(dir, 'merge', '-q', '--no-edit', solved);
    const both = git(dir, 'rev-parse', 'HEAD');

    expect(await push(9811)).toContain(solved);
    expect(there()).toBe(solved);
    // Left behind, the sibling's agent would be woken for the same conflict.
    expect(git(w.repo, 'merge-base', branchOf(part), solved)).toBe(solved);
    w.github?.set([
      { ...pr, headSha: solved },
      { repo: 'acme/app', number: 9812, headRef: branchOf(root), headSha: upper },
    ]);
    expect(await push(9811)).toMatch(/"pushed":\s*false/);
    await push(9812);
    expect(git(w.remote, 'rev-parse', branchOf(root))).toBe(both);
    expect(there()).toBe(solved);
    const open = await w.capJson<{ items: Ask[] }>`ask list --state open`;
    expect(open.items.filter((a) => a.body.includes('981'))).toEqual([]);
  });

  test('a task of another tree puts its commits on the PR too', async () => {
    const { w, old, there } = await split();
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Solve it'} --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    await expect.poll(() => intent(w, task.id), { timeout: 30_000 }).toBe('verify');
    const dir = join(w.home, 'worktrees', task.id);
    git(dir, 'merge', '-q', '--no-edit', old);
    await w.capJson`task push-to-pr ${task.id} ${url(9811)}`;
    expect(there()).toBe(git(dir, 'rev-parse', 'HEAD'));
  });

  // Real Claude, 12/31: 2 of 2 got a second PR with the same work.
  test.each(['push-to-pr', 'git push', 'stacked'])(
    "work that is on another task's PR gets none of its own: %s",
    async (how) => {
      const w = await world({
        github: { viewer: 'luke' },
        agents: { worker: 'commit-once', verifier: 'verify-pass' },
        env: { CAPTAIN_AUTO_VERIFY: '0', CAPTAIN_AUTO_PR: '1' },
      });
      const start = async (title: string) => {
        const { task } = await w.capJson<{
          task: Task;
        }>`task new ${title} --phase approved --brief go --acceptance ok`;
        await w.capJson`run start ${task.id}`;
        await expect.poll(() => intent(w, task.id), { timeout: 30_000 }).toBe('verify');
        return { task, dir: join(w.home, 'worktrees', task.id) };
      };
      const [one, two] = [await start('Login API'), await start('Solve it')];
      const branch = branchOf(one.task);
      const [taker, giver] = how === 'stacked' ? [one, two] : [two, one];
      git(taker.dir, 'merge', '-q', '--no-edit', git(giver.dir, 'rev-parse', 'HEAD'));
      git(w.repo, 'push', '-q', 'origin', `${branch}:refs/heads/${branch}`);
      const open = () => {
        const headSha = git(w.remote, 'rev-parse', branch);
        w.github?.set([{ repo: 'acme/app', number: 9811, headRef: branch, headSha }]);
      };
      open();
      if (how === 'push-to-pr') await w.capJson`task push-to-pr ${two.task.id} ${url(9811)}`;
      if (how === 'git push') git(two.dir, 'push', '-q', 'origin', `HEAD:refs/heads/${branch}`);
      open();
      await w.capJson`task verify ${two.task.id}`;
      const said = how === 'stacked' ? 'PR attached' : 'gets no PR of its own';
      await expect
        .poll(async () => JSON.stringify(await w.capJson`task history ${two.task.id}`), {
          timeout: 30_000,
        })
        .toContain(said);
      const created = (w.github?.calls() ?? []).filter((a) => a[1] === 'create');
      expect(created).toHaveLength(how === 'stacked' ? 1 : 0);
    },
  );

  test('what they took out of the PR does not come back with it', async () => {
    const { w, part, tip, old, there } = await split();
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Solve it'} --parent ${part.parentId ?? ''} --phase approved --brief ${`Solve the conflict of ${url(9811)}`} --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    await expect.poll(() => intent(w, task.id), { timeout: 30_000 }).toBe('verify');
    const branch = branchOf(part);
    const at = (sha: string) => {
      git(w.repo, 'push', '-q', '--force', 'origin', `${sha}:refs/heads/${branch}`);
      w.github?.set([{ repo: 'acme/app', number: 9811, headRef: branch, headSha: sha }]);
    };
    at(tip);
    git(w.repo, 'commit', '-q', '--allow-empty', '-m', 'landed meanwhile');
    git(w.repo, 'push', '-q', 'origin', 'HEAD:main');
    const dir = join(w.home, 'worktrees', task.id);
    git(dir, 'fetch', '-q', 'origin');
    git(dir, 'reset', '-q', '--hard', tip);
    git(dir, 'merge', '-q', '--no-ff', '--no-edit', 'origin/main');
    at(old);
    const push = async () => {
      const r = await w.cap`task push-to-pr ${task.id} ${url(9811)} --json`;
      return r.stdout + r.stderr;
    };
    expect(await push()).toContain('somebody took commits out of #9811');
    expect(there()).toBe(old);

    // As it is told: one for the PR alone, merged into its own branch.
    const aside = join(w.home, 'aside');
    git(dir, 'worktree', 'add', '-q', '--detach', aside, old);
    git(aside, 'merge', '-q', '--no-ff', '--no-edit', 'origin/main');
    const solved = git(aside, 'rev-parse', 'HEAD');
    git(dir, 'merge', '-q', '--no-edit', solved);
    expect(await push()).toContain(solved);
    expect(there()).toBe(solved);
  });
});
