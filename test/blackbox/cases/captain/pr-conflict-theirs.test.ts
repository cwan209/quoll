// Real Claude, 12/29: "49 50 79 都合了吧" cost two more cards for #50, the person's own PR that had a conflict
// then: one for the push of the solution and one for the merge.
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const PR = 'https://github.com/acme/app/pull/41';
const MERGE = `capi captain pr merge ${PR} --words '#41 合了吧'`;

async function until(what: string, fn: () => Promise<boolean> | boolean): Promise<void> {
  const end = Date.now() + 40_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  await until(`"${text}" in the chat`, async () => {
    const { items } = await w.capJson<{
      items: CaptainMessage[];
    }>`captain history --limit 200`;
    return items.some((m) => m.body === text);
  });
}

/** Quoll runs `command` with its own identity, what came out. */
async function asQuoll(w: World, command: string): Promise<string> {
  const [script, out] = [join(w.home, 'order.sh'), join(w.home, 'order.out')];
  rmSync(out, { force: true });
  writeFileSync(`${script}.tmp`, `${command} >${out}.tmp 2>&1; mv ${out}.tmp ${out}\n`);
  renameSync(`${script}.tmp`, script);
  await until('the order', () => existsSync(out));
  return readFileSync(out, 'utf8');
}

/** The PR of `author` conflicts with main, "#41 合了吧" was said, and a task has solved it here. */
async function ordered(author: string) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker: 'commit-once' },
  });
  const [loop, script] = [join(w.home, 'loop.sh'), join(w.home, 'order.sh')];
  // It ends with the world, whose home goes away.
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await say(w, `RUN nohup sh ${loop} >/dev/null 2>&1 &`);
  const git = (at: string, ...args: string[]) =>
    execFileSync('git', ['-C', at, '-c', 'user.name=me', '-c', 'user.email=me@x.com', ...args], {
      encoding: 'utf8',
    }).trim();
  const commit = (file: string) => {
    writeFileSync(join(w.repo, file), `${file}\n`);
    git(w.repo, 'add', file);
    git(w.repo, 'commit', '-qm', file);
  };
  git(w.repo, 'checkout', '-q', '-b', 'notes', 'main');
  commit('a.md');
  git(w.repo, 'push', '-q', 'origin', 'notes');
  git(w.repo, 'checkout', '-q', 'main');
  commit('b.md');
  git(w.repo, 'push', '-q', 'origin', 'main');
  const [theirs, main] = [git(w.repo, 'rev-parse', 'notes'), git(w.repo, 'rev-parse', 'main')];
  const pr = { repo: 'acme/app', number: 41, title: 'Notes', headRef: 'notes', author };
  w.github?.set([{ ...pr, headSha: theirs, mergeable: 'CONFLICTING' }]);
  await say(w, `${PR} 写好了`);
  await say(w, '#41 合了吧');
  const refused = await asQuoll(w, MERGE);
  expect(refused).toContain('not mergeable');

  const { task } = await w.capJson<{
    task: Task;
  }>`task new Solve --phase approved --brief ${'Solve the conflict'} --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  await until('the work', async () => {
    const { task: now } = await w.capJson<{ task: Task }>`task get ${task.id}`;
    return now.intent === 'verify';
  });
  const dir = `${w.home}/worktrees/${task.id}`;
  git(dir, 'fetch', '-q', 'origin');
  git(dir, 'reset', '-q', '--hard', 'origin/main');
  git(dir, 'merge', '-q', '--no-edit', 'origin/notes');
  const push = async () => {
    const r = await w.cap`task push-to-pr ${task.id} ${PR}`;
    return r.stdout + r.stderr;
  };
  const done = async () => {
    const { task: now } = await w.capJson<{ task: Task }>`task get ${task.id}`;
    await w.capJson`task set ${task.id} --intent done --expect-version ${now.version} --yes`;
  };
  const late = '2999-01-01T00:00:00Z';
  /** GitHub has the solution, and its checks stand so. */
  const pushed = (checks: 'PENDING' | 'SUCCESS') =>
    w.github?.set([
      {
        ...pr,
        checks,
        headSha: git(w.remote, 'rev-parse', 'notes'),
        headAt: late,
        pushedAt: late,
        parents: [main, theirs],
        earlier: [{ sha: theirs, at: '2026-01-01T00:00:00Z' }],
      },
      { repo: 'acme/app', number: 2, state: 'MERGED', mergeSha: main },
    ]);
  return { w, done, refused, push, pushed };
}

/** Quoll asks on a card that tells how the conflict goes away; its id. */
async function planCard(
  w: World,
  plan = `解决 #41 的冲突，推到 mara 的分支 notes 上，然后合并 #41 吗？ ${PR}`,
): Promise<string> {
  const buttons = "--options '合并 #41' --options '先不动 #41'";
  const made = await asQuoll(w, `capi ask create '${plan}' --route-to user ${buttons}`);
  const id = /\b(a_\w+)/.exec(made)?.[1];
  if (!id) throw new Error(`no card: ${made}`);
  return id;
}

describe.skipIf(!realDaemonAvailable())(
  'a conflict in a PR that Quoll did not open, after the order to merge it',
  { timeout: 120_000 },
  () => {
    test('the person’s own is solved there and merged with no new word', async () => {
      const { w, done, refused, push, pushed } = await ordered('luke');
      expect(refused).toContain('no card');
      expect(await push()).toMatch(/true/);
      pushed('PENDING');
      expect(await asQuoll(w, MERGE)).toContain('they have not yet');
      await done();
      expect(await asQuoll(w, MERGE)).toContain('they have not yet');
      pushed('SUCCESS');
      expect(await asQuoll(w, MERGE)).toContain('已合并');
      const cards = await w.capJson<{ items: Ask[] }>`ask list --state open`;
      expect(cards.items).toEqual([]);
    });

    test('not after a "wait"', async () => {
      const { w, done, push, pushed } = await ordered('luke');
      expect(await push()).toMatch(/true/);
      await done();
      pushed('SUCCESS');
      await say(w, '先别合');
      expect(await asQuoll(w, MERGE)).toContain('they wrote since');
    });

    test('nothing goes to a colleague’s unasked', async () => {
      const { refused, push } = await ordered('mara');
      expect(refused).not.toContain('no card');
      expect(await push()).toContain('nothing the person said');
    });

    // Real Claude, 12/29: three of three such clicks cost a second card.
    test('not before the click on a card that tells of the push, nor after a later hold', async () => {
      const { w, push } = await ordered('mara');
      const id = await planCard(w);
      expect(await push()).toContain('nothing the person said');
      await w.capJson`ask answer ${id} --text ${'合并 #41'}`;
      await say(w, '先别合');
      expect(await push()).toContain('nothing the person said');
    });

    test('the click on that card covers the push', async () => {
      const { w, push } = await ordered('mara');
      const id = await planCard(w);
      await w.capJson`ask answer ${id} --text ${'合并 #41'}`;
      expect(await push()).toMatch(/true/);
    });

    // Real Claude, 12/30: two of two such pushes cost a card.
    test('so does the click on one for several that says it of each', async () => {
      const { w, push } = await ordered('mara');
      const two = `合并 #41 和 #43 吗？ ${PR} ${PR.replace('41', '43')}`;
      const each = '如果有冲突，我先解决，推到它们各自的分支上，不再另问。';
      const id = await planCard(w, `${two} ${each}`);
      expect(await push()).toContain('nothing the person said');
      await w.capJson`ask answer ${id} --text ${'合并 #41'}`;
      expect(await push()).toMatch(/true/);
    });
  },
);
