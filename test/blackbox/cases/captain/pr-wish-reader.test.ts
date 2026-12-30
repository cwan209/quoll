// Real Claude, 12/29: "#50 进，over 首字母大写一下" was made, and a card asked whether it may go into #50. A
// small model reads such words first; the daemon checks that they are the person's.
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

const dir = mkdtempSync(join(tmpdir(), 'wish-reader-'));
afterEach(closeAllWorlds);
afterAll(() => {
  rmSync(dir, { recursive: true, force: true });
});
const [answer, asked] = [join(dir, 'answer.json'), join(dir, 'asked')];
/** While it is there, the model goes on reading. */
const slow = join(dir, 'slow');
const PR = 'https://github.com/acme/app/pull/41';

/** A `claude` that says what `reads` wrote last, and keeps every question. */
function model(): string {
  const file = join(dir, 'claude');
  writeFileSync(
    file,
    `#!/bin/sh\ncat >> ${asked}\necho '=== end' >> ${asked}\nwhile [ -e ${slow} ]; do sleep 0.1; done\ncat ${answer}\n`,
  );
  chmodSync(file, 0o755);
  return file;
}

function reads(say: 'yes' | 'no', quote: string): void {
  const result = JSON.stringify({ why: 'w', say, quote });
  writeFileSync(answer, JSON.stringify({ is_error: false, result }));
}

const questions = () =>
  existsSync(asked) ? readFileSync(asked, 'utf8').split('=== end\n').slice(0, -1) : [];

async function until(what: string, fn: () => Promise<boolean>): Promise<void> {
  const end = Date.now() + 30_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  await until(`"${text}" in the chat`, async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some(
      (m) => m.body === text,
    ),
  );
}

const who = ['-c', 'user.name=me', '-c', 'user.email=me@example.com'];
const git = (at: string, ...args: string[]) =>
  execFileSync('git', ['-C', at, ...who, ...args], { encoding: 'utf8' }).trim();

/** The person's own open PR #41, from the branch `over`. */
async function withPr(checks: string, worker = 'commit-once'): Promise<World> {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker },
    env: {
      CAPTAIN_AUTO_VERIFY: '1',
      CAPTAIN_AUTO_PR: '1',
      CAPTAIN_MERGE_READER: '1',
      CAPTAIN_CLAUDE_PATH: model(),
    },
  });
  git(w.repo, 'checkout', '-q', '-b', 'over', 'main');
  writeFileSync(join(w.repo, 'over.md'), 'over\n');
  git(w.repo, 'add', 'over.md');
  git(w.repo, 'commit', '-qm', 'Over');
  git(w.repo, 'push', '-q', 'origin', 'over');
  git(w.repo, 'checkout', '-q', 'main');
  const pr = { repo: 'acme/app', number: 41, title: 'Past evenings', headRef: 'over', checks };
  w.github?.set([pr]);
  return w;
}

/** A task for #41 whose worker is through, with that PR's branch merged in. */
async function worked(w: World): Promise<{ task: Task; tree: string }> {
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Over --phase approved --brief ${`Write Over in ${PR}`} --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  await until(
    'the work',
    async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent === 'verify',
  );
  const tree = `${w.home}/worktrees/${task.id}`;
  git(tree, 'fetch', '-q', 'origin');
  git(tree, 'merge', '-q', '--no-edit', 'origin/over');
  return { task, tree };
}

