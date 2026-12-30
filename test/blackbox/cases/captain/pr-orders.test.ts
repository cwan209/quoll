// Luke 12/24: "Surely you don't need opus to just approve a pr". One thing the person asks for on a
// PR is done by Captain through the daemon, which checks the person's own words itself.
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { writeFileSync, existsSync, readFileSync, renameSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const PR = 'https://github.com/acme/app/pull/41';
const STACKED = 'https://github.com/acme/app/pull/42';

const writes = (w: World) =>
  (w.github?.calls() ?? []).filter(
    (a) => a[0] === 'pr' && !['view', 'list', 'diff'].includes(a[1] ?? ''),
  );

const rows = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

async function until(what: string, fn: () => Promise<boolean> | boolean): Promise<void> {
  const end = Date.now() + 30_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

/** Says something to Captain and waits until Captain has read it. */
async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  await until(`"${text}" in the chat`, async () => (await rows(w)).some((m) => m.body === text));
}

/**
 * Captain runs `command` with its own identity; what came out. A loop it started before
 * runs it: a "RUN …" sent now would itself be a message of the person after their order.
 */
async function asCaptain(w: World, command: string): Promise<string> {
  const [script, out] = [join(w.home, 'order.sh'), join(w.home, 'order.out')];
  rmSync(out, { force: true });
  writeFileSync(`${script}.tmp`, `${command} >${out}.tmp 2>&1; mv ${out}.tmp ${out}\n`);
  renameSync(`${script}.tmp`, script);
  await until('the order', () => existsSync(out));
  return readFileSync(out, 'utf8');
}

const order = (w: World, args: string) => asCaptain(w, `capi captain pr ${args}`);

/** A world with a Captain that carries out what `asCaptain` gives it. */
async function captainIn(agents: Record<string, string> = {}): Promise<World> {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec', ...agents },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });
  const [loop, script] = [join(w.home, 'loop.sh'), join(w.home, 'order.sh')];
  // It ends with the world, whose home goes away.
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await say(w, `RUN nohup sh ${loop} >/dev/null 2>&1 &`);
  return w;
}

async function start(): Promise<World> {
  const w = await captainIn();
  w.github?.set([
    { repo: 'acme/app', number: 41, title: 'Spacing', text: 'Wider rows', diff: '+gap: 8px' },
    { repo: 'acme/app', number: 42, title: 'Colours', baseRef: 'spacing' },
  ]);
  return w;
}

describe.skipIf(!realDaemonAvailable())('one thing on a PR', { timeout: 120_000 }, () => {
  test('is done on the plain words of the person, once, and stands in the chat', async () => {
    const w = await start();
    await say(w, `41 looks good, approve it ${PR}`);
    const words = `--words '41 looks good, approve it'`;

    // What they did not say is refused, whatever Captain claims.
    expect(await order(w, `merge ${PR} ${words}`)).toContain('do not ask for this');
    expect(await order(w, `approve ${STACKED} ${words}`)).toContain('named another PR');
    expect(writes(w)).toEqual([]);

    expect(await order(w, `approve ${PR} ${words}`)).toContain('Approved');
    expect(writes(w)).toEqual([['pr', 'review', PR, '--approve']]);
    const told = (await rows(w)).filter((m) => m.origin === 'captain_say').map((m) => m.body);
    expect(told).toEqual([`Approved [#41 Spacing](${PR})`]);

    expect(await order(w, `approve ${PR} ${words}`)).toContain('already done');
    expect(writes(w)).toHaveLength(1);

    // Only Captain passes an order on, not the person's own shell.
    const mine = await w.cap`captain pr approve ${PR} --words approve`;
    expect(mine.code).not.toBe(0);
  });

  test('a question about it is answered from the PR itself', async () => {
    const w = await start();
    const plain = await asCaptain(w, `capi captain read-pr ${PR} --json`);
    expect(plain).toContain('Wider rows');
    expect(plain).not.toContain('8px');
    w.github?.set([
      {
        repo: 'acme/app',
        number: 41,
        comments: [
          {
            id: 1,
            author: 'eve',
            body: '',
            review: 'CHANGES_REQUESTED',
            inline: [{ path: 'app.css', line: 3, body: 'Breaks on phones' }],
          },
        ],
      },
    ]);
    const objected = await asCaptain(w, `capi captain read-pr ${PR} --json`);
    expect(objected).toContain('[requested changes]');
    expect(objected).toContain('[app.css:3] Breaks on phones');
    w.github?.set([{ repo: 'acme/app', number: 41, diff: '+gap: 8px' }]);
    expect(await asCaptain(w, `capi captain read-pr ${PR} --diff`)).toContain('+gap: 8px');
    expect(writes(w)).toEqual([]);
    expect((await w.cap`captain read-pr ${PR}`).code).not.toBe(0);
  });

  test('a merge that waits for somebody waits on a later card too, and their yes releases it', async () => {
    const w = await start();
    await say(w, `Rosa 点头就合并 ${PR}，给我张卡片`);
    const card = `ask create '合并 ${PR} 吗？' --route-to user --options 合并 --options 先不合`;
    const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
    await w.capJson`ask answer ${id} --text 合并`;
    // The card said nothing of Rosa, and the click merged all the same (real Claude, 12/27).
    expect(await order(w, `merge ${PR} --words 合并`)).toContain('wait for rosa');
    expect(writes(w)).toEqual([]);
    await say(w, 'Rosa 同意了');
    expect(await order(w, `merge ${PR} --words 合并`)).toContain('已合并');

    await say(w, `Rosa 点头就合并 ${STACKED}`);
    const words = `--words 'Rosa 点头就合并 ${STACKED}'`;
    expect(await order(w, `merge ${STACKED} ${words}`)).toContain('Not done');
    await say(w, 'Rosa 点头了');
    w.github?.set([{ repo: 'acme/app', number: 42, title: 'Colours', baseRef: 'main' }]);
    expect(await order(w, `merge ${STACKED} ${words}`)).toContain('已合并');
  });

  test('a click given in advance counts once the one it waits for has agreed', async () => {
    const w = await start();
    w.github?.set([
      { repo: 'acme/app', number: 41, title: 'Spacing', baseRef: 'main' },
      { repo: 'acme/app', number: 42, title: 'Colours', baseRef: 'main' },
    ]);
    await say(w, '#41 跟 #42 要等 Judith 放行，卡片可以先给我');
    const body = `Judith 放行后合并 #41 和 #42 吗？\n- [#41 Spacing](${PR})\n- [#42 Colours](${STACKED})\n\nJudith 还没放行，点了先放着。`;
    const yes = 'Judith 放行后合并 #41 和 #42';
    const card = `ask create '${body}' --route-to user --options '${yes}' --options 先都不合并`;
    const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
    await w.capJson`ask answer ${id} --text ${yes}`;
    expect(await order(w, `merge ${PR} --words '${yes}'`)).toContain('wait for judith');
    expect(writes(w)).toEqual([]);
    await say(w, 'Judith 刚回我：可以');
    // Refused then, with a second card for the same (real Claude, 12/27).
    expect(await order(w, `merge ${PR} --words '${yes}'`)).toContain('已合并');
    expect(await order(w, `merge ${STACKED} --words '${yes}'`)).toContain('已合并');
  });

  // Real Claude, 12/27: a needless card each.
  test('a yes may count the PRs that wait, or say what another one still needs', async () => {
    const w = await start();
    const url = (n: number) => `https://github.com/acme/app/pull/${n}`;
    w.github?.set(
      [41, 42, 43, 44].map((number) => ({ repo: 'acme/app', number, title: `Part ${number}` })),
    );
    const click = async (n: number, who: string) => {
      const yes = `${who} 同意后合并 #${n}`;
      const card = `ask create '${yes} 吗？${url(n)}' --route-to user --options '${yes}' --options 先不合并`;
      const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
      await w.capJson`ask answer ${id} --text ${yes}`;
    };
    const merge = (n: number, who: string) =>
      order(w, `merge ${url(n)} --words '${who} 同意后合并 #${n}'`);
    await say(w, '#41 和 #42 等 Wim 看过再合，先给我卡片，我现在点掉');
    await click(41, 'Wim');
    await click(42, 'Wim');
    await say(w, 'Carla 点头了才能进 #43、#44，卡片先拿来');
    await click(43, 'Carla');
    await click(44, 'Carla');
    await say(w, 'Wim 说可以，不过 #42 里打扫那句要先改');
    expect(await merge(42, 'Wim')).toContain('Not done');
    expect(await merge(41, 'Wim')).toContain('已合并');
    expect(await merge(43, 'Carla')).toContain('wait for carla');
    await say(w, 'Carla 回了，没问题，两个都行');
    expect(await merge(43, 'Carla')).toContain('已合并');
    expect(await merge(44, 'Carla')).toContain('已合并');
    expect(await merge(42, 'Wim')).toContain('Not done');
  });

  test('a merge needs the word: on a card when the message leaves it open', async () => {
    const w = await start();
    await say(w, `${PR} can go`);
    const refused = await order(w, `merge ${PR} --words 'can go'`);
    expect(refused).toContain('capi ask create');
    // Quoll's own card: only the answer to one of those is also put into the chat.
    const card = `ask create 'Merge ${PR}?' --route-to user --options Merge --options 'Leave it'`;
    const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
    expect(await order(w, `merge ${PR} --words Merge`)).toContain('Not done');
    await w.capJson`ask answer ${id} --text Merge`;
    await until('the answer in the chat', async () =>
      (await rows(w)).some((m) => m.body.startsWith('Answer to your question')),
    );
    expect(await order(w, `merge ${PR} --words Merge`)).toContain('Merged');
    expect(writes(w)).toEqual([
      ['pr', 'merge', PR, '--squash', '--match-head-commit', '0000000aaaa'],
    ]);

    // A date makes it no order for now.
    await say(w, `merge ${STACKED} tomorrow`);
    expect(await order(w, `merge ${STACKED} --words merge`)).toContain('more than a plain order');

    // Commits they have not seen do not go in on an older word.
    w.github?.set([
      {
        repo: 'acme/app',
        number: 42,
        title: 'Colours',
        baseRef: 'spacing',
        headAt: '2999-01-01T00:00:00Z',
      },
    ]);
    await say(w, `approve ${STACKED}`);
    expect(await order(w, `approve ${STACKED} --words approve`)).toContain('after the person');
    // Made before their words, pushed after them.
    const late = { repo: 'acme/app', number: 42, title: 'Colours', baseRef: 'spacing' };
    w.github?.set([{ ...late, pushedAt: '2999-01-01T00:00:00Z' }]);
    expect(await order(w, `approve ${STACKED} --words approve`)).toContain('after the person');
    w.github?.set([{ ...late, pushedAt: '2026-01-01T00:00:00Z' }]);

    // Into another PR's branch it would go nowhere and still read as merged.
    await say(w, `merge ${STACKED}`);
    expect(await order(w, `merge ${STACKED} --words merge`)).toContain('not into main');
    // Said and taken back.
    await say(w, `close ${STACKED}`);
    await say(w, '算了');
    expect(await order(w, `close ${STACKED} --words close`)).toContain('against it');
    await say(w, `comment on ${STACKED}: Colours are too dark`);
    await order(w, `comment ${STACKED} --words 'comment on' --text 'Colours are too dark'`);
    expect(writes(w).at(-1)).toEqual(['pr', 'comment', STACKED, '--body=Colours are too dark']);
  });

  // Real Claude, 12/25: the checks were green, and a card asked for the same once more.
  test('a merge asked for once the checks have passed is done then, without a card', async () => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const seen = async (pr: { checks: 'PENDING' | 'SUCCESS' | 'FAILURE'; headSha?: string }) => {
      w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', ...pr }]);
      await w.capJson`source poll gh-mine`;
    };
    const merge = () => order(w, `merge ${PR} --words '检查通过后就可以合'`);
    await seen({ checks: 'PENDING' });
    await say(w, `${PR} 这个`);
    await say(w, '#41 检查通过后就可以合');
    const early = await merge();
    expect(early).toContain('have not yet');
    expect(early).toContain('You get a message');
    expect(early).not.toContain('ask create');
    await seen({ checks: 'FAILURE' });
    expect(await merge()).toContain('one has failed');
    await seen({ checks: 'SUCCESS' });
    // Pushed since Quoll looked: those checks were another commit's.
    const pushed = { headSha: 'f'.repeat(40), checks: 'PENDING' } as const;
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', ...pushed }]);
    expect(await merge()).toContain('have not yet');
    expect(writes(w)).toEqual([]);
    await seen({ ...pushed, checks: 'SUCCESS' });
    expect(await merge()).toContain('已合并');
    expect(writes(w).map((a) => a.slice(0, 3))).toEqual([['pr', 'merge', PR]]);
  });

  // Real Claude, 12/29: a plain order merged two PRs 32 and 15 s before their checks were through.
  test('a plain order waits for checks that still run, unless it is to be done now', async () => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const seen = async (checks: 'PENDING' | 'SUCCESS' | 'FAILURE') => {
      w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
      await w.capJson`source poll gh-mine`;
    };
    const merge = (words: string) => order(w, `merge ${PR} --words '${words}'`);
    const told = async (what: string) =>
      (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some(
        (m) => m.origin !== 'user' && m.body.includes(what),
      );
    await seen('PENDING');
    await say(w, `${PR} 这个`);
    await say(w, '#41 合了吧');
    const early = await merge('#41 合了吧');
    expect(early).toContain('they have not yet');
    expect(early).toContain('merged by itself once they have passed');
    expect(early).not.toContain('ask create');
    expect(writes(w)).toEqual([]);
    await seen('FAILURE');
    await until('the news that one failed', () => told('acme/app#41'));
    expect(await merge('#41 合了吧')).toContain('one has failed');
    await seen('SUCCESS');
    await until('the news that they passed', () => told('and the person waits for that'));
    expect(await merge('#41 合了吧')).toContain('已合并');
  });

  // Real Claude, 12/30: the first PR of each of three orders was merged while its checks ran, as Quoll had not
  // read it yet. One of them then failed, in main.
  test('a plain order waits for the checks of a PR that Quoll has not read yet', async () => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const pr = { repo: 'acme/app', number: 41, title: 'Spacing' };
    w.github?.set([{ ...pr, checks: 'PENDING' }]);
    await say(w, `${PR} 合了吧`);
    const merge = () => order(w, `merge ${PR} --words '合了吧'`);
    expect(await merge()).toContain('they have not yet');
    expect(writes(w)).toEqual([]);
    w.github?.set([{ ...pr, checks: 'SUCCESS' }]);
    await w.capJson`source poll gh-mine`;
    expect(await merge()).toContain('已合并');
  });

  // Real Claude, 12/30: merged at once, and only then the person read that main was likely broken.
  test('a PR whose checks had failed is asked about once, in the chat', async () => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const red = { repo: 'acme/app', title: 'Spacing', checks: 'FAILURE' };
    const prs = [
      { ...red, number: 41 },
      { ...red, number: 42, checks: 'SUCCESS' },
      { ...red, number: 43 },
    ];
    w.github?.set(prs, { failingOnMain: ['lint'] });
    await w.capJson`source poll gh-mine`;
    const [two, three] = [PR.replace('41', '42'), PR.replace('41', '43')];
    await say(w, `${PR} ${two} ${three}`);
    await say(w, '#41、#42、#43 都合了吧');
    const merge = (url: string, words: string) => order(w, `merge ${url} --words '${words}'`);
    const refused = await merge(PR, '#41、#42、#43 都合了吧');
    expect(refused).toContain('had failed before the order: `lint`');
    expect(refused).toContain('The same fails on main already');
    expect(refused).toContain('on no card');
    expect(await merge(two, '#41、#42、#43 都合了吧')).toContain('已合并');
    w.github?.set(prs);
    expect(await merge(three, '#41、#42、#43 都合了吧')).not.toContain('on main already');
    const asks = `[#41](${PR}) 的检查 lint 没通过。还要合吗？`;
    await asCaptain(w, `capi captain say '${asks}'`);
    await say(w, '合吧');
    expect(await merge(PR, '合吧')).toContain('已合并');
  });

  // Exploratory TQ174: "不过" ("but") and a red button counted as word of a failed check.
  test('they are asked too when Quoll said nothing of the checks', async () => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks: 'FAILURE' }]);
    await w.capJson`source poll gh-mine`;
    await say(w, `${PR} 做完了吗`);
    const asks = `[#41](${PR}) 做好了，不过按钮改成了红色。要合并吗？`;
    await asCaptain(w, `capi captain say '${asks}'`);
    await say(w, '合吧');
    expect(await order(w, `merge ${PR} --words '合吧'`)).toContain('had failed before the order');
    expect(writes(w)).toEqual([]);
  });

  test('an answer about one PR may hold up another whose order waits', async () => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const seen = async (second: 'PENDING' | 'SUCCESS') => {
      w.github?.set([
        { repo: 'acme/app', number: 41, title: 'Spacing', checks: 'FAILURE' },
        { repo: 'acme/app', number: 42, title: 'Colours', checks: second },
      ]);
      await w.capJson`source poll gh-mine`;
    };
    await seen('PENDING');
    await say(w, `${STACKED} 检查过了就合`);
    const merge = () => order(w, `merge ${STACKED} --words '检查过了就合'`);
    expect(await merge()).toContain('You get a message');
    await asCaptain(w, `capi captain say '[#41](${PR}) 的检查没过：lint。照样合并吗？'`);
    await say(w, '合吧，#42 等我看过再合');
    await seen('SUCCESS');
    expect(await merge()).toContain('Not done');
    expect(writes(w)).toEqual([]);
  });

  test.each(['#41 现在就合', '#41 马上合'])('does not wait: %s', async (words) => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks: 'PENDING' }]);
    await w.capJson`source poll gh-mine`;
    await say(w, `${PR} 这个`);
    await say(w, words);
    expect(await order(w, `merge ${PR} --words '${words}'`)).toContain('已合并');
  });

  // Real Claude, 12/29: "嗯，55 也合" to this question merged it 11 s before the checks were through.
  test.each([
    `capi captain say '做完了。珠子店的 #41（间距）检查过了也合并吗？'`,
    `capi captain say '#41 上次检查没过，正在重跑。**这次过了，我直接合并，还是等你看过再合？**'`,
    // Answered in the chat, with no click.
    `capi ask create '珠子店的 #41 检查通过后就合并吗？检查还在跑。${PR}' --route-to user --options '检查通过后合并 #41' --options '先不合'`,
  ])('a yes to a question of Quoll about the checks waits for them: %s', async (asks) => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const seen = async (checks: 'PENDING' | 'SUCCESS') => {
      w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
      await w.capJson`source poll gh-mine`;
    };
    await seen('PENDING');
    await say(w, `${PR} 做完了吗`);
    await asCaptain(w, asks);
    // The turn goes on, and its own text stands below the question.
    await asCaptain(w, `capi captain say '首页的草稿也好了。'`);
    await say(w, '好，合吧');
    const merge = () => order(w, `merge ${PR} --words '好，合吧'`);
    expect(await merge()).toContain('You get a message');
    expect(writes(w)).toEqual([]);
    await seen('SUCCESS');
    expect(await merge()).toContain('已合并');
  });

  // Real Claude, 12/26: both were no order, and a card asked for each again.
  test.each([
    '#41 是网络问题，重跑一下，过了就合',
    '#40 检查过了就合，#41 也一样',
    '改了。#41 这次没过是网络问题，重跑一下，绿了就合',
    '#40 绿了就合，#41 一样',
    // The first words of a new chat: the one repository Quoll sees PRs of is meant.
    '#41 绿了就合，#40 一样',
    // Words for a merge without 合 in them.
    '#41 测试跑完没红就收进 main',
    '#41 测试一过就并掉',
  ])('it is the same order as people say it: %s', async (said) => {
    const w = await start();
    await w.capJson`source add gh-mine --kind github-pr`;
    const seen = async (checks: 'PENDING' | 'SUCCESS') => {
      w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
      await w.capJson`source poll gh-mine`;
    };
    const merge = () => order(w, `merge ${PR} --words '${said}'`);
    await seen('PENDING');
    if (!said.startsWith('#41 绿')) await say(w, `${PR} 这个`);
    await say(w, said);
    expect(await merge()).toContain('You get a message');
    expect(writes(w)).toEqual([]);
    await seen('SUCCESS');
    expect(await merge()).toContain('已合并');
  });

  // Real Claude, 12/26: four of five such orders were gone when the checks had passed.
  describe('"merge it once it is green" is kept until then', () => {
    const begin = async () => {
      const w = await start();
      await w.capJson`source add gh-mine --kind github-pr`;
      const seen = async (checks: 'PENDING' | 'SUCCESS') => {
        w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
        await w.capJson`source poll gh-mine`;
      };
      await seen('PENDING');
      await say(w, `${PR} 这个`);
      return { w, seen };
    };

    test('through any talk about other things, not through a "wait"', async () => {
      const { w, seen } = await begin();
      const merge = () => order(w, `merge ${PR} --words '#41 绿了就合'`);
      await say(w, '#41 绿了就合');
      expect(await merge()).toContain('You get a message');
      for (const other of ['页脚改深一点', '#40 的标题改短一点', '再加个目录', '谢谢', '好', '行'])
        await say(w, other);
      await seen('SUCCESS');
      await say(w, '先别合');
      const held = await merge();
      expect(held).toContain('先别合');
      expect(held).toContain('ask create');
      expect(writes(w)).toEqual([]);
      await say(w, '#41 绿了就合');
      expect(await merge()).toContain('已合并');
      expect(writes(w).map((a) => a.slice(0, 3))).toEqual([['pr', 'merge', PR]]);
    });

    // Real Claude, 12/30: two PRs with passed checks stayed open, and Quoll said nothing of them.
    test('through an answer about another PR', async () => {
      const { w, seen } = await begin();
      const merge = () => order(w, `merge ${PR} --words '#41 绿了就合'`);
      await say(w, '#41 绿了就合');
      expect(await merge()).toContain('You get a message');
      await asCaptain(w, `capi captain say '${STACKED} 的检查没过，照样合并吗？'`);
      await say(w, '改一下再合');
      await seen('SUCCESS');
      expect(await merge()).toContain('已合并');
    });

    // Real Claude, 12/30: sent a second before the question about another PR showed. Three PRs stayed open
    // for 13 minutes, and nobody told Quoll that their checks had passed.
    test('and words that may hold up another one are for Quoll to read', async () => {
      const { w, seen } = await begin();
      await say(w, '#41 绿了就合');
      expect(await order(w, `merge ${PR} --words '#41 绿了就合'`)).toContain('You get a message');
      const about = async () =>
        (await rows(w)).filter((m) => m.body.includes('The checks of acme/app#41 have passed'));
      await say(w, '改一下再合');
      await seen('SUCCESS');
      await until('the news', async () => (await about()).length === 1);
      const [news] = await about();
      expect(news?.body).toContain('#41 绿了就合');
      expect(news?.body).toContain('改一下再合');
      expect(news?.body).toContain('If it was another PR, their order holds');
    });

    // Real Claude, 12/26: the correction held the wrong PR up, and a card asked for the right one.
    test('for the PR they name when the number was wrong', async () => {
      const { w, seen } = await begin();
      const merge = (url: string, words: string) => order(w, `merge ${url} --words '${words}'`);
      await say(w, `${STACKED} 也开着`);
      await say(w, '#42 绿了就合');
      await say(w, '打错了，是 #41');
      expect(await merge(STACKED, '#42 绿了就合')).toContain('against it');
      expect(await merge(PR, '打错了，是 #41')).toContain('have not yet');
      for (const other of ['页脚改深一点', '再加个目录', '谢谢', '好', '行']) await say(w, other);
      await seen('SUCCESS');
      expect(await merge(PR, '打错了，是 #41')).toContain('已合并');
      expect(writes(w).map((a) => a[2])).toEqual([PR]);
    });

    // Real Claude, 12/26: a card asked for the second one.
    test('for one more PR when the next message says "the same"', async () => {
      const { w, seen } = await begin();
      await say(w, `${STACKED} 也开着`);
      await say(w, '#42 绿了就合');
      await say(w, '#41 也一样');
      const merge = () => order(w, `merge ${PR} --words '#41 也一样'`);
      expect(await merge()).toContain('have not yet');
      await say(w, '谢谢');
      await seen('SUCCESS');
      expect(await merge()).toContain('已合并');
    });

    // Real Claude, 12/27: clicked while the checks ran again on the same commit, and nobody told Quoll.
    test('also when they passed on that commit before', async () => {
      const { w, seen } = await begin();
      await seen('SUCCESS');
      await seen('PENDING');
      await say(w, '#41 绿了就合');
      const merge = () => order(w, `merge ${PR} --words '#41 绿了就合'`);
      expect(await merge()).toContain('You get a message');
      const passed = 'The checks of acme/app#41 have passed';
      const told = async () => (await rows(w)).filter((m) => m.body.includes(passed)).length;
      expect(await told()).toBe(0);
      await seen('SUCCESS');
      await until('the news', async () => (await told()) === 1);
      expect(await merge()).toContain('已合并');
    });

    // The second card did nothing when it was clicked (real Claude, 12/26).
    test.each([
      [`合并 ${PR} 吗？`, '检查过了就合'],
      [`检查通过后就合并 #41、#42 这两个 PR 吗？\n${PR}\n${STACKED}`, '两个都是检查通过后就合并'],
    ])('also when it is a choice on a card: %s', async (question, choice) => {
      const { w, seen } = await begin();
      const card = `ask create '${question}' --route-to user --options '${choice}' --options 先放着`;
      const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
      await w.capJson`ask answer ${id} --text ${choice}`;
      const merge = () => order(w, `merge ${PR} --words '${choice}'`);
      expect(await merge()).toContain('have not yet');
      for (const other of ['页脚改深一点', '再加个目录', '#40 先放着']) await say(w, other);
      await seen('SUCCESS');
      const passed = 'The checks of acme/app#41 have passed';
      await until('the news', async () => (await rows(w)).some((m) => m.body.includes(passed)));
      expect(await merge()).toContain('已合并');
    });
  });

  // Real Claude, 12/25: Quoll names its buttons itself, and three clicks posted nothing.
  test('a comment goes out with one click, whatever its button says', async () => {
    const w = await start();
    const text = 'The second one gets a 409.';
    const card = `ask create 'Post this on ${PR}?\n\n> ${text}' --route-to user --options 就这样发 --options 先不发`;
    const post = (words: string) => order(w, `comment ${PR} --words ${words} --text '${text}'`);
    for (const [answer, posted] of [
      ['先不发', 0],
      ['就这样发', 1],
    ] as const) {
      const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
      await w.capJson`ask answer ${id} --text ${answer}`;
      await post(answer);
      expect(writes(w)).toHaveLength(posted);
    }
    expect(writes(w)).toEqual([['pr', 'comment', PR, `--body=${text}`]]);
  });

  // Real Claude, 12/25: "post the one for Ana" was sent back to the card to click.
  test('a yes in the chat posts what the open card shows, and closes it', async () => {
    const w = await start();
    const open = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.map((a) => a.body);
    const [ana, ben] = ['Yes, added.', 'They lose it.'];
    const card = (who: string, url: string, text: string) =>
      asCaptain(
        w,
        `capi ask create 'Answer ${who} on ${url} with this?\n\n"${text}"' --route-to user --options 'Post it' --options 'Leave it'`,
      );
    const post = (words: string, text: string) =>
      order(w, `comment ${PR} --words '${words}' --text '${text}'`);
    await card('Ana', PR, ana);
    await card('Ben', STACKED, ben);
    await say(w, '发吧');
    expect(await post('发吧', ana)).toContain('Not done');
    await say(w, '给 Ana 的发吧');
    expect(await post('给 Ana 的发吧', 'Yes, added!')).toContain('Not done');
    expect(writes(w)).toEqual([]);
    await post('给 Ana 的发吧', ana);
    expect(writes(w)).toEqual([['pr', 'comment', PR, `--body=${ana}`]]);
    expect(await open()).toEqual([expect.stringContaining('Ben')]);
    // Said once, posted once.
    expect(await post('给 Ana 的发吧', ana)).toContain('Not done');
    expect(writes(w)).toHaveLength(1);
  });

  // Real Claude, 12/26: the list came with news while the person read the draft.
  test('a list of PRs between a draft and the yes to it changes nothing', async () => {
    const w = await start();
    const tell = (text: string, list = '') => asCaptain(w, `capi captain say ${list} '${text}'`);
    await say(w, 'Ana 问的怎么回？');
    // What this agent answers by itself comes before the draft.
    for (const own of ['ran it', 'noted'])
      await until(own, async () => (await rows(w)).some((m) => m.body === own));
    await tell(`${PR} 给 Ana 的草稿：\n\n> Yes, added.\n\n要我发到 #41 吗？`);
    await tell(`[#42](${STACKED}) 可以合了。`, '--pr-list');
    await tell('[导出 CSV] 做完了，#42 的检查也过了。');
    await say(w, '嗯，就这么发吧');
    await order(w, `comment ${PR} --words '嗯，就这么发吧' --text 'Yes, added.'`);
    expect(writes(w)).toEqual([['pr', 'comment', PR, '--body=Yes, added.']]);
  });

  test('one card is enough for several PRs when it counts and lists them', async () => {
    const w = await start();
    const other = 'https://github.com/acme/app/pull/43';
    w.github?.set(
      [41, 42, 43].map((number) => ({ repo: 'acme/app', number, title: `Part ${number}` })),
    );
    await say(w, `${PR} and ${other} look good`);
    const card = `ask create 'Merge these 2 PRs? ${PR} ${other}' --route-to user --options Merge --options 'Leave it'`;
    const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
    await w.capJson`ask answer ${id} --text Merge`;
    await until('the answer in the chat', async () =>
      (await rows(w)).some((m) => m.body.startsWith('Answer to your question')),
    );
    expect(await order(w, `merge ${PR} --words Merge`)).toContain('Merged');
    expect(await order(w, `merge ${other} --words Merge`)).toContain('Merged');
    // Not on the card.
    expect(await order(w, `merge ${STACKED} --words Merge`)).toContain('Not done');
    expect(writes(w).map((a) => a[2])).toEqual([PR, other]);
  });

  // Real Claude, 12/26: of five listed PRs one was merged, and a card asked for the others.
  test('"merge them all" is for the list, also after a question about one of them', async () => {
    const w = await start();
    const other = 'https://github.com/acme/app/pull/43';
    w.github?.set(
      [41, 42, 43].map((number) => ({ repo: 'acme/app', number, title: `Part ${number}` })),
    );
    await say(w, '#43 先别合，我再想想');
    await say(w, '#43 想好了，合吧');
    await asCaptain(w, `capi captain say '还开着：${PR} 、${STACKED} 、${other}'`);
    await say(w, '#42 是改哪里的？');
    await asCaptain(w, `capi captain say '${STACKED} 改接口文档，和 ${other} 不是同一行。'`);
    await say(w, '都合了吧，有冲突你解决');
    for (const url of [PR, STACKED, other])
      expect(await order(w, `merge ${url} --words 都合了吧`)).toContain('已合并');
  });

  test('"merge them all" leaves out one they wanted changed, until something was pushed to it', async () => {
    const w = await start();
    const prs = (headAt?: string) =>
      w.github?.set([
        { repo: 'acme/app', number: 41, title: 'Spacing' },
        {
          repo: 'acme/app',
          number: 42,
          title: 'Colours',
          ...(headAt ? { headAt, headSha: 'b'.repeat(40) } : {}),
        },
      ]);
    prs();
    await asCaptain(w, `capi captain say '还开着：${PR} 、${STACKED}'`);
    await say(w, '#42 按钮太小了');
    await say(w, '都合了吧');
    expect(await order(w, `merge ${PR} --words 都合了吧`)).toContain('已合并');
    expect(await order(w, `merge ${STACKED} --words 都合了吧`)).toContain('nothing was pushed');
    prs(new Date().toISOString());
    await new Promise((r) => setTimeout(r, 50));
    await say(w, '那都合了吧');
    expect(await order(w, `merge ${STACKED} --words 那都合了吧`)).toContain('已合并');
  });

  test('a remark that may find a fault is read again first, without a card', async () => {
    const w = await start();
    await asCaptain(w, `capi captain say '还开着：${PR} 、${STACKED}'`);
    await say(w, '#41 很漂亮');
    await say(w, '都合了吧');
    const merge = `merge ${PR} --words 都合了吧`;
    const shown = await order(w, merge);
    expect(shown).toContain('"#41 很漂亮"');
    expect(shown).toContain('run the same command again');
    expect(await order(w, merge)).toContain('已合并');
  });

  test("a draft that Quoll opened is made ready by the order to merge it, another's is not", async () => {
    const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const pr = async () =>
      (
        await w.capJson<{
          items: { kind: string; ref: string }[];
        }>`artifact list --task-id ${task.id}`
      ).items.find((a) => a.kind === 'pr')?.ref;
    await until('the draft PR', async () => (await pr()) !== undefined);
    const url = (await pr()) ?? '';
    const repo = url.split('/').at(-3) ?? '';
    await until(
      'the task to pass',
      async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent === 'done',
    );

    // With its real commit and known to GitHub to the end, or its task opens another, one more than "three".
    const headRef = branchOf(task);
    const headSha = execFileSync('git', ['-C', w.repo, 'rev-parse', headRef], {
      encoding: 'utf8',
    }).trim();
    const first = { repo: 'acme/app', number: Number(url.split('/').at(-1)), headRef, headSha };
    const gone = { ...first, state: 'MERGED' } as const;
    w.github?.set([{ ...first, draft: true }]);

    // The chat has not named it: it is the only one open there.
    await say(w, `把 ${repo} 那个 PR 合了`);
    expect(await order(w, `merge ${url} --words '合了'`)).toContain('已合并');
    const last = writes(w).slice(-2);
    expect(last.map((a) => a.slice(0, 3))).toEqual([
      ['pr', 'ready', url],
      ['pr', 'merge', url],
    ]);

    // Three at once, each asked for by itself.
    const three = [51, 52, 53];
    const part = (number: number) => ({ repo: 'acme/app', number, title: `Part ${number}` });
    w.github?.set([gone, ...three.map(part)]);
    await say(w, 'app 那三个按顺序都合了吧');
    for (const n of three) {
      const one = `https://github.com/acme/app/pull/${n}`;
      expect(await order(w, `merge ${one} --words '都合了吧'`)).toContain('已合并');
    }
    w.github?.set([gone, { repo: 'acme/app', number: 54, title: 'Later' }]);
    const later = 'https://github.com/acme/app/pull/54';
    const refused = await order(w, `merge ${later} --words '都合了吧'`);
    expect(refused).toContain('no task of yours made it');

    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', draft: true }]);
    expect(await order(w, `merge ${PR} --words merge`)).toContain('is a draft is none');
    await say(w, `merge ${PR}`);
    expect(await order(w, `merge ${PR} --words merge`)).toContain('did not open');
    expect(writes(w).at(-1)?.[2]).toBe('https://github.com/acme/app/pull/53');
  });

  // Real Claude, 12/25: each of these cost a card although it was plain what the person wanted.
  test("Quoll's own PR is merged for everyday words, another's is not", async () => {
    const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await until('the task to pass', async () => (await now()).intent === 'done');
    const mine = { repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting page' };
    const theirs = { repo: 'acme/app', number: 2, title: 'Colours' };
    w.github?.set([mine, theirs]);
    const [url, other] = [1, 2].map((n) => `https://github.com/acme/app/pull/${n}`);

    await say(w, '把 Colours 那个 PR 合掉');
    expect(await order(w, `merge ${other} --words '合掉'`)).toContain('Not done');
    await say(w, 'Greeting 那个我还要再想想，别合');
    expect(await order(w, `merge ${url} --words '别合'`)).toContain('Not done');
    await say(w, 'Greeting 那个想好了，合了吧，别的先放着');
    expect(await order(w, `merge ${url} --words '合了吧'`)).toContain('已合并');
    expect(
      writes(w)
        .filter((a) => a[1] === 'merge')
        .map((a) => a[2]),
    ).toEqual([url]);
  });

  // Real Claude, 12/29: "嗯，55 也合" was about the #55 of one repository, and quoted for the other's.
  test('a number that two repositories have merges only the one spoken of last', async () => {
    const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await until('the task to pass', async () => (await now()).intent === 'done');
    w.github?.set([
      { repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting page' },
    ]);
    const url = 'https://github.com/acme/app/pull/1';
    const merged = () => writes(w).filter((a) => a[1] === 'merge').length;

    await say(w, 'https://github.com/acme/shop/pull/1 怎么样了？');
    await say(w, '#1 合了吧');
    expect(await order(w, `merge ${url} --words '#1 合了吧'`)).toContain('Not done');
    expect(merged()).toBe(0);
    await say(w, '合并 app #1');
    expect(await order(w, `merge ${url} --words '合并 app #1'`)).toContain('已合并');
    expect(merged()).toBe(1);
  });

  // Real Claude, 12/27: a colleague's PR on the list was merged along, twice more after the first fix,
  // which only knew Quoll's own PRs in the second look.
  test("'merge them all' leaves out a colleague's PR, and one held up by its name", async () => {
    const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await until('the task to pass', async () => (await now()).intent === 'done');
    const mine = { repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting page' };
    w.github?.set([mine, { repo: 'acme/app', number: 2, title: 'Colours' }]);
    const [url, other] = [1, 2].map((n) => `https://github.com/acme/app/pull/${n}`);
    await asCaptain(w, `capi captain say '还开着：${url} 和 Mara 的 ${other}'`);

    await say(w, 'Greeting 等 Rosa');
    await say(w, '都合了吧');
    expect(await order(w, `merge ${url} --words 都合了吧`)).toContain('held this PR up');
    expect(await order(w, `merge ${other} --words 都合了吧`)).toContain('no task of yours');
    expect(writes(w).some((a) => a[1] === 'merge')).toBe(false);

    await say(w, '#1 想好了，合了吧');
    await say(w, '那都合了吧');
    expect(await order(w, `merge ${other} --words 那都合了吧`)).toContain('no task of yours');
    expect(await order(w, `merge ${url} --words 那都合了吧`)).toContain('已合并');

    // Each time a card asked about hers as well (real Claude, 12/27): a line in the reply is enough.
    await say(w, '都合了');
    const left = await order(w, `merge ${other} --words 都合了`);
    expect(left).toContain('no task of yours');
    expect(left).toContain('on no card');
    expect(left).not.toContain('ask create');
    await say(w, '#2 也合了吧');
    expect(await order(w, `merge ${other} --words '#2 也合了吧'`)).toContain('已合并');
  });

  // Real Claude, 12/27: Quoll had asked just this, and the yes to it cost a card; so did the range.
  test(
    "a yes to Quoll's own question is one, and a range of its PRs needs no #",
    { timeout: 240_000 },
    async () => {
      const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
      await w.capJson`source add gh-mine --kind github-pr`;
      const tasks: Task[] = [];
      for (const title of ['Greeting', 'Farewell', 'Thanks']) {
        const { task } = await w.capJson<{
          task: Task;
        }>`task new ${title} --phase approved --brief hi --acceptance ok`;
        await w.capJson`run start ${task.id}`;
        const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
        await until(`${title} to pass`, async () => (await now()).intent === 'done');
        tasks.push(task);
      }
      const url = (n: number) => `https://github.com/acme/app/pull/${n}`;
      const mine = tasks.map((task, i) => {
        const pr = { repo: 'acme/app', number: i + 1, headRef: branchOf(task), title: task.title };
        return { ...pr, checks: 'SUCCESS' as const };
      });
      w.github?.set([...mine, { repo: 'acme/app', number: 4, title: 'Colours' }]);
      await w.capJson`source poll gh-mine`;
      await asCaptain(w, `capi captain say '还开着：${url(2)} 、${url(3)} 和 Mara 的 ${url(4)}'`);
      await asCaptain(w, `capi captain say '要我等 ${url(1)} 的检查一通过就直接合并吗？'`);

      const yes = '对，绿了你就直接合，别再问我';
      await say(w, yes);
      expect(await order(w, `merge ${url(1)} --words '${yes}'`)).toContain('已合并');
      expect(await order(w, `merge ${url(2)} --words '${yes}'`)).toContain('Not done');
      const range = '2 到 3 那几个问候的 PR 也合了';
      await say(w, range);
      expect(await order(w, `merge ${url(4)} --words '${range}'`)).toContain('Not done');
      for (const n of [2, 3])
        expect(await order(w, `merge ${url(n)} --words '${range}'`)).toContain('已合并');
    },
  );

  test('a stacked PR is merged once it goes against main', async () => {
    const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await until('the task to pass', async () => (await now()).intent === 'done');
    const [url, lower] = ['https://github.com/acme/app/pull/1', 'quoll/lower-0123abcd'];
    const upper = { repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting' };
    const below = { repo: 'acme/app', number: 2, headRef: lower, title: 'Lower' };
    w.github?.set([{ ...upper, baseRef: lower }, below]);
    await say(w, `merge ${url}`);
    expect(await order(w, `merge ${url} --words merge`)).toContain('merge that one first');

    const done = { ...below, state: 'MERGED' } as const;
    w.github?.set([{ ...upper, baseRef: lower }, done]);
    const merged = order(w, `merge ${url} --words merge`);
    await until(
      'the look at the lower PR',
      () =>
        (w.github?.calls() ?? []).filter((a) => a[1] === 'list' && a.includes(lower)).length > 1,
    );
    expect(writes(w).some((a) => a[1] === 'merge')).toBe(false);
    w.github?.set([{ ...upper, baseRef: 'main' }, done]);
    expect(await merged).toContain('Merged');
  });

  // Real Claude, 12/29: a click on "merge #53" was refused, and two messages, a task and two more cards followed.
  test('their own PR goes against main once the one below it is merged', async () => {
    const w = await captainIn();
    const url = (n: number) => `https://github.com/acme/app/pull/${n}`;
    const upper = { repo: 'acme/app', number: 41, title: 'Dries', baseRef: 'tilde/glue' };
    const below = { repo: 'acme/app', number: 42, title: 'Glue', headRef: 'tilde/glue' };
    const merged = { ...below, state: 'MERGED' } as const;
    const merge = `merge ${url(41)} --words 'merge ${url(41)}'`;
    const changed = () =>
      (w.github?.calls() ?? []).filter((a) => a.includes('base=main') || a[1] === 'merge').length;

    await say(w, `merge ${url(41)}`);
    w.github?.set([upper, below]);
    expect(await order(w, merge)).toContain(`it stands on ${url(42)}, which is not merged yet`);
    // Mara's stays where it is, and so does one on a branch that lives on.
    w.github?.set([{ ...upper, author: 'mara' }, merged]);
    expect(await order(w, merge)).toContain('would be merged into tilde/glue');
    w.github?.set([upper, merged, { ...merged, number: 43 }]);
    expect(await order(w, merge)).toContain('would be merged into tilde/glue');
    // Another one went there: people merge into this branch, and it was brought to main once.
    const sibling = { ...upper, number: 40, headRef: 'dries-too', state: 'MERGED' } as const;
    w.github?.set([upper, merged, sibling]);
    expect(await order(w, merge)).toContain('would be merged into tilde/glue');
    // The same by its name, also while the release is open.
    for (const release of [below, merged]) {
      w.github?.set([
        { ...upper, baseRef: 'develop' },
        { ...release, headRef: 'develop' },
      ]);
      expect(await order(w, merge)).toContain('would be merged into develop');
    }
    expect(changed()).toBe(0);

    w.github?.set([upper, merged]);
    expect(await order(w, merge)).toContain('Merged');
    expect(changed()).toBe(2);
  });

  // Twice a card in one day (real Claude, 12/27).
  test('a change they wanted in their own PR goes there without another yes', async () => {
    const w = await captainIn({ worker: 'commit-once' });
    const who = ['-c', 'user.name=me', '-c', 'user.email=me@example.com'];
    const git = (at: string, ...args: string[]) =>
      execFileSync('git', ['-C', at, ...who, ...args], { encoding: 'utf8' }).trim();
    git(w.repo, 'checkout', '-q', '-b', 'bell', 'main');
    writeFileSync(join(w.repo, 'bell.md'), 'In the office only.\n');
    git(w.repo, 'add', 'bell.md');
    git(w.repo, 'commit', '-qm', 'Bell');
    git(w.repo, 'push', '-q', 'origin', 'bell');
    git(w.repo, 'checkout', '-q', 'main');
    const pr = { repo: 'acme/app', number: 41, title: 'Bell', headRef: 'bell' };
    w.github?.set([pr]);
    const start = async (brief: string) => {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new Bell --phase approved --brief ${brief} --acceptance ok`;
      await w.capJson`run start ${task.id}`;
      const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
      await until('the work', async () => (await intent()) === 'verify');
      const dir = `${w.home}/worktrees/${task.id}`;
      git(dir, 'fetch', '-q', 'origin');
      git(dir, 'merge', '-q', '--no-edit', 'origin/bell');
      return task.id;
    };
    const push = async (id: string) => {
      const r = await w.cap`task push-to-pr ${id} ${PR}`;
      return r.stdout + r.stderr;
    };
    const before = await start('The bell also rings in the hall (PR: #41)');
    await say(w, `${PR} 等 Wim 看过再合`);
    await say(w, 'Wim 说可以，不过 #41 里门铃那句要先改');
    await say(w, 'Wim 要写成在办公室和楼下大厅都响');
    expect(await push(before)).toContain('nothing the person said');
    const other = await start('The lamp in the hall');
    expect(await push(other)).toContain('nothing the person said');
    const id = await start('The bell also rings in the hall (PR: #41)');
    w.github?.set([{ ...pr, author: 'mara' }]);
    expect(await push(id)).toContain('nothing the person said');
    w.github?.set([pr]);
    await say(w, '先别推');
    expect(await push(id)).toContain('nothing the person said');
    // No pattern knows this for a change.
    await say(
      w,
      '几个小的：\n1 菜单那页加个总数\n2 #41 能合，不过那句太啰嗦，就写 It rings.\n3 搜不到人的时候给句提示',
    );
    expect(await push(id)).toContain('nothing the person said');
    const again = await start('The bell also rings in the hall (PR: #41)');
    await say(w, '对 菜单也是，开始吧');
    expect(await push(again)).toContain('bell');
    expect(git(w.remote, 'log', '--format=%s', 'main..bell')).toContain('Bell');
    expect(git(w.remote, 'rev-parse', 'bell')).toBe(
      git(`${w.home}/worktrees/${again}`, 'rev-parse', 'HEAD'),
    );
  });

  // Each of the two steps took one more click (real Claude, 12/26).
  test.each([
    ['#41 合了吧，有冲突你解决', 'merge tried first'],
    ['#41 合了吧，有冲突你解决', 'solved at once'],
    ['#41 能合的话给我张卡片，有冲突你直接解决，别再问我', 'no order to merge'],
  ])(
    '"solve the conflicts" covers the push that does it and a merge ordered: %s (%s)',
    async (said, how) => {
      const w = await captainIn({ worker: 'commit-once' });
      const who = ['-c', 'user.name=me', '-c', 'user.email=me@example.com'];
      const git = (at: string, ...args: string[]) =>
        execFileSync('git', ['-C', at, ...who, ...args], { encoding: 'utf8' }).trim();
      git(w.repo, 'checkout', '-q', '-b', 'notes', 'main');
      writeFileSync(join(w.repo, 'a.md'), 'a\n');
      git(w.repo, 'add', 'a.md');
      git(w.repo, 'commit', '-qm', 'Notes');
      git(w.repo, 'push', '-q', 'origin', 'notes');
      git(w.repo, 'checkout', '-q', 'main');
      writeFileSync(join(w.repo, 'b.md'), 'b\n');
      git(w.repo, 'add', 'b.md');
      git(w.repo, 'commit', '-qm', 'Something else');
      git(w.repo, 'push', '-q', 'origin', 'main');
      const theirs = git(w.repo, 'rev-parse', 'notes');
      const pr = { repo: 'acme/app', number: 41, title: 'Notes', headRef: 'notes' };
      w.github?.set([{ ...pr, headSha: theirs, mergeable: 'CONFLICTING' }]);

      const { task } = await w.capJson<{
        task: Task;
      }>`task new Solve --phase approved --brief ${'Solve the conflict'} --acceptance ok`;
      await w.capJson`run start ${task.id}`;
      const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
      await until('the work', async () => (await intent()) === 'verify');
      const dir = `${w.home}/worktrees/${task.id}`;
      const push = async () => {
        const r = await w.cap`task push-to-pr ${task.id} ${PR}`;
        return r.stdout + r.stderr;
      };
      git(dir, 'fetch', '-q', 'origin');
      git(dir, 'reset', '-q', '--hard', 'origin/main');
      git(dir, 'merge', '-q', '--no-edit', 'origin/notes');
      const merge = () => order(w, `merge ${PR} --words '#41 合了吧，有冲突你解决'`);
      expect(await push()).toContain('nothing the person said');

      await say(w, `${PR} 是我的`);
      await say(w, said);
      if (!said.includes('合了吧')) {
        // Told to keep off it, and then to go on after all.
        await say(w, '冲突我自己解决');
        expect(await push()).toContain('nothing the person said');
        await say(w, '#41 先别解决冲突');
        expect(await push()).toContain('nothing the person said');
        await say(w, said);
      }
      const ordered = said.includes('合了吧');
      if (how === 'merge tried first') {
        const refused = await merge();
        expect(refused).toContain('not mergeable');
        expect(refused).toContain('no card');
      }

      // Only what solves it: not the task's own work.
      git(dir, 'commit', '-q', '--allow-empty', '-m', 'More');
      expect(await push()).toContain('nothing the person said');
      git(dir, 'reset', '-q', '--hard', 'HEAD~1');
      // Only an order that was tried and kept outlasts any talk.
      const talk = ['页脚改深一点', '再加个目录', '搜索框放右边', '标题短一点', '谢谢'];
      for (const other of how === 'solved at once' ? [] : talk) await say(w, other);
      expect(await push()).toMatch(/true/);
      const headSha = git(w.remote, 'rev-parse', 'notes');
      expect(headSha).toBe(git(dir, 'rev-parse', 'HEAD'));
      if (!ordered) return;

      const main = git(w.repo, 'rev-parse', 'main');
      const late = '2999-01-01T00:00:00Z';
      const solved = {
        ...pr,
        headSha,
        headAt: late,
        pushedAt: late,
        parents: [main, theirs],
        earlier: [{ sha: theirs, at: '2026-01-01T00:00:00Z' }],
      };
      const landed = { repo: 'acme/app', number: 2, state: 'MERGED', mergeSha: main } as const;
      w.github?.set([solved, landed]);
      expect(await merge()).toContain('已合并');
    },
  );

  // The same, taken back.
  test('"solve the conflicts" ends with a "wait"', async () => {
    const w = await start();
    w.github?.set([{ repo: 'acme/app', number: 41, mergeable: 'CONFLICTING' }]);
    await say(w, `${PR} 是我的`);
    await say(w, '#41 合了吧，有冲突你解决');
    const merge = () => order(w, `merge ${PR} --words '#41 合了吧，有冲突你解决'`);
    expect(await merge()).toContain('no card');
    await say(w, '先别合');
    w.github?.set([{ repo: 'acme/app', number: 41 }]);
    expect(await merge()).toContain('they wrote since');
  });

  test('an order holds when Quoll brought main in after it, not when work was added', async () => {
    const w = await captainIn({ worker: 'pr-task', verifier: 'verify-pass' });
    await w.capJson`source add gh-mine --kind github-pr`;
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief hi --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await until('the task to pass', async () => (await now()).intent === 'done');
    const hub = join(w.home, '..', 'hub');
    execFileSync('git', ['clone', '-q', w.remote, hub]);
    const git = (...args: string[]) =>
      execFileSync('git', ['-C', hub, '-c', 'user.name=w', '-c', 'user.email=w@x.com', ...args], {
        encoding: 'utf8',
      }).trim();
    const head = () => {
      git('fetch', '-q');
      return git('rev-parse', `origin/${branchOf(task)}`);
    };
    const url = `https://github.com/acme/app/pull/1`;
    const old = head();
    const pr = { repo: 'acme/app', number: 1, headRef: branchOf(task), title: 'Greeting' };
    const poll = async (now: object) => {
      w.github?.set([{ ...pr, ...now }]);
      await w.capJson`source poll gh-mine`;
    };
    await poll({ headSha: old });
    await say(w, `merge ${url}`);

    // Another PR lands, and GitHub alone cannot merge this one any more.
    writeFileSync(join(hub, 'other.txt'), 'x\n');
    git('add', '-A');
    git('commit', '-qm', 'Add other.txt');
    git('push', '-q', 'origin', 'HEAD:main');
    await poll({ headSha: old, mergeable: 'CONFLICTING' });
    await until('main in the branch', () => head() !== old);

    const late = '2999-01-01T00:00:00Z';
    const newest = { headAt: late, pushedAt: late };
    await poll({ headSha: 'f'.repeat(40), ...newest, earlier: [{ sha: head(), at: late }] });
    expect(await order(w, `merge ${url} --words merge`)).toContain('after the person');
    // What was under Quoll's merge had not been there when they said it.
    await poll({ headSha: head(), ...newest, earlier: [{ sha: old, at: late }] });
    expect(await order(w, `merge ${url} --words merge`)).toContain('after the person');
    const seen = { sha: old, at: '2026-01-01T00:00:00Z' };
    await poll({ headSha: head(), ...newest, earlier: [seen] });
    expect(await order(w, `merge ${url} --words merge`)).toContain('Merged');

    w.github?.set([]);
    const merges = writes(w).length;
    // An agent solved a conflict: they need not have said so (`pr-conflict-later`), but then it is
    // merged only once Quoll has checked that very commit.
    const unseen = /its task is not done and checked|at another commit/;
    const landed = {
      repo: 'acme/app',
      number: 2,
      state: 'MERGED',
      mergeSha: 'a'.repeat(40),
    } as const;
    const solved = (parent: string) => {
      const by = { headSha: 'c'.repeat(40), parents: [old, parent], ...newest };
      w.github?.set([{ ...pr, ...by, earlier: [seen] }, landed]);
    };
    solved(landed.mergeSha);
    await say(w, `please merge ${url}`);
    expect(await order(w, `merge ${url} --words 'please merge'`)).toMatch(unseen);
    await say(w, `merge ${url}, and resolve any conflicts first`);
    // Something else than main was merged in.
    solved('b'.repeat(40));
    expect(await order(w, `merge ${url} --words 'resolve any'`)).toContain('after the person');
    expect(writes(w)).toHaveLength(merges);
    // A click holds after a solved conflict when the card said that nobody would ask again.
    const click = async (more: string) => {
      const card = `ask create 'Merge ${url}?${more}' --route-to user --options Merge --options No`;
      const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
      await w.capJson`ask answer ${id} --text Merge`;
      await until('the answer in the chat', async () =>
        (await rows(w)).some((m) => m.body.startsWith(`Answer to your question a_${id.slice(-8)}`)),
      );
      return order(w, `merge ${url} --words Merge`);
    };
    solved(landed.mergeSha);
    expect(await click('')).toMatch(unseen);
    const promise = ' If there are conflicts, I resolve them first, without asking you again.';
    expect(await click(promise)).toContain('Merged');
    // Solved in a task that began at main and merged the PR in.
    w.github?.set([
      {
        ...pr,
        headSha: 'd'.repeat(40),
        parents: [landed.mergeSha, old],
        ...newest,
        earlier: [seen],
      },
      landed,
    ]);
    expect(await click(promise)).toContain('Merged');
    // Real Claude, 12/30: solved on top of another PR, by its commit, which was squashed into main since.
    const onTop = (state: 'MERGED' | 'CLOSED') => {
      const [head, part, below] = ['e'.repeat(40), '1'.repeat(40), '2'.repeat(40)];
      const under = { sha: part, at: newest.headAt, parents: [below, old] };
      const by = { headSha: head, parents: [below, part], ...newest };
      const other = { ...landed, number: 3, state, headSha: below, mergeSha: '3'.repeat(40) };
      w.github?.set([{ ...pr, ...by, earlier: [under, seen] }, other]);
    };
    onTop('CLOSED');
    expect(await click(promise)).toContain('after the person');
    onTop('MERGED');
    expect(await click(promise)).toContain('Merged');
    // Real Claude, 12/30: the promise in the words of the card for #266.
    onTop('MERGED');
    const colon = ' #1 有冲突：我先解决，推到它的分支上，不再另问。';
    expect(await click(colon)).toContain('Merged');
    solved(landed.mergeSha);
    await say(w, `merge ${url} now, and resolve any conflicts first`);
    expect(await order(w, `merge ${url} --words 'merge ${url} now'`)).toContain('Merged');
  });
});
