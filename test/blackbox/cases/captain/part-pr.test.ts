// A task had a second PR, which the person had opened from a subtask's branch. "Send it for review" came back
// as `git push` and `gh pr ready` for them to run (Luke, 12/31).
import type { CaptainMessage, ResultOf, Task } from '@captain/protocol';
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

describe.skipIf(!realDaemonAvailable())('a PR from a part of a task', { timeout: 120_000 }, () => {
  test('a PR put on the subtask by hand still takes a push only on their word', async () => {
    const { w, part, tip, old, there, readied } = await split();
    await say(w, 'it should be there too', `capi task attach-pr ${part.id} ${url(9811)}`);
    const push = `capi task push-to-pr ${part.id} ${url(9811)}`;
    expect(await say(w, 'thanks', push)).toContain('nothing the person said');
    expect(there()).toBe(old);
    await say(w, 'push the login API to #9811', push);
    expect(there()).toBe(tip);
    expect(readied()).toEqual([]);
    // It is the task's own now, so it does not come off by hand any more.
    await say(w, 'take it off', `capi task attach-pr ${part.id} ${url(9811)} --off`);
    const { items } = await w.capJson<ResultOf<'task.prs'>>`task prs ${part.id}`;
    expect(items.map((p) => p.url)).toEqual([url(9811)]);
  });
});
