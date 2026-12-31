// Luke 12/28: a conflict that shows only after "merge them all" is solved, and then the PR is merged with
// no new word: one that Quoll opened, checked again and green, with nothing in it but the solution.
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr, Landed } from '../../../fake-gh/state.ts';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const URL = 'https://github.com/acme/app/pull/1';
const MERGE = `capi captain pr merge ${URL} --words '都合了吧'`;

async function until(what: string, fn: () => Promise<boolean> | boolean): Promise<void> {
  const end = Date.now() + 40_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

const rows = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

const merges = (w: World) =>
  (w.github?.calls() ?? []).filter((a) => a[0] === 'pr' && a[1] === 'merge').length;

async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  await until(`"${text}" in the chat`, async () => (await rows(w)).some((m) => m.body === text));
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

/** A finished task with a PR, "都合了吧" said of it, and then main has a change it conflicts with. */
async function ordered(before?: string) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker: 'solve-main', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });
  const [loop, script] = [join(w.home, 'loop.sh'), join(w.home, 'order.sh')];
  // It ends with the world, whose home goes away.
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await say(w, `RUN nohup sh ${loop} >/dev/null 2>&1 &`);
  await w.capJson`source add gh-mine --kind github-pr`;
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Greeting --phase approved --brief hi --acceptance ok`;
  await w.capJson`run start ${task.id}`;
  const done = async () =>
    (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent === 'done';
  await until('the task to pass', done);
  await until('the PR', async () =>
    (await w.capJson<{ items: { ref: string }[] }>`artifact list --task-id ${task.id}`).items.some(
      (a) => a.ref === URL,
    ),
  );

  const hub = join(w.home, '..', 'hub');
  execFileSync('git', ['clone', '-q', w.remote, hub]);
  const git = (...args: string[]) =>
    execFileSync('git', ['-C', hub, '-c', 'user.name=h', '-c', 'user.email=h@x.com', ...args], {
      encoding: 'utf8',
    }).trim();
  const head = () => {
    git('fetch', '-q');
    return git('rev-parse', `origin/${branchOf(task)}`);
  };
  const old = head();
  const pr: FakePr = { repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting' };
  const show = async (now: Partial<FakePr>, others: FakePr[] = [], landed: Landed[] = []) => {
    w.github?.set([{ ...pr, ...now }, ...others], { landed });
    await w.capJson`source poll gh-mine`;
  };
  await show({ headSha: old, checks: 'SUCCESS' });
  await asQuoll(w, `capi captain say '还开着：${URL}'`);
  if (before !== undefined) await say(w, before);
  await say(w, '都合了吧');

  writeFileSync(join(hub, `${task.id}.txt`), 'theirs\n');
  git('add', '-A');
  git('commit', '-qm', 'Theirs (#2)');
  git('push', '-q', 'origin', 'HEAD:main');
  const main = git('rev-parse', 'HEAD');
  const conflicts = () => show({ headSha: old, checks: 'SUCCESS', mergeable: 'CONFLICTING' });
  const solved = async () => {
    await until('the solution', () => head() !== old);
    await until('its check', done);
  };
  const late = '2999-01-01T00:00:00Z';
  const seen = { sha: old, at: '2026-01-01T00:00:00Z' };
  const landed: FakePr[] = [{ repo: 'acme/app', number: 2, state: 'MERGED', mergeSha: main }];
  /** GitHub has the solution, and `now` besides. */
  const pushed = (now: Partial<FakePr>, onMain?: Landed[]) =>
    show(
      {
        headSha: head(),
        headAt: late,
        pushedAt: late,
        parents: [old, main],
        earlier: [seen],
        ...now,
      },
      landed,
      onMain,
    );
  const merge = async () => {
    let out = '';
    await until('the check to end', async () => {
      out = await asQuoll(w, MERGE);
      return !out.includes('is not done and checked');
    });
    return out;
  };
  return { w, head, conflicts, solved, pushed, merge, late, main, seen };
}

describe.skipIf(!realDaemonAvailable())(
  'a conflict found after the order to merge',
  { timeout: 120_000 },
  () => {
    test('is solved, and the PR merged with no new word once it is checked and green', async () => {
      const { w, conflicts, solved, pushed, merge } = await ordered();
      await conflicts();
      const refused = await asQuoll(w, MERGE);
      expect(refused).toContain('not mergeable');
      expect(refused).toContain('on no card');
      await solved();
      const news = async () =>
        (await rows(w)).some((m) => m.origin === 'agent' && m.body.includes(MERGE));
      await until('the news that says to merge it', news);

      await pushed({ checks: 'PENDING' });
      expect(await merge()).toContain('its checks have passed, and they have not yet');
      const before = merges(w);
      await pushed({ checks: 'SUCCESS' });
      expect(await merge()).toContain('已合并');
      expect(merges(w)).toBe(before + 1);
      const cards = await w.capJson<{ items: Ask[] }>`ask list --state open`;
      expect(cards.items).toEqual([]);
    });

    // Real Claude, 12/31: a card asked about the commit that Quoll itself had made by putting main in.
    test('and again tested together with what came into main after it', async () => {
      const { w, head, conflicts, solved, pushed, merge, main, seen } = await ordered();
      await conflicts();
      await asQuoll(w, MERGE);
      await solved();
      const [solution, made] = [head(), new Date().toISOString()];
      const at = { headAt: made, pushedAt: made };
      const files = [{ filename: 'one.js' }];
      const later = new Date(Date.now() + 1000).toISOString();
      const third = { sha: '3'.repeat(40), at: later, files: ['one.js'] };
      await pushed({ ...at, checks: 'SUCCESS', files: { [solution]: files } }, [third]);
      expect(await merge()).toContain('changed one.js too');
      const before = merges(w);
      const under = { sha: solution, at: made, parents: [seen.sha, main] };
      const together = `${solution}2`;
      await pushed({
        ...{ headAt: later, pushedAt: later, checks: 'SUCCESS', headSha: together },
        ...{ parents: [solution, third.sha], earlier: [under, seen], files: { [together]: files } },
      });
      expect(await merge()).toContain('已合并');
      expect(merges(w)).toBe(before + 1);
    });

    test('also when nobody tried to merge while it conflicted', async () => {
      const { conflicts, solved, pushed, merge } = await ordered();
      await conflicts();
      await solved();
      await pushed({ checks: 'SUCCESS' });
      expect(await merge()).toContain('已合并');
    });

    test('a solution made before the order and pushed after it needs no new word', async () => {
      const { w, conflicts, solved, pushed, merge } = await ordered();
      await conflicts();
      await asQuoll(w, MERGE);
      await solved();
      await pushed({ checks: 'SUCCESS', headAt: '2026-01-02T00:00:00Z' });
      expect(await merge()).toContain('已合并');
    });

    // Real Claude, 12/28: "its checks have passed, do what else they asked for", two minutes after a "wait".
    test('is not brought up again when it is green after a "wait"', async () => {
      const { w, conflicts, solved, pushed, merge } = await ordered();
      await conflicts();
      await asQuoll(w, MERGE);
      await solved();
      await pushed({ checks: 'PENDING' });
      await say(w, '先别合');
      await pushed({ checks: 'SUCCESS' });
      // Without the "wait" it is told after 15 s of quiet, and it looks every 5 s.
      await new Promise((r) => setTimeout(r, 25_000));
      const asked = (await rows(w)).filter((m) => m.body.includes('and the person waits for that'));
      expect(asked).toEqual([]);
      expect(await merge()).toContain('they wrote since');
    });

    test('is asked about when they wanted a say before the order', async () => {
      const { w, conflicts, solved, pushed, merge } = await ordered('有冲突先问我');
      await conflicts();
      expect(await asQuoll(w, MERGE)).not.toContain('on no card');
      await solved();
      await pushed({ checks: 'SUCCESS' });
      const before = merges(w);
      expect(await merge()).toContain('after the person');
      expect(merges(w)).toBe(before);
    });

    // Real Claude, 12/31: said of another page two hours before, and it cost a card.
    test('is not held up by a word about the conflict of other work', async () => {
      const other = '客户详情页';
      const { w, conflicts, solved, pushed, merge } = await ordered(
        `${other}那个冲突先停一下，我想再想想要不要这页`,
      );
      await w.capJson`task new ${other} --phase approved --brief hi --acceptance ok`;
      await conflicts();
      expect(await asQuoll(w, MERGE)).toContain('on no card');
      await solved();
      await pushed({ checks: 'SUCCESS' });
      expect(await merge()).toContain('已合并');
    });

    test('is not covered with other work in it, nor after a "wait"', async () => {
      const { w, head, conflicts, solved, pushed, merge, late, main, seen } = await ordered();
      await conflicts();
      await asQuoll(w, MERGE);
      await solved();
      const before = merges(w);
      const under = { sha: head(), at: late, parents: [seen.sha, main] };
      const more = { headSha: 'f'.repeat(40), parents: [head()], earlier: [under, seen] };
      await pushed({ checks: 'SUCCESS', ...more });
      expect(await merge()).toContain('after the person');
      await pushed({ checks: 'SUCCESS' });
      await say(w, '先别合');
      expect(await merge()).toContain('they wrote since');
      expect(merges(w)).toBe(before);
    });
  },
);
