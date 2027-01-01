// Exploratory test, 1/1: most companies want a colleague's approval, or the newest main in the branch.
// `gh` calls a PR without them "not mergeable", and Quoll was told to have a conflict solved.
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr } from '../../../fake-gh/state.ts';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

async function until(what: string, fn: () => Promise<boolean> | boolean): Promise<void> {
  const end = Date.now() + 30_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

const rows = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  await until(`"${text}" in the chat`, async () => (await rows(w)).some((m) => m.body === text));
}

/** A finished task's PR, the first one there. */
async function shipped(w: World): Promise<Partial<FakePr>> {
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Spacing --phase approved --brief hi --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  const prs = () => w.capJson<{ items: { url: string }[] }>`task prs ${task.id}`;
  await until('the PR', async () => (await prs()).items.length === 1);
  const headRef = branchOf(task);
  const git = ['-C', w.repo, 'rev-parse', headRef];
  return { headRef, headSha: execFileSync('git', git, { encoding: 'utf8' }).trim() };
}

/** The person's own PR #41, or #1 of a task, as `now` says, and "合了吧" in the chat. */
async function ordered(now: Partial<FakePr>, number: 1 | 41 = 41) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker: 'commit-task', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });
  const words = `#${String(number)} 合了吧`;
  const command = `capi captain pr merge https://github.com/acme/app/pull/${String(number)} --words '${words}'`;
  const file = (name: string) => join(w.home, name);
  const [loop, script, out] = [file('loop.sh'), file('order.sh'), file('order.out')];
  // It ends with the world, whose home goes away.
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await say(w, `RUN nohup sh ${loop} >/dev/null 2>&1 &`);
  const merge = async (more = '') => {
    rmSync(out, { force: true });
    writeFileSync(`${script}.tmp`, `${command}${more} >${out}.tmp 2>&1; mv ${out}.tmp ${out}\n`);
    renameSync(`${script}.tmp`, script);
    await until('the order', () => existsSync(out));
    return readFileSync(out, 'utf8');
  };
  await w.capJson`source add gh-mine --kind github-pr`;
  const made = number === 1 ? await shipped(w) : {};
  const show = async (pr: Partial<FakePr>) => {
    w.github?.set([{ repo: 'acme/app', number, title: 'Spacing', ...made, ...pr }]);
    await w.capJson`source poll gh-mine`;
  };
  await show(now);
  await say(w, words);
  const told = (what: string) =>
    until('the news', async () =>
      (await rows(w)).some((m) => m.body.includes(what) && m.body.includes(words)),
    );
  const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
  return { w, merge, show, told, cards };
}

describe.skipIf(!realDaemonAvailable())(
  'an order to merge what a rule of the repository holds back',
  { timeout: 120_000 },
  () => {
    test.each([
      ['with checks', 'SUCCESS', 'The checks of acme/app#41 have passed'],
      ['without any', null, 'acme/app#41 is approved'],
    ] as const)('is carried out once a colleague approved it, %s', async (_, checks, news) => {
      const { merge, show, told, cards } = await ordered({
        checks,
        reviewDecision: 'REVIEW_REQUIRED',
      });
      const refused = await merge();
      expect(refused).toContain("wants a colleague's approval first");
      expect(refused).not.toContain('conflict solved');
      await show({ checks, reviewDecision: 'APPROVED' });
      await told(news);
      expect(await merge()).toContain('已合并');
      expect(await cards()).toEqual([]);
    });

    test('is carried out once the newest main is in it and its checks have passed', async () => {
      const head = 'a'.repeat(40);
      const { merge, show, told, cards } = await ordered({
        checks: 'SUCCESS',
        headSha: head,
        behind: true,
      });
      const refused = await merge();
      expect(refused).toContain('only with the newest main in it');
      expect(refused).not.toContain('conflict solved');
      await show({ checks: 'SUCCESS', headSha: `${head}2` });
      await told('The checks of acme/app#41 have passed');
      expect(await merge()).toContain('已合并');
      expect(await cards()).toEqual([]);
    });

    test('is carried out once the checks passed that even "now" has to wait for', async () => {
      const { merge, show, told, cards } = await ordered({ checks: 'PENDING', mustPass: true });
      expect(await merge(' --anyway')).toContain('this repository waits for them');
      await show({ checks: 'SUCCESS', mustPass: true });
      await told('The checks of acme/app#41 have passed');
      expect(await merge()).toContain('已合并');
      expect(await cards()).toEqual([]);
    });

    // "Skipped" reads as passed: it was merged a second after it was ready, with no check ever run.
    test('waits for checks that run only once it is no draft', async () => {
      const draft = { checks: 'SKIPPED', checksOnceReady: true, draft: true } as const;
      const { w, merge, show, told, cards } = await ordered(draft, 1);
      const did = (what: string) =>
        (w.github?.calls() ?? []).filter((a) => a[0] === 'pr' && a[1] === what).length;
      expect(await merge()).toContain('its checks run');
      expect([did('ready'), did('merge')]).toEqual([1, 0]);
      await show({ checks: 'PENDING' });
      await show({ checks: 'SUCCESS' });
      await told('The checks of acme/app#1 have passed');
      expect(await merge()).toContain('已合并');
      expect([did('ready'), did('merge')]).toEqual([1, 1]);
      expect(await cards()).toEqual([]);
    });
  },
);
