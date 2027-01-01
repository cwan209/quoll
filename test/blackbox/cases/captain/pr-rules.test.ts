// Exploratory test, 1/1: most companies want a colleague's approval, or the newest main in the branch.
// `gh` calls a PR without them "not mergeable", and Quoll was told to have a conflict solved.
import type { Ask, CaptainMessage } from '@captain/protocol';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import type { FakePr } from '../../../fake-gh/state.ts';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const URL = 'https://github.com/acme/app/pull/41';
const MERGE = `capi captain pr merge ${URL} --words '#41 合了吧'`;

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

/** The person's own PR #41 as `now` says, and "#41 合了吧" in the chat. */
async function ordered(now: Partial<FakePr>) {
  const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
  const file = (name: string) => join(w.home, name);
  const [loop, script, out] = [file('loop.sh'), file('order.sh'), file('order.out')];
  // It ends with the world, whose home goes away.
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await say(w, `RUN nohup sh ${loop} >/dev/null 2>&1 &`);
  const merge = async () => {
    rmSync(out, { force: true });
    writeFileSync(`${script}.tmp`, `${MERGE} >${out}.tmp 2>&1; mv ${out}.tmp ${out}\n`);
    renameSync(`${script}.tmp`, script);
    await until('the order', () => existsSync(out));
    return readFileSync(out, 'utf8');
  };
  await w.capJson`source add gh-mine --kind github-pr`;
  const show = async (pr: Partial<FakePr>) => {
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', ...pr }]);
    await w.capJson`source poll gh-mine`;
  };
  await show(now);
  await say(w, '#41 合了吧');
  const told = (what: string) =>
    until('the news', async () =>
      (await rows(w)).some((m) => m.body.includes(what) && m.body.includes('#41 合了吧')),
    );
  const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
  return { merge, show, told, cards };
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
  },
);
