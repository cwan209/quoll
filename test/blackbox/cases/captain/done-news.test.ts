// Real use 12/23: half of Captain's "done" messages ended on "its checks still run", and when they
// had passed nobody said so. The news waits for the checks, and only then.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { CaptainMessage, Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr } from '../../../fake-gh/state.ts';
import { branchOf, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

/** A task whose PR is open, in a repository with or without checks. */
async function delivered(
  checks: boolean,
  checkoutBehind = false,
  ofAPlan = false,
  captain = 'captain',
  slowPush = false,
) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain, worker: 'commit-task', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });
  const gh = w.github;
  if (gh === null) throw new Error('no fake GitHub');
  if (checks) {
    mkdirSync(join(w.repo, '.github/workflows'), { recursive: true });
    writeFileSync(join(w.repo, '.github/workflows/ci.yml'), 'on: push\n');
    const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...args]);
    git('add', '.github');
    git('-c', 'user.name=x', '-c', 'user.email=x@example.com', 'commit', '-qm', 'Add CI');
    git('push', '-q', 'origin', 'HEAD:main');
    if (checkoutBehind) git('reset', '-q', '--hard', 'HEAD~1');
  }
  const wait = join(w.repo, '.git/wait');
  if (slowPush) {
    writeFileSync(wait, '');
    const hook = `#!/bin/sh\ntouch "${wait}.began"\nwhile [ -e "${wait}" ]; do sleep 0.2; done\n`;
    mkdirSync(join(w.repo, '.git/hooks'), { recursive: true });
    writeFileSync(join(w.repo, '.git/hooks/pre-push'), hook, { mode: 0o755 });
  }
  await w.capJson`captain send ${'hello'}`;
  await w.capJson`source add gh-mine --kind github-pr`;
  gh.set([]);
  await w.capJson`source poll gh-mine`;
  const greeting = ['task', 'new', 'Greeting', '--phase', 'approved', '--brief', 'hi'];
  greeting.push('--acceptance', 'ok', '--json');
  if (ofAPlan) {
    const { task: whole } = await w.capJson<{
      task: Task;
    }>`task new Shop --phase approved --brief go --acceptance ok --pr-per-subtask`;
    greeting.push('--parent', whole.id);
    // Still to be made: the PR of the last part waits for the check of the whole.
    await w.capJson`task new Mail --parent ${whole.id} --phase approved --brief go --acceptance ok`;
  }
  const made = JSON.parse((await w.capArgv(greeting)).stdout) as { data: { task: Task } };
  const { task } = made.data;
  const commit = (ref: string) =>
    execFileSync('git', ['-C', w.repo, 'rev-parse', ref], { encoding: 'utf8' }).trim();
  const look = async (
    checks: string,
    at: 'pushed' | 'before' = 'pushed',
    state: 'OPEN' | 'MERGED' = 'OPEN',
    comments: FakePr['comments'] = [],
    draft = false,
  ) => {
    const headRef = branchOf(task);
    const headSha = commit(at === 'pushed' ? headRef : 'main');
    gh.set([{ repo: 'acme/app', number: 1, headRef, headSha, checks, state, comments, draft }]);
    await w.capJson`source poll gh-mine`;
  };
  await w.capJson`run start ${task.id}`;
  const opened = () =>
    until('the PR', () =>
      Promise.resolve(gh.calls().some((a) => a[0] === 'pr' && a[1] === 'create')),
    );
  if (!slowPush) await opened();
  else await until('the push', () => Promise.resolve(existsSync(`${wait}.began`)));
  await until('the task to be done', async () => (await node(w, task.id)).intent === 'done');
  if (!slowPush) await look('PENDING');
  const push = async () => {
    rmSync(wait);
    await opened();
  };
  const says = ofAPlan ? 'its own PR is open' : 'is now done';
  const news = async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history`).items
      .filter((m) => m.origin === 'agent' && m.kind === 'user_text')
      .map((m) => m.body)
      .filter((b) => b.includes('"Greeting"') && b.includes(says));
  return { w, task, look, news, push };
}

describe.skipIf(!realDaemonAvailable())(
  'the news that a task is done',
  { timeout: 120_000 },
  () => {
    test('comes together with the result of the checks', async () => {
      const { look, news } = await delivered(true);
      expect(await news()).toEqual([]);
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('The checks of its PR passed: https://github.com/');
    });

    // Exploratory test, 1/1: "Quoll goes on trying by itself", and then not a word once it was there.
    test.each([true, false])('tells a PR that came after the news (checks: %s)', async (checks) => {
      const { w, look, news, push } = await delivered(checks, false, false, 'captain', true);
      await w.clock.advance('11m');
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('not there yet');
      await push();
      await look(checks ? 'SUCCESS' : '');
      await until('the PR in the news', async () => (await news()).length > 1);
      expect((await news())[1]).toContain('is open now');
      await w.clock.advance('1m');
      await new Promise((r) => setTimeout(r, 6000));
      expect(await news()).toHaveLength(2);
    });

    // Real Claude, 1/1: three times "done; I do not see its PR yet", up to 33 s before it was there.
    test.each([true, false])('waits for a slow push (checks: %s)', async (checks) => {
      const { w, look, news, push } = await delivered(checks, false, false, 'captain', true);
      await w.clock.advance('1m');
      // Longer than the news takes to come.
      await new Promise((r) => setTimeout(r, 7000));
      expect(await news()).toEqual([]);
      await push();
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect(await news()).toHaveLength(1);
      expect((await news())[0]).not.toContain('not there yet');
    });

    // Exploratory test, 1/1: GitHub adds up checks that were all skipped to "passed".
    test('does not say that the checks of a draft passed when all were skipped', async () => {
      const { look, news } = await delivered(true);
      await look('SKIPPED', 'pushed', 'OPEN', [], true);
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('No check has run on its PR');
    });

    // Luke, 12/31: "does quoll report with the output?" It named neither the page's picture nor the file.
    test('names the picture and the document that the task left', async () => {
      const { w, task, look, news } = await delivered(true);
      const { items } = await w.capJson<{ items: Run[] }>`run list --task-id ${task.id}`;
      const worker = items.find((r) => r.role === 'worker');
      if (worker === undefined) throw new Error('no worker ran');
      const shots = join(w.home, 'artifacts/browser/shots', worker.id);
      mkdirSync(shots, { recursive: true });
      const picture = join(shots, 'b_1-1280x900-1-now.png');
      writeFileSync(picture, 'png');
      const { path } = await w.capJson<{ path: string }>`code dir --task-id ${task.id}`;
      writeFileSync(join(path, 'REPORT.md'), '# Report\n');
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      const [first] = await news();
      expect(first).toContain(`: ${picture}\n`);
      expect(first).toContain(`\n- file: ${join(path, 'REPORT.md')}\n`);
    });

    // Luke, 1/2: what the agent decided by itself stands with the PR, not in a page opened after the merge.
    test('names what was decided without the person', async () => {
      const { w, task, look, news } = await delivered(true);
      const { path } = await w.capJson<{ path: string }>`code dir --task-id ${task.id}`;
      const changed = ['-C', path, 'diff', '--name-only', 'origin/main...HEAD'];
      const [file] = execFileSync('git', changed, { encoding: 'utf8' }).split('\n');
      const choice = `${String(file)}:1 | vouchers never expire | after a year`;
      await w.capJson`task choices ${task.id} --choices ${choice}`;
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('"vouchers never expire" (or: "after a year")');
    });

    // Real Claude, 12/29: the answer to "37 那个冲突你解决吧" waited 47 s for other news.
    test('comes after the answer the person waits for', async () => {
      const { w, look, news } = await delivered(true, false, false, 'captain-exec');
      await w.capJson`captain send ${'RUN sleep 12'}`;
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      const all = (await w.capJson<{ items: CaptainMessage[] }>`captain history`).items;
      const at = (body: string) => all.find((m) => m.body.includes(body))?.createdAt ?? '';
      expect(at('ran it')).not.toBe('');
      expect(at('ran it') < at('The checks of its PR passed')).toBe(true);
    });

    // Real Claude, 12/31: back after a while they read that #810 was new, and not that #900 and #901 were.
    test('names the list that the person has not answered', async () => {
      const { w, look, news } = await delivered(true, false, false, 'captain-exec');
      const history = async () =>
        (await w.capJson<{ items: CaptainMessage[] }>`captain history`).items;
      const list = "(sleep 8; capi captain say --pr-list 'New: #900') >/dev/null 2>&1 &";
      await w.capJson`captain send ${`RUN ${list}`}`;
      const listed = (m: CaptainMessage) => m.body.startsWith('pr-list ');
      await until('the list', async () => (await history()).some(listed));
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('may have read none of them:\n- New: #900\n');
    });

    // Real Claude, 12/28: "one PR waits for you, its CI still runs", and 79 s later that it can go.
    test('the PR of a part is told of once its checks have passed', async () => {
      const { look, news } = await delivered(true, false, true);
      // Longer than the news takes to come.
      await new Promise((r) => setTimeout(r, 7000));
      expect(await news()).toEqual([]);
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect(await news()).toHaveLength(1);
      expect((await news())[0]).toContain('The checks of its PR passed: https://github.com/');
    });

    // Real Claude, 12/25: a colleague's three comments were worked in, nobody answered them on GitHub,
    // and the person was not told.
    test('says that comments on the PR have no answer, until there is one', async () => {
      const kim = { id: 1, author: 'kim', association: 'MEMBER', at: '2026-12-25T12:00:00Z' };
      const review = { ...kim, body: 'What about an old cursor?', review: 'COMMENTED' };
      const asked = await delivered(true);
      await asked.look('SUCCESS', 'pushed', 'OPEN', [review]);
      await until('the news', async () => (await asked.news()).length > 0);
      expect((await asked.news())[0]).toContain('1 comment by @kim on https://github.com/');

      const own = { id: 2, author: 'luke', body: 'It gives 422 now.', at: '2026-12-25T13:00:00Z' };
      const answered = await delivered(true);
      await answered.look('SUCCESS', 'pushed', 'OPEN', [review, own]);
      await until('the news', async () => (await answered.news()).length > 0);
      expect((await answered.news())[0]).not.toContain('no answer on GitHub');
    });

    test('does not take the result of an older commit for it', async () => {
      const { look, news } = await delivered(true);
      await look('SUCCESS', 'before');
      // Longer than the news takes to come.
      await new Promise((r) => setTimeout(r, 7000));
      expect(await news()).toEqual([]);
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('The checks of its PR passed');
    });

    test('waits for the next PR when an older one of the task was merged', async () => {
      const { look, news } = await delivered(true);
      await look('SUCCESS', 'before', 'MERGED');
      await new Promise((r) => setTimeout(r, 7000));
      expect(await news()).toEqual([]);
    });

    test('comes after a while without one, and once more when they have passed', async () => {
      const { w, look, news } = await delivered(true);
      await w.clock.advance('11m');
      await until('the news', async () => (await news()).length === 1);
      expect((await news())[0]).toContain('still run');
      await look('SUCCESS');
      await until('the rest', async () => (await news()).length === 2);
      expect((await news()).some((b) => b.includes('have passed; you told'))).toBe(true);
    });

    test("waits also when the person's checkout has no workflow yet", async () => {
      const { look, news } = await delivered(true, true);
      expect(await news()).toEqual([]);
      await look('SUCCESS');
      await until('the news', async () => (await news()).length > 0);
      expect((await news())[0]).toContain('The checks of its PR passed');
    });

    test('does not wait in a repository without checks', async () => {
      const { news } = await delivered(false);
      await until('the news', async () => (await news()).length === 1);
      expect((await news())[0]).not.toContain('checks');
    });
  },
);