describe.skipIf(!realDaemonAvailable())('a change in new words', { timeout: 120_000 }, () => {
  test("goes into the person's own PR once a model read that they want it there", async () => {
    const w = await withPr('SUCCESS');
    await say(w, `${PR} 这个是我的`);
    const words = '#41 进，over 首字母大写一下';
    await say(w, words);
    const { task, tree } = await worked(w);
    const push = async () => {
      const r = await w.cap`task push-to-pr ${task.id} ${PR}`;
      return r.stdout + r.stderr;
    };

    reads('no', '');
    expect(await push()).toContain('nothing the person said');
    expect(await push()).toContain('nothing the person said');
    expect(questions()).toHaveLength(1);
    expect(questions()[0]).toContain('# The PR\n#41 Past evenings\n');
    expect(questions()[0]).toContain(`PERSON: ${words}\n`);

    // Work below it is a part of the change.
    await w.capJson`task new Bigger --parent ${task.id} --brief ${'With a capital O'} --acceptance ok`;
    await say(w, '辛苦了');
    reads('yes', '推到 #41');
    expect(await push()).toContain('nothing the person said');
    expect(questions().at(-1)).toContain('A part of it: Bigger\n  With a capital O\n');
    await say(w, '不急');
    reads('yes', 'over 首字母大写一下');
    expect(await push()).toContain('over');
    expect(git(w.remote, 'rev-parse', 'over')).toBe(git(tree, 'rev-parse', 'HEAD'));
  });

  // Real Claude, 12/30: four tasks, four cards, though Quoll had asked about these very PRs.
  test('"mend it, then merge" is about the PRs in the question it answers', async () => {
    rmSync(asked, { force: true });
    const w = await withPr('FAILURE');
    await say(w, '夜校的 41 合了吧');
    const question = `夜校的 [#41](${PR}) 还没合并：检查没通过（lint）。照样合并吗？`;
    await say(w, `RUN capi captain say '${question}'`);
    await until('the question', async () =>
      (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some(
        (m) => m.body === question,
      ),
    );
    await say(w, '改一下再合');
    const { task, tree } = await worked(w);
    const r = await w.cap`task push-to-pr ${task.id} ${PR}`;
    expect(r.stdout + r.stderr).toContain('over');
    expect(git(w.remote, 'rev-parse', 'over')).toBe(git(tree, 'rev-parse', 'HEAD'));
    expect(questions()).toHaveLength(0);
  });

  // Real Claude, 12/30: a card asked "may I push to #349" for each of these.
  test('nor is it asked when they say themselves that its checks failed', async () => {
    rmSync(asked, { force: true });
    const w = await withPr('FAILURE');
    await say(w, `${PR} 这个是我的`);
    // The #41 of another repository, which is merged by now: "361 检查没过吧" was taken for such a one.
    const shop = { repo: 'acme/shop', number: 41, title: 'Beads', checks: 'SUCCESS' };
    const mine = { repo: 'acme/app', number: 41, title: 'Past evenings', headRef: 'over' };
    await w.capJson`source add gh-mine --kind github-pr`;
    for (const state of ['OPEN', 'MERGED'] as const) {
      w.github?.set([
        { ...mine, checks: 'FAILURE' },
        { ...shop, state },
      ]);
      await w.capJson`source poll gh-mine`;
    }
    await say(w, `${PR.replace('app', 'shop')} 合了，谢谢`);
    await say(w, '41 检查没过吧，改一下，好了告诉我');
    const { task, tree } = await worked(w);
    await say(w, '辛苦了');
    const r = await w.cap`task push-to-pr ${task.id} ${PR}`;
    expect(r.stdout + r.stderr).toContain('over');
    expect(git(w.remote, 'rev-parse', 'over')).toBe(git(tree, 'rev-parse', 'HEAD'));
    expect(questions()).toHaveLength(0);
  });

  // Real Claude, 12/30: on the PR for 3 min before they saw it, after "改好先给我看".
  // "改好我过一眼" was pushed at once (exploratory testing, 12/30).
  test.each(['改好先给我看', '改好我过一眼'])('"%s" waits for their yes', async (first) => {
    rmSync(asked, { force: true });
    const w = await withPr('FAILURE');
    await say(w, `${PR} 这个是我的`);
    await say(w, `#41 能进，不过标题先改短，${first}`);
    const { task, tree } = await worked(w);
    const push = async () => {
      const r = await w.cap`task push-to-pr ${task.id} ${PR}`;
      return r.stdout + r.stderr;
    };
    reads('no', '');
    expect(await push()).toContain('nothing the person said');
    expect(questions()).toHaveLength(1);
    await say(w, '41 这句可以，推吧');
    reads('yes', '41 这句可以，推吧');
    // What they write while the model reads counts too.
    writeFileSync(slow, '');
    const late = push();
    await until('the question', async () => Promise.resolve(questions().length === 2));
    await say(w, '等等，我再想想');
    rmSync(slow);
    expect(await late).toContain('nothing the person said');
    expect(await push()).toContain('over');
    expect(git(w.remote, 'rev-parse', 'over')).toBe(git(tree, 'rev-parse', 'HEAD'));
  });

  // Real Claude, 12/30: passed on to the worker, the push was refused by Claude Code, and the card had to be clicked.
  test('a yes to the push in the chat is carried out by Quoll, and closes the card', async () => {
    const w = await withPr('SUCCESS', 'commits-then-asks');
    await say(w, `${PR} 改一下，改好先给我看`);
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Over --phase approved --brief ${`Write Over in ${PR}`} --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const cards = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list --task-id ${task.id}`).items
        .filter((a) => a.kind === 'question')
        .sort((a, b) => a.body.localeCompare(b.body));
    await until('both cards', async () => (await cards()).length === 2);
    reads('yes', '这句可以，推吧');
    await say(w, `这句可以，推吧\n> RUN capi task push-to-pr ${task.id} ${PR}`);
    const [push, colour] = await (async () => {
      await until('the push', async () => (await cards())[0]?.state === 'dismissed');
      return cards();
    })();
    const tree = `${w.home}/worktrees/${task.id}`;
    expect(git(w.remote, 'rev-parse', 'over')).toBe(git(tree, 'rev-parse', 'HEAD'));
    expect(push?.closeReason).toMatch(/last words in the chat: .*"这句可以，推吧/);
    const past = await w.capJson`task history ${task.id}`;
    expect(JSON.stringify(past)).toContain('nothing is left to push');
    expect(colour?.state).toBe('open');
  });
});
