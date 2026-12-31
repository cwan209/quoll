// Real Claude, 12/29: two PRs, both green, were merged 25 s apart and broke main's tests together, unseen
// for 14 minutes. One that changes a file which came into main after its checks is tested with it first.
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr, Landed } from '../../../fake-gh/state.ts';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const URL = 'https://github.com/acme/app/pull/1';
const MERGE = `capi captain pr merge ${URL} --words '都合了吧'`;
const OLD = 'a'.repeat(40);

async function until(what: string, fn: () => Promise<boolean> | boolean): Promise<void> {
  const end = Date.now() + 40_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

const rows = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

const calls = (w: World, ...begin: string[]) =>
  (w.github?.calls() ?? []).filter((a) => begin.every((b, i) => a[i] === b)).length;

async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  await until(`"${text}" in the chat`, async () => (await rows(w)).some((m) => m.body === text));
}

/** Quoll runs `command` with its own identity; what came out. */
async function asQuoll(w: World, command: string): Promise<string> {
  const [script, out] = [join(w.home, 'order.sh'), join(w.home, 'order.out')];
  rmSync(out, { force: true });
  writeFileSync(`${script}.tmp`, `${command} >${out}.tmp 2>&1; mv ${out}.tmp ${out}\n`);
  renameSync(`${script}.tmp`, script);
  await until('the order', () => existsSync(out));
  return readFileSync(out, 'utf8');
}

const came = (minute: number, ...files: string[]): Landed => ({
  sha: String(minute).repeat(40),
  at: `2026-01-01T00:0${String(minute)}:00Z`,
  files,
});

/** Quoll's PR of `one.js` and `test.js`, green at 00:02, with `landed` in main, and "都合了吧". */
async function ordered(...landed: Landed[]) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', worker: 'pr-task', verifier: 'verify-pass' },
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
  await until(
    'the task to pass',
    async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent === 'done',
  );
  const at = '2026-01-01T00:02:00Z';
  const files = [{ filename: 'one.js' }, { filename: 'test.js' }];
  const pr: FakePr = {
    ...{ repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting' },
    ...{ headSha: OLD, headAt: at, pushedAt: at, checks: 'SUCCESS', files: { [OLD]: files } },
  };
  const show = async (now: Partial<FakePr>, all = landed) => {
    w.github?.set([{ ...pr, ...now }], { landed: all });
    await w.capJson`source poll gh-mine`;
  };
  /** As GitHub leaves it after merging main in. */
  const together = (checks: string, sha = `${OLD}2`, minute = 5) => {
    const when = `2026-01-01T00:0${String(minute)}:00Z`;
    return {
      ...{ headSha: sha, headAt: when, pushedAt: when, checks },
      ...{ parents: [sha.slice(0, -1), 'm'], files: { [sha]: files } },
      earlier: [{ sha: OLD, at }],
    };
  };
  await show({});
  await asQuoll(w, `capi captain say '还开着：${URL}'`);
  await say(w, '都合了吧');
  return { w, show, together, landed };
}

const updates = (w: World) => calls(w, 'api', '-X', 'PUT');
const merges = (w: World) => calls(w, 'pr', 'merge');

describe.skipIf(!realDaemonAvailable())(
  'a PR of a file that just came into main',
  { timeout: 120_000 },
  () => {
    test('is merged once its checks passed with that in it, with no card', async () => {
      const { w, show, together, landed } = await ordered(came(3, 'test.js', 'two.js'));
      const first = await asQuoll(w, MERGE);
      expect(first).toContain('changed test.js too');
      expect(first).toContain('one short line');
      expect(first).toContain('ask nothing');
      expect([updates(w), merges(w)]).toEqual([1, 0]);

      await show(together('PENDING'));
      expect(await asQuoll(w, MERGE)).toContain('its checks have passed, and they have not yet');
      await show(together('SUCCESS'));
      const passed = 'acme/app#1 have passed, and the person waits for that.';
      const news = async () =>
        (await rows(w)).filter((m) => m.kind === 'user_text' && m.body.includes(passed)).length;
      await until('the news that they passed', async () => (await news()) === 1);

      // A third one came in while they ran.
      await show(together('SUCCESS'), [...landed, came(6, 'one.js')]);
      expect(await asQuoll(w, MERGE)).toContain('changed one.js too');
      expect([updates(w), merges(w)]).toEqual([2, 0]);
      const again = together('SUCCESS', `${OLD}22`, 7);
      const known = { earlier: [{ sha: `${OLD}2`, at: '2026-01-01T00:05:00Z' }, ...again.earlier] };
      const all = [...landed, came(6, 'one.js')];
      await show({ ...again, ...known, checks: 'PENDING' }, all);
      await show({ ...again, ...known }, all);
      // Said once for the order, it was never merged (real Claude, 12/31).
      await until('the same news again', async () => (await news()) === 2);
      expect(await asQuoll(w, MERGE)).toContain('已合并');
      expect([updates(w), merges(w)]).toEqual([2, 1]);
      const cards = await w.capJson<{ items: Ask[] }>`ask list --state open`;
      expect(cards.items).toEqual([]);
    });

    test('other files, or what its checks knew, hold up nothing', async () => {
      const { w } = await ordered(came(1, 'test.js'), came(3, 'two.js'));
      expect(await asQuoll(w, MERGE)).toContain('已合并');
      expect([updates(w), merges(w)]).toEqual([0, 1]);
    });
  },
);
