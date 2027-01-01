// Luke 12/24: "Surely you don't need opus to just approve a pr". One thing the person asks for on a
// PR is done by Captain through the daemon. Whether they asked for it is Captain's to judge (Luke, 12/31); a merge
// waits for what the repository says it waits for.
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

    expect(await order(w, `approve ${PR} ${words}`)).toContain('Approved');
    expect(writes(w)).toEqual([['pr', 'review', PR, '--approve']]);
    const told = (await rows(w)).filter((m) => m.origin === 'captain_say').map((m) => m.body);
    expect(told).toEqual([`Approved [#41 Spacing](${PR})`]);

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

  // Luke, 12/31: "留给claude判断". No list of words decides; commits pushed since need no new word.
  test('a merge in any wording is carried out, also when something was pushed since', async () => {
    const w = await start();
    const open = { repo: 'acme/app', title: 'Part', baseRef: 'main' };
    const late = { headAt: '2999-01-01T00:00:00Z', pushedAt: '2999-01-01T00:00:00Z' };
    w.github?.set([41, 42, 43].map((number) => ({ ...open, ...late, number })));
    await say(w, `${PR} 交了吧`);
    expect(await order(w, `merge ${PR} --words 交了吧`)).toContain('已合并');
    expect(writes(w)).toEqual([
      ['pr', 'merge', PR, '--squash', '--match-head-commit', '0000000aaaa'],
    ]);
    await say(w, '嗯，另外两个也收进去');
    for (const n of [42, 43]) {
      const url = PR.replace('41', `${n}`);
      expect(await order(w, `merge ${url} --words '另外两个也收进去'`)).toContain('已合并');
    }
  });

  test('a yes on a card is enough, and the card stands as what it rests on', async () => {
    const w = await start();
    const card = `ask create 'Merge ${PR}? The button turned red.' --route-to user --options Merge --options 'Leave it'`;
    const id = /a_[0-9a-f]+/.exec(await asCaptain(w, `capi ${card} --json`))?.[0] ?? '';
    await w.capJson`ask answer ${id} --text Merge`;
    await until('the answer in the chat', async () =>
      (await rows(w)).some((m) => m.body.startsWith('Answer to your question')),
    );
    const done = await order(w, `merge ${PR} --words Merge`);
    expect(done).toContain('Merged');
    expect(done).toContain(id);
  });

  test('a PR into the branch of another one is not merged there', async () => {
    const w = await start();
    await say(w, `merge ${STACKED}`);
    expect(await order(w, `merge ${STACKED} --words merge`)).toContain('not into main');
    await say(w, `comment on ${STACKED}: Colours are too dark`);
    await order(w, `comment ${STACKED} --words 'comment on' --text 'Colours are too dark'`);
    expect(writes(w)).toEqual([['pr', 'comment', STACKED, '--body=Colours are too dark']]);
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
    expect(await merge()).toContain('the checks of this PR failed');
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
  test('a plain order waits for checks that still run, unless they know it and want it now', async () => {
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
    expect(early).toContain('--anyway');
    expect(writes(w)).toEqual([]);
    await seen('FAILURE');
    await until('the news that one failed', () => told('acme/app#41'));
    expect(await merge('#41 合了吧')).toContain('the checks of this PR failed');
    await seen('SUCCESS');
    await until('the news that they passed', () => told('and the person waits for that'));
    expect(await merge('#41 合了吧')).toContain('已合并');

    const second = { repo: 'acme/app', number: 42, title: 'Colours', baseRef: 'main' };
    w.github?.set([{ ...second, checks: 'PENDING' }]);
    await w.capJson`source poll gh-mine`;
    await say(w, '#42 现在就合，不等检查');
    const now = `merge ${STACKED} --words '#42 现在就合，不等检查'`;
    expect(await order(w, now)).toContain('they have not yet');
    expect(await order(w, `${now} --anyway`)).toContain('已合并');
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
    expect(refused).toContain('the checks of this PR failed: `lint`');
    expect(refused).toContain('The same fails on main already');
    expect(refused).toContain('on no card');
    expect(await merge(two, '#41、#42、#43 都合了吧')).toContain('已合并');
    w.github?.set(prs);
    expect(await merge(three, '#41、#42、#43 都合了吧')).not.toContain('on main already');
    const asks = `[#41](${PR}) 的检查 lint 没通过。还要合吗？`;
    await asCaptain(w, `capi captain say '${asks}'`);
    await say(w, '合吧');
    expect(await order(w, `merge ${PR} --words 合吧 --anyway`)).toContain('已合并');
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

    test('through any talk about other things, and the news shows a "wait"', async () => {
      const { w, seen } = await begin();
      await say(w, '#41 绿了就合');
      expect(await order(w, `merge ${PR} --words '#41 绿了就合'`)).toContain('You get a message');
      for (const other of ['页脚改深一点', '再加个目录', '谢谢', '先别合']) await say(w, other);
      await seen('SUCCESS');
      const passed = 'The checks of acme/app#41 have passed';
      const news = async () => (await rows(w)).find((m) => m.body.includes(passed))?.body;
      await until('the news', async () => (await news()) !== undefined);
      expect(await news()).toContain('先别合');
      expect(await news()).toContain('holds this PR up or takes their order back');
      expect(writes(w)).toEqual([]);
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
      expect(news?.body).toContain('Words about another PR change nothing for this one');
    });

    // Real Claude, 12/30: ordered, then "the rest tomorrow", then its checks failed. Nobody ever said so.
    test('and told of when they failed', async () => {
      const { w } = await begin();
      await say(w, '#41 绿了就合');
      expect(await order(w, `merge ${PR} --words '#41 绿了就合'`)).toContain('You get a message');
      await say(w, '那行，其余的明天再说');
      w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks: 'FAILURE' }]);
      await w.capJson`source poll gh-mine`;
      const failed = 'The checks of acme/app#41 have failed';
      await until('the news', async () => (await rows(w)).some((m) => m.body.includes(failed)));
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

  // Luke, 12/31: "too many limits". Quoll words a comment itself, and nothing compares it.
  test('a comment goes out in the words of Quoll, once, and closes the card that shows it', async () => {
    const w = await start();
    const open = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.map((a) => a.body);
    const [ana, ben] = ['Yes, added.', 'They lose it.'];
    for (const [who, url, text] of [
      ['Ana', PR, ana],
      ['Ben', STACKED, ben],
    ] as const)
      await asCaptain(
        w,
        `capi ask create 'Answer ${who} on ${url} with this?\n\n"${text}"' --route-to user --options 'Post it' --options 'Leave it'`,
      );
    await say(w, '跟 Ana 说加好了');
    const post = (text: string) => order(w, `comment ${PR} --words 加好了 --text '${text}'`);
    expect(await post(ana)).toContain('留言');
    const first = ['pr', 'comment', PR, `--body=${ana}`];
    expect(writes(w)).toEqual([first]);
    expect(await open()).toEqual([expect.stringContaining('Ben')]);
    // Run once more, it says so and posts nothing; other words are another comment.
    const body = { id: 1, author: 'luke', body: ana, at: new Date().toISOString() };
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', comments: [body] }]);
    expect(await post(ana)).toContain('stand on the PR already');
    expect(writes(w)).toEqual([first]);
    await post('And it is tested.');
    expect(writes(w)).toHaveLength(2);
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
    expect(await order(w, `merge ${later} --words '都合了吧'`)).toContain('已合并');

    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', draft: true }]);
    await say(w, `merge ${PR}`);
    expect(await order(w, `merge ${PR} --words merge`)).toContain('did not open');
    expect(writes(w).at(-1)?.[2]).toBe(later);
  });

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

      await say(w, `${PR} 是我的`);
      await say(w, said);
      const ordered = said.includes('合了吧');
      if (how === 'merge tried first') {
        const refused = await merge();
        expect(refused).toContain('not mergeable');
        expect(refused).toContain('no card');
      }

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
});
