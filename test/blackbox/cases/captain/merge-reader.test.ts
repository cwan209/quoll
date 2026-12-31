// Luke 12/27: a small model reads what the fixed patterns for a merge do not know. The daemon checks
// that the words it goes by are the person's, and lets it overrule no outright "not yet".
import type { Ask, CaptainMessage, Task } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import {
  chmodSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, afterEach, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, world, type World } from '../../harness.ts';

const dir = mkdtempSync(join(tmpdir(), 'merge-reader-'));
afterEach(closeAllWorlds);
afterAll(() => {
  rmSync(dir, { recursive: true, force: true });
});

const url = (n: number) => `https://github.com/acme/app/pull/${n}`;
const [answer, asked] = [join(dir, 'answer.json'), join(dir, 'asked')];
/** As long as it is there, the model thinks. */
const thinks = join(dir, 'thinks');

/** A `claude` that says what `reads` wrote last, and keeps every question. */
function model(): string {
  const file = join(dir, 'claude');
  writeFileSync(
    file,
    `#!/bin/sh\ncat >> ${asked}\necho '=== end' >> ${asked}\nwhile [ -e ${thinks} ]; do sleep 0.1; done\ncat ${answer}\n`,
  );
  chmodSync(file, 0o755);
  return file;
}

function reads(say: Record<number, string>, quote: string, came = ''): void {
  const prs = Object.entries(say).map(([n, s]) => ({
    pr: `acme/app#${n}`,
    why: 'w',
    say: s,
    quote,
    came,
  }));
  writeFileSync(answer, JSON.stringify({ is_error: false, result: JSON.stringify({ prs }) }));
}

const questions = () =>
  existsSync(asked) ? readFileSync(asked, 'utf8').split('=== end\n').slice(0, -1) : [];

async function until(what: string, fn: () => Promise<boolean> | boolean): Promise<void> {
  const end = Date.now() + 30_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

async function say(w: World, text: string): Promise<void> {
  await w.capJson`captain send ${text}`;
  const rows = async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;
  await until(`"${text}" in the chat`, async () => (await rows()).some((m) => m.body === text));
}

/** Quoll itself runs it: a loop it started before, as "RUN …" would be a newer message. */
async function run(w: World, command: string): Promise<string> {
  const [script, out] = [join(w.home, 'order.sh'), join(w.home, 'order.out')];
  rmSync(out, { force: true });
  writeFileSync(`${script}.tmp`, `${command} >${out}.tmp 2>&1; mv ${out}.tmp ${out}\n`);
  renameSync(`${script}.tmp`, script);
  await until('the order', () => existsSync(out));
  return readFileSync(out, 'utf8');
}

const merge = (w: World, n: number, words: string) =>
  run(w, `capi captain pr merge ${url(n)} --words '${words}'`);

/** Quoll runs what `run` gives it from here on. */
async function listens(w: World): Promise<void> {
  const [loop, script] = [join(w.home, 'loop.sh'), join(w.home, 'order.sh')];
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await say(w, `RUN nohup sh ${loop} >/dev/null 2>&1 &`);
}

async function start(): Promise<World> {
  rmSync(asked, { force: true });
  const w = await world({
    github: { viewer: 'luke' },
    agents: { captain: 'captain-exec' },
    env: { CAPTAIN_MERGE_READER: '1', CAPTAIN_CLAUDE_PATH: model() },
  });
  await listens(w);
  // All open, one of them a colleague's, so that nothing but the words says which is meant.
  w.github?.set([
    { repo: 'acme/app', number: 41, title: 'Spacing' },
    { repo: 'acme/app', number: 42, title: 'Colours' },
    { repo: 'acme/app', number: 43, title: 'Fonts', author: 'mara' },
  ]);
  await w.capJson`source add gh-mine --kind github-pr`;
  await w.capJson`source poll gh-mine`;
  return w;
}

// Real Claude, 12/30: five orders of one sentence were read five times, 7 s each.
test('PRs named by bare numbers, or just listed, are asked about at once', async () => {
  const w = await start();
  const about = () => questions().at(-1)?.split('# Asked about\n')[1];
  const words = '珠子店 41 42 送走吧，辛苦';
  await say(w, words);
  reads({ 41: 'no', 42: 'no' }, '');
  expect(await merge(w, 41, words)).toContain('Not done');
  expect(await merge(w, 42, words)).toContain('Not done');
  expect(questions()).toHaveLength(1);
  expect(about()).toContain('acme/app#41, acme/app#42');

  await run(w, `capi captain say '这两个现在都能合：[#41](${url(41)})、[#42](${url(42)})'`);
  const both = '这两个送走吧，辛苦';
  await say(w, both);
  expect(await merge(w, 41, both)).toContain('Not done');
  expect(await merge(w, 42, both)).toContain('Not done');
  expect(questions()).toHaveLength(2);
  expect(about()).toContain('acme/app#41, acme/app#42');
});

test('words no pattern knows are read once, and merge what the person named', async () => {
  const w = await start();
  const words = '#41 跟 #42 送走吧，辛苦';
  await say(w, words);
  reads({ 41: 'merge', 42: 'merge', 43: 'no' }, words);
  expect(await merge(w, 41, words)).toContain('已合并');
  expect(await merge(w, 42, words)).toContain('已合并');
  expect(questions()).toHaveLength(1);
  // A "no" is looked at again when others are gone: it may have waited for them (real Claude, 12/29).
  expect(await merge(w, 43, words)).toContain('Not done');
  expect(await merge(w, 43, words)).toContain('Not done');
  expect(questions()).toHaveLength(2);
  expect(questions()[0]).toContain('acme/app#43 Fonts (opened by mara)');
  expect(questions()[0]).toContain(`PERSON: ${words}`);
});

test('each number of "42 43 绿了就合" is ordered', async () => {
  const w = await start();
  // The second cost a card, three of three (real Claude, 12/29); #43 is a colleague's, so it has to be named.
  const words = '42 43 绿了就合';
  await say(w, words);
  reads({ 42: 'after_checks', 43: 'after_checks' }, words);
  expect(await merge(w, 42, words)).toContain('once its checks have passed');
  expect(await merge(w, 43, words)).toContain('once its checks have passed');
});

test('an order that waits for another PR goes once that one is merged', async () => {
  const w = await start();
  const words = '#42 前面的都合完了就把它也合了';
  await say(w, words);
  reads({ 41: 'no', 42: 'no', 43: 'no' }, words);
  expect(await merge(w, 42, words)).toContain('Not done');
  w.github?.set([
    { repo: 'acme/app', number: 41, title: 'Spacing', state: 'MERGED' },
    { repo: 'acme/app', number: 42, title: 'Colours' },
  ]);
  reads({ 42: 'merge' }, words);
  expect(await merge(w, 42, words)).toContain('已合并');
});

// Real Claude, 12/29: "53 前面的都合完了 就合 53" was a "no", as lower numbers were open; #53 stood on #52 alone.
test('the model sees which PR another one stands on', async () => {
  const w = await start();
  const below = { repo: 'acme/app', number: 41, title: 'Spacing', headRef: 'spacing' };
  const upper = { repo: 'acme/app', number: 42, title: 'Colours', baseRef: 'spacing' };
  w.github?.set([below, upper]);
  const words = '#42 前面的都合完了就把它也合了';
  await say(w, words);
  reads({ 42: 'no' }, '');
  expect(await merge(w, 42, words)).toContain('Not done');
  expect(questions()[0]).toContain('Colours (opened by luke, stands on #41, which is open)');
  expect(questions()[0]).toContain('Spacing (opened by luke)');

  w.github?.set([{ ...below, state: 'MERGED' }, upper]);
  reads({ 42: 'merge' }, words);
  expect(await merge(w, 42, words)).toContain('已合并');
  expect(questions()[1]).toContain('Colours (opened by luke, stands on #41, which is merged)');
});

test('what they write while the model reads counts too', async () => {
  const w = await start();
  /** What the merge of `n` says when they write `meanwhile` as the model reads. */
  const during = async (n: number, meanwhile: string) => {
    const words = `#${n} 送走吧`;
    await say(w, words);
    reads({ [n]: 'merge' }, words);
    const before = questions().length;
    writeFileSync(thinks, '');
    const said = merge(w, n, words);
    await until('the model', () => questions().length > before);
    await say(w, meanwhile);
    rmSync(thinks);
    return said;
  };
  expect(await during(42, '辛苦了，我去吃饭')).toContain('已合并');
  expect(await during(41, '等等，先别合')).toContain('Not done');
});

test('a yes of the model alone merges nothing', async () => {
  const w = await start();
  await say(w, '#41 看着不错');
  // Not their words.
  reads({ 41: 'merge' }, '#41 送走吧');
  expect(await merge(w, 41, '#41 看着不错')).toContain('Not done');
  // Held up outright, before or after.
  await say(w, '#41 送走吧');
  await say(w, '等等，先别合');
  reads({ 41: 'merge' }, '#41 送走吧');
  expect(await merge(w, 41, '#41 送走吧')).toContain('Not done');
  // A colleague's PR that nobody named.
  await say(w, '好了，全都送走吧');
  reads({ 43: 'merge' }, '全都送走吧');
  expect(await merge(w, 43, '全都送走吧')).toContain('Not done');
  // No answer that can be read.
  writeFileSync(answer, 'Not logged in');
  await say(w, '#42 送走吧');
  expect(await merge(w, 42, '#42 送走吧')).toContain('capi ask create');
});

test('what waits for the checks waits, and words the patterns know ask no model', async () => {
  const w = await start();
  const words = '#41 等它跑完，全绿就送走';
  await say(w, words);
  reads({ 41: 'after_checks' }, words);
  expect(await merge(w, 41, words)).toContain('once its checks have passed');
  await say(w, '把 #42 合并了吧');
  const before = questions().length;
  expect(await merge(w, 42, '把 #42 合并了吧')).toContain('已合并');
  expect(questions()).toHaveLength(before);
});

// Real Claude, 12/28: both cost a second click.
test('a short order beside other talk counts, and one click closes the two PRs of a card', async () => {
  const w = await start();
  const words = '41 进。本地的店加客户报错了，咋回事';
  await say(w, words);
  reads({ 41: 'merge' }, '41 进');
  expect(await merge(w, 41, words)).toContain('已合并');
  expect(questions()).toHaveLength(1);

  const question = `关闭珠子店的 #42 和 #43 吗？ ${url(42)} ${url(43)}`;
  const card = `ask create '${question}' --route-to user --options 两个都关 --options 都留着`;
  const id = /a_[0-9a-f]+/.exec(await run(w, `capi ${card} --json`))?.[0] ?? '';
  await w.capJson`ask answer ${id} --text 两个都关`;
  for (const n of [42, 43]) {
    expect(await run(w, `capi captain pr close ${url(n)} --words 两个都关`)).toContain('已关闭');
  }
});

// Real Claude, 12/28 and 12/29: a card asked each time.
test('an order to close in words no pattern knows needs no card', async () => {
  const w = await start();
  const words = '41 42 是我自己弄着玩的 关了吧';
  const says = (say: string, quote: string) => {
    const result = JSON.stringify({ why: 'w', say, quote });
    writeFileSync(answer, JSON.stringify({ is_error: false, result }));
  };
  await say(w, words);
  says('no', '');
  expect(await run(w, `capi captain pr close ${url(41)} --words '${words}'`)).toContain('Not done');
  await say(w, '辛苦了');
  says('yes', '关闭它');
  expect(await run(w, `capi captain pr close ${url(41)} --words '${words}'`)).toContain('Not done');
  await say(w, '人员页快一点');
  says('yes', words);
  expect(await run(w, `capi captain pr close ${url(41)} --words '${words}'`)).toContain('已关闭');
  expect(questions().at(-1)).toContain('# What Quoll wants to do\nclose acme/app#41 ');
  // Asked of no model: they hold #42 since, and #43 they never named.
  const before = questions().length;
  await say(w, '42 先别关');
  for (const n of [42, 43]) {
    const no = await run(w, `capi captain pr close ${url(n)} --words '${words}'`);
    expect(no).toContain('Not done');
  }
  expect(questions()).toHaveLength(before);
});

// Real Claude, 12/31: two cards, for a yes to the words right above and for a choice of a card.
test('an answer to the comment shown, and a choice that drops one PR of two, need no card', async () => {
  const w = await start();
  const says = (quote: string) => {
    const result = JSON.stringify({ why: 'w', say: 'yes', quote });
    writeFileSync(answer, JSON.stringify({ is_error: false, result }));
  };
  const text = '@mara Could you take a look at this?';
  const comment = (t: string, words: string) =>
    run(w, `capi captain pr comment ${url(41)} --text '${t}' --words '${words}'`);
  const asks = `我可以在 [#41](${url(41)}) 下面留言：“${text}”\n\n要我在 #41 下面留这句话吗？`;
  await run(w, `capi captain say '${asks}'`);
  await say(w, '先别留');
  says('先别留');
  expect(await comment(text, '先别留')).toContain('Not done');
  expect(questions()).toHaveLength(0);
  await run(w, `capi captain say '${asks}'`);
  await say(w, '留吧');
  says('留吧');
  expect(await comment('@mara Please merge this.', '留吧')).toContain('Not done');
  expect(questions()).toHaveLength(0);
  expect(await comment(text, '留吧')).toContain('留言');
  expect(questions().at(-1)).toContain(`comment on acme/app#41: ${text}`);
  expect(await comment(text, '留吧')).toContain('Not done');

  const [keep, drop] = ['用 #42 的，#41 不要了', '用 #41 的，跟以前一样'];
  const card = `ask create '两个改了同一句，用哪句？ ${url(41)} ${url(42)}' --route-to user --options '${keep}' --options '${drop}'`;
  const id = /a_[0-9a-f]+/.exec(await run(w, `capi ${card} --json`))?.[0] ?? '';
  await w.capJson`ask answer ${id} --text ${keep}`;
  says('#41 不要了');
  expect(await run(w, `capi captain pr close ${url(41)} --words '${keep}'`)).toContain('已关闭');
});

// Real Claude, 12/31: two more cards, and one of them asked on for 16 minutes after the PR was closed.
test('a yes to a question that names two PRs, or to a card, needs no click', async () => {
  const w = await start();
  const says = (quote: string) => {
    const result = JSON.stringify({ why: 'w', say: 'yes', quote });
    writeFileSync(answer, JSON.stringify({ is_error: false, result }));
  };
  const cards = async () =>
    (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.map((a) => a.body);
  // Quoll ends the turn that started the loop: its question comes after that.
  await until('the end of the first turn', async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 20`).items.some(
      (m) => m.kind === 'assistant_text',
    ),
  );
  const both = `[#41](${url(41)}) 和 [#42](${url(42)}) 改了同一句。要合并 #42、关掉 #41 吗？`;
  await run(w, `capi captain say '${both}'`);
  const yes = '有道理，那就你那句';
  await say(w, yes);
  await run(
    w,
    `capi ask create '关闭 ${url(41)} 吗？' --route-to user --options 关闭 --options 留着`,
  );
  expect(await cards()).toHaveLength(1);
  says(yes);
  expect(await run(w, `capi captain pr close ${url(41)} --words '${yes}'`)).toContain('已关闭');
  expect(await cards()).toEqual([]);

  const text = '@mara This one is ready for you to look at.';
  const card = `在 ${url(43)} 下面留言：${text} 可以吗？ 这个 PR 换了字体。`;
  await run(w, `capi ask create '${card}' --route-to user --options 留言 --options 不留`);
  await run(w, `capi captain say '留言写好了，在「等你处理」里，你点一下我就发。'`);
  const so = '嗯 就这么跟她说';
  await say(w, so);
  says(so);
  const posted = await run(
    w,
    `capi captain pr comment ${url(43)} --text '${text}' --words '${so}'`,
  );
  expect(posted).toContain('留言');
  expect(questions().at(-1)).toContain('# Other questions of Quoll that wait for an answer\n- 在 ');
  expect(await cards()).toEqual([]);
});

test('a stop written while the model reads an order to close is heard', async () => {
  const w = await start();
  const words = '41 42 是我自己弄着玩的 关了吧';
  await say(w, words);
  const result = JSON.stringify({ why: 'w', say: 'yes', quote: words });
  writeFileSync(answer, JSON.stringify({ is_error: false, result }));
  writeFileSync(thinks, '');
  const said = run(w, `capi captain pr close ${url(41)} --words '${words}'`);
  await until('the model', () => questions().length === 1);
  await say(w, '等一下');
  rmSync(thinks);
  expect(await said).toContain('Not done');
});

// Real Claude, 12/29: the model said yes, and a card asked all the same.
test('a hold without a # ends with a yes without one', async () => {
  const w = await start();
  await say(w, '先别让 41 进，发货的人还没问');
  const words = '发货的人说 41 可以，合吧';
  await say(w, words);
  // Of another one: it held up all that was ordered before it.
  await say(w, '先别让 42 进，我还没看');
  reads({ 41: 'merge' }, words, '发货的人说 41 可以');
  expect(await merge(w, 41, words)).toContain('已合并');
});

// Real Claude, 12/29: both repositories had a #90, and "夜校的 90" was read as the one of the bead shop.
test('what Quoll calls a repository says whose number it is', async () => {
  const w = await start();
  const twin = 'https://github.com/acme/shop/pull/41';
  w.github?.set([
    { repo: 'acme/app', number: 41, title: 'Spacing' },
    { repo: 'acme/shop', number: 41, title: 'Till' },
  ]);
  await w.capJson`source poll gh-mine`;
  await run(
    w,
    `capi captain say '开着两个：
- 夜校 [#41 间距](${url(41)})：能合
- 珠子店 [#41 钱箱](${twin})：能合'`,
  );
  const words = '夜校的 41 送进去吧';
  await say(w, words);
  writeFileSync(
    answer,
    JSON.stringify({
      is_error: false,
      result: JSON.stringify({
        prs: ['app', 'shop'].map((r) => ({ pr: `acme/${r}#41`, say: 'merge', quote: words })),
      }),
    }),
  );
  const other = await run(w, `capi captain pr merge ${twin} --words '${words}'`);
  expect(other).toContain('Not done');
  expect(await merge(w, 41, words)).toContain('已合并');
});

// Real Claude, 12/29: "珠子店的 96 合，90 先别合" cost a card for #96, and a wait on another PR undid a click.
test('a hold of another PR without a # holds up nothing else', async () => {
  const w = await start();
  await say(w, `${url(41)} 和 ${url(42)} 是我的，${url(43)} 是 Mara 的`);
  const words = '41 送进去吧，42 先别合';
  await say(w, words);
  reads({ 41: 'merge', 42: 'no' }, '41 送进去吧');
  expect(await merge(w, 42, words)).toContain('Not done');
  await say(w, '43 等我看过再合');
  expect(await merge(w, 41, '41 送进去吧')).toContain('已合并');
  // Of both.
  await say(w, '42 送进去吧');
  await say(w, '43 先别合，42 也是');
  reads({ 42: 'merge' }, '42 送进去吧');
  expect(await merge(w, 42, '42 送进去吧')).toContain('Not done');
});

test('a wait on another PR leaves an order for when the checks have passed', async () => {
  const w = await start();
  // The chat has no link of #43 (real Claude, 12/29: such an order was forgotten, three of three).
  const seen = async (checks: string) => {
    w.github?.set([
      { repo: 'acme/app', number: 41, title: 'Spacing', checks },
      { repo: 'acme/app', number: 43, title: 'Fonts' },
    ]);
    await w.capJson`source poll gh-mine`;
  };
  await seen('PENDING');
  await say(w, '#41 绿了就合');
  expect(await merge(w, 41, '#41 绿了就合')).toContain('once its checks have passed');
  await say(w, '43 等我看过再合');
  await say(w, '43 检查过了怎么办，你先问我一句，不要放卡片');
  await seen('SUCCESS');
  const told = async () =>
    (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some((m) =>
      m.body.includes('The checks of acme/app#41 have passed, and the person waits for that.'),
    );
  await until('the news of the checks', told);
  expect(await merge(w, 41, '#41 绿了就合')).toContain('已合并');
});

// Real Claude, 12/30: ordered, then "the rest tomorrow", then its checks failed. Nobody ever said so. Nor after
// "401 先别合", a number that no PR has.
test.each(['那行，其余的明天再说', '夜校 401 先别合'])(
  'failed checks are told after "%s"',
  async (later) => {
    const w = await start();
    const seen = async (checks: string) => {
      w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
      await w.capJson`source poll gh-mine`;
    };
    await seen('PENDING');
    await say(w, '#41 绿了就合');
    expect(await merge(w, 41, '#41 绿了就合')).toContain('once its checks have passed');
    await say(w, later);
    await seen('FAILURE');
    const told = async () =>
      (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some(
        (m) =>
          m.body.includes('The checks of acme/app#41 have failed') &&
          m.body.includes('ask whether you should fix it'),
      );
    await until('the news of the checks', told);
  },
);

// Real Claude, 12/30: a card for each of the first repository, and one where the model had added the place.
test('an order for two places counts for both, and a place the model adds does no harm', async () => {
  const w = await start();
  await say(w, `${url(41)} ${url(42)} 是珠子店的`);
  const words = '珠子店 41 42 夜校 96 97 都合了吧';
  await say(w, words);
  reads({ 41: 'merge' }, words);
  expect(await merge(w, 41, words)).toContain('已合并');
  await say(w, '43 也合了');
  reads({ 43: 'merge' }, '珠子店 43 也合了');
  expect(await merge(w, 43, '43 也合了')).toContain('已合并');
});

// Real Claude, 12/30: four PRs of two shops cost a card each, though the model had read the slip as one.
test('a hold of a number no PR has holds nothing up once the model has read it', async () => {
  const w = await start();
  const seen = async (checks: string) => {
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
    await w.capJson`source poll gh-mine`;
  };
  await seen('PENDING');
  const words = '#41 合了吧';
  await say(w, words);
  expect(await merge(w, 41, words)).toContain('once its checks have passed');
  await say(w, '夜校 499 先别合');
  await seen('SUCCESS');
  reads({ 41: 'merge' }, words);
  expect(await merge(w, 41, words)).toContain('已合并');
});

// Real Claude, 12/30: six cards for three PRs, from the answer to Quoll's own question on.
test('a yes to a question about several counts for each, and a hold of others leaves it', async () => {
  const w = await start();
  const seen = async (checks: string) => {
    w.github?.set([41, 42, 44, 45].map((number) => ({ ...yours(number), checks })));
    await w.capJson`source poll gh-mine`;
  };
  const yours = (number: number) => ({ repo: 'acme/app', number, title: `Part ${String(number)}` });
  await seen('PENDING');
  await say(w, `${url(41)} ${url(42)} 合了吧`);
  await say(w, '先别合');
  const both = `[#41](${url(41)})、[#42](${url(42)})`;
  const asks = `这两个还要照原来说的，通过后就合吗？`;
  await run(w, `capi captain say '好，先不合。\n\n珠子店的 ${both} 也还没合，我一并停下。${asks}'`);
  const words = '对，那两个照旧，过了就合';
  await say(w, words);
  reads({ 41: 'after_checks', 42: 'after_checks' }, words);
  expect(await merge(w, 41, words)).toContain('once its checks have passed');
  expect(await merge(w, 42, words)).toContain('once its checks have passed');
  await say(w, '44 先别合，45 也是');
  await seen('SUCCESS');
  expect(await merge(w, 41, words)).toContain('已合并');
  await say(w, '44 先别合，42 也是');
  expect(await merge(w, 42, words)).toContain('Not done');
});

// Real Claude, 12/30: one answer of five counted, the one with every number in it.
test.each(['只有 44，那三个照旧，过了就合', '别的照旧，过了就合', '不用，那三个照旧，过了就合'])(
  'an order goes on after a hold of another, however they say it: %s',
  async (answer) => {
    const w = await start();
    const all = [39, 41, 42, 43, 44];
    const seen = async (checks: string) => {
      const pr = (number: number) => ({
        repo: 'acme/app',
        number,
        title: `P${String(number)}`,
        checks,
      });
      w.github?.set(all.map(pr));
      await w.capJson`source poll gh-mine`;
    };
    await seen('PENDING');
    await say(w, '41 42 43 都合了吧');
    await say(w, '44 也合');
    await say(w, '先别合');
    const link = (n: number) => `[#${String(n)}](${url(n)})`;
    // #39 is in the list, and they never said a word of it.
    const list = `- ${link(41)}、${link(42)}、${link(43)}\n- ${link(39)}`;
    const asks = `全部先不合。你说的是只有 ${link(44)}，还是下面这些也先别合？`;
    await run(w, `capi captain say '${asks}\n${list}'`);
    await say(w, answer);
    reads({ 39: 'after_checks', 41: 'after_checks', 42: 'after_checks' }, answer);
    expect(await merge(w, 41, answer)).toContain('once its checks have passed');
    expect(await merge(w, 42, answer)).toContain('once its checks have passed');
    expect(await merge(w, 39, answer)).toContain("the person's words");
    expect(await merge(w, 44, answer)).toContain('Not done');
    await seen('SUCCESS');
    expect(await merge(w, 41, answer)).toContain('已合并');
  },
);

// Real Claude, 12/30: seven cards for PRs whose order stood by the model's own word.
test.each([
  { says: '只有 44，别的照旧', quote: '41 42 43 都合了吧', words: '只有 44，别的照旧' },
  { says: '1', quote: '41 42 43 都合了吧', words: '41 42 43 都合了吧' },
  { says: '都合，44 也合', quote: '都合', words: '都合，44 也合' },
])('an order goes on when the model quotes the order itself: $says', async (answer) => {
  const w = await start();
  const seen = async (checks: string) => {
    const pr = (number: number) => ({ repo: 'acme/app', number, title: `P${String(number)}` });
    w.github?.set([41, 42, 43, 44].map((n) => ({ ...pr(n), checks })));
    await w.capJson`source poll gh-mine`;
  };
  await seen('PENDING');
  await say(w, '41 42 43 都合了吧');
  await say(w, '44 也合');
  await say(w, '先别合');
  const link = (n: number) => `[#${String(n)}](${url(n)})`;
  const rest = `${link(41)}、${link(42)}、${link(43)}`;
  const choices = `1. 只有 ${link(44)} 不合；${rest} 检查通过就合\n2. 四个都先不合`;
  await run(w, `capi captain say '你要哪一种？\n\n${choices}'`);
  await say(w, answer.says);
  reads({ 41: 'after_checks', 42: 'after_checks', 43: 'after_checks' }, answer.quote);
  expect(await merge(w, 41, answer.words)).toContain('once its checks have passed');
  expect(await merge(w, 42, answer.words)).toContain('once its checks have passed');
  await seen('SUCCESS');
  expect(await merge(w, 41, answer.words)).toContain('已合并');
  await say(w, '先别合');
  expect(await merge(w, 42, answer.words)).toContain('Not done');
});

// Real Claude, 12/30: three PRs, each with a card for it, and Quoll had asked itself.
test('an answer to a question put the other way round is an order as well', async () => {
  const w = await start();
  const seen = async (checks: string) => {
    w.github?.set(
      [41, 42].map((number) => ({
        repo: 'acme/app',
        number,
        title: `Part ${String(number)}`,
        checks,
      })),
    );
    await w.capJson`source poll gh-mine`;
  };
  await seen('PENDING');
  await say(w, `${url(41)} ${url(42)} 合了吧`);
  await say(w, '先别合');
  const both = `[#41](${url(41)})、[#42](${url(42)})`;
  await run(
    w,
    `capi captain say '好。\n\n珠子店的 ${both} 也先别合吗？你回我之前，这两个我也不动。'`,
  );
  const usual = '不用，那两个照旧，过了就合';
  await say(w, usual);
  reads({ 41: 'after_checks', 42: 'after_checks' }, usual);
  expect(await merge(w, 41, usual)).toContain('once its checks have passed');

  await seen('FAILURE');
  const change = `要我这样改 ${both} 的说明，推到这两个 PR 上，通过后合并吗？`;
  await run(w, `capi captain say '这两个还没合：检查没过，说明和测试写得不一样。\n\n${change}'`);
  const words = '不用改，就这样合吧';
  await say(w, words);
  reads({ 41: 'merge', 42: 'merge' }, words);
  expect(await merge(w, 41, words)).toContain('已合并');
  expect(await merge(w, 42, words)).toContain('已合并');
});

// Real Claude, 12/29: "嗯，112 也合" to such a question merged it 53 s before the checks were through.
test('a yes to a question no pattern knows waits for the checks when the model says so', async () => {
  const w = await start();
  const seen = async (checks: string) => {
    w.github?.set([{ repo: 'acme/app', number: 41, title: 'Spacing', checks }]);
    await w.capJson`source poll gh-mine`;
  };
  await seen('PENDING');
  await say(w, `${url(41)} 做完了吗`);
  await run(w, `capi captain say '#41 的测试又在跑。要是没问题，我替你收尾合进去？'`);
  const words = '好，合吧';
  await say(w, words);
  reads({ 41: 'after_checks' }, words);
  expect(await merge(w, 41, words)).toContain('once its checks have passed');
  await seen('SUCCESS');
  expect(await merge(w, 41, words)).toContain('已合并');
  expect(questions()).toHaveLength(1);
});

// Real Claude, 12/27: no model was asked, as Quoll had no PR there yet and had seen others elsewhere.
test('a PR on a card is known by it, and the wait for it names it for the yes', async () => {
  const w = await start();
  w.github?.set([
    { repo: 'acme/app', number: 43, title: 'Fonts', author: 'mara' },
    { repo: 'acme/door', number: 14, title: 'Reader' },
  ]);
  await w.capJson`source poll gh-mine`;
  await say(w, '#43 等 Wim 看过再合');
  const yes = 'Wim 看过后，合并 #43';
  const card = `ask create '${yes} 吗？ ${url(43)}' --route-to user --options '${yes}' --options 先不合并`;
  const id = /a_[0-9a-f]+/.exec(await run(w, `capi ${card} --json`))?.[0] ?? '';
  await w.capJson`ask answer ${id} --text ${yes}`;
  const words = 'Wim 那边过了，送进去，打扫那句以后再说';
  await say(w, words);
  reads({ 43: 'merge' }, words);
  expect(await merge(w, 43, words)).toContain('Not done');
  await say(w, '好了，送进去');
  reads({ 43: 'merge' }, words, 'Wim 那边过了');
  expect(await merge(w, 43, words)).toContain('已合并');
  expect(questions()).toHaveLength(2);
});

// Luke 12/27: "可以合，但 #71 那句先改成 X" needs no second yes once X is there. A card asked twice a day.
test('a change they wanted first is read beside their words, and then the order holds', async () => {
  const w = await start();
  await say(w, '#41 可以合，不过里面门铃那句要先改成在大厅也响');
  const words = '#41 可以合，不过里面门铃那句要先改成在大厅也响';
  reads({ 41: 'merge' }, words);
  // Nothing changed yet: no matter what the model says.
  expect(await merge(w, 41, words)).toContain('Not done');
  const file = (t: string) => [{ filename: 'bell.md', patch: `@@ -0,0 +1 @@\n+${t}` }];
  const [old, now] = ['1111111aaaa', '2222222bbbb'];
  const at = new Date(Date.now() + 1000).toISOString();
  const pr = {
    repo: 'acme/app',
    number: 41,
    headSha: now,
    headAt: at,
    pushedAt: at,
    earlier: [{ sha: old, at: '2026-01-01T00:00:00Z' }],
    files: { [old]: file('In the office.'), [now]: file('In the office and the hall.') },
  };
  w.github?.set([pr]);
  // By somebody else, for all that Quoll knows.
  expect(await merge(w, 41, words)).toContain('Not done');
  writeFileSync(join(w.home, 'pushed-to-prs.json'), JSON.stringify({ [now]: Date.now() }));
  w.github?.set([{ ...pr, checks: 'PENDING' }]);
  expect(await merge(w, 41, words)).toContain('once its checks have passed');
  expect(questions().at(-1)).toContain('bell.md, now:\n@@\n+In the office and the hall.');
  w.github?.set([{ ...pr, checks: 'SUCCESS' }]);
  await w.capJson`source poll gh-mine`;
  expect(await merge(w, 41, words)).toContain('已合并');
});

test.each([
  ['in the order', ['备份那页可以进，不过保留天数先从七天改成十四天']],
  // Known without a model, and older than the change.
  ['after the order', ['#1 合吧', '啊，保留天数先从七天改成十四天']],
  // Its own task changed it, and nothing asked GitHub what had (real Claude, 12/29).
  ['in a line of a list', ['1 #7 进\n2 #1 能合，不过那句太啰嗦，就写 fourteen days.']],
])(
  "a change wanted %s is known by its words, or by the task put below that PR's",
  { timeout: 90_000 },
  async (_, said) => {
    rmSync(asked, { force: true });
    const w = await world({
      github: { viewer: 'luke' },
      agents: {
        captain: 'captain-exec',
        worker: 'commit-task',
        leader: 'complete-task',
        verifier: 'verify-pass',
      },
      env: {
        CAPTAIN_MERGE_READER: '1',
        CAPTAIN_CLAUDE_PATH: model(),
        CAPTAIN_AUTO_VERIFY: '1',
        CAPTAIN_AUTO_PR: '1',
      },
    });
    await listens(w);
    await w.capJson`source add gh-mine --kind github-pr`;
    const isDone = async (id: string) =>
      (await w.capJson<{ task: Task }>`task get ${id}`).task.intent === 'done';
    // Of the same message as one that is not done until the end: the summary of both waits, the merge
    // does not (seven minutes, real Claude, 12/28).
    const make = (t: string) =>
      `capi task new ${t} --phase approved --brief hi --acceptance ok --verify tests`;
    await say(w, `RUN ${make('Backup')}; ${make('Slow')}`);
    const nodes = async () => (await w.capJson<{ nodes: Task[] }>`task tree`).nodes;
    await until('both tasks', async () => (await nodes()).length === 2);
    const task = (await nodes()).find((t) => t.title === 'Backup');
    if (task === undefined) throw new Error('no task');
    await w.capJson`run start ${task.id}`;
    await until('the task', () => isDone(task.id));
    const prs = async () =>
      (await w.capJson<{ items: { ref: string }[] }>`artifact list --task-id ${task.id}`).items;
    await until('its PR', async () => (await prs()).some((a) => a.ref === url(1)));
    const [words = '', wish = words] = said;
    for (const m of said) await say(w, m);
    const promise = await run(w, `capi captain merge-when-done ${task.id} --words '${wish}'`);
    expect(promise).toContain('announce no card');
    if (words.includes('#1 能合')) {
      // Taken up again itself, and done.
      for (const intent of ['todo', 'done']) {
        const v = (await w.capJson<{ task: Task }>`task get ${task.id}`).task.version;
        await w.capJson`task set ${task.id} --intent ${intent} --expect-version ${String(v)}`;
      }
    } else {
      const { task: below } = await w.capJson<{
        task: Task;
      }>`task new Fourteen --parent ${task.id} --phase approved --brief hi --acceptance ok`;
      await w.capJson`run start ${below.id}`;
      await until('the change', () => isDone(below.id));
      await w.capJson`run start ${task.id}`;
    }
    const file = (t: string) => [{ filename: 'backup.md', patch: `@@ -0,0 +1 @@\n+${t}` }];
    const [old, now] = ['1111111aaaa', '2222222bbbb'];
    const at = new Date(Date.now() + 1000).toISOString();
    w.github?.set([
      {
        repo: 'acme/app',
        number: 1,
        headRef: branchOf(task),
        headSha: now,
        headAt: at,
        pushedAt: at,
        checks: 'SUCCESS',
        earlier: [{ sha: old, at: '2026-01-01T00:00:00Z' }],
        files: { [old]: file('Kept for seven days.'), [now]: file('Kept for fourteen days.') },
      },
    ]);
    await w.capJson`source poll gh-mine`;
    // Quoll is told, so that it tries.
    const told = async () =>
      (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some(
        (m) => m.body.includes('is now done') && m.body.includes(`"${wish.replace('\n', ' ')}"`),
      );
    await until('the news with their words', told);
    expect((await nodes()).find((t) => t.title === 'Slow')?.intent).toBe('todo');
    reads({ 1: 'merge' }, words);
    expect(await merge(w, 1, words)).toContain('已合并');
    expect(questions().at(-1)).toContain('backup.md, now:\n@@\n+Kept for fourteen days.');
    // The one summary has them both.
    const slow = (await nodes()).find((t) => t.title === 'Slow');
    await w.capJson`task set ${slow?.id ?? ''} --intent done --expect-version ${String(slow?.version ?? 0)}`;
    await until('the summary', async () =>
      (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items.some((m) =>
        /"Slow"[\s\S]*to be told in the same message: "Backup"[\s\S]*one single message/.test(
          m.body,
        ),
      ),
    );
  },
);

// From the first push on it counted as Quoll's own, and what they had asked for was not looked for.
// The second is of 12/29: without a `#` the model was not shown the change, and a card asked.
test.each(['#41 小巴那页可以进，不过太长了，先精简精简', '41 挺好，就是太长，精简了就合吧'])(
  'a change they wanted in their own PR is pushed there and merged as told: %s',
  async (words) => {
    rmSync(asked, { force: true });
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'commit-once' },
      env: { CAPTAIN_MERGE_READER: '1', CAPTAIN_CLAUDE_PATH: model() },
    });
    await listens(w);
    await w.capJson`source add gh-mine --kind github-pr`;
    const git = (at: string, ...args: string[]) =>
      execFileSync(
        'git',
        ['-C', at, '-c', 'user.name=me', '-c', 'user.email=me@example.com', ...args],
        { encoding: 'utf8' },
      ).trim();
    git(w.repo, 'checkout', '-q', '-b', 'bus', 'main');
    writeFileSync(
      join(w.repo, 'bus.md'),
      'The small bus leaves every morning at eight, as always.\n',
    );
    git(w.repo, 'add', 'bus.md');
    git(w.repo, 'commit', '-qm', 'Bus');
    git(w.repo, 'push', '-q', 'origin', 'bus');
    git(w.repo, 'checkout', '-q', 'main');
    const old = git(w.repo, 'rev-parse', 'bus');
    const pr = { repo: 'acme/app', number: 41, title: 'Bus', headRef: 'bus' };
    w.github?.set([{ ...pr, headSha: old }]);
    await w.capJson`source poll gh-mine`;

    // To look at #41 is no leave to push there.
    await say(w, '参考 #41 的写法，再做一个库存页');
    const other = await w.capJson<{
      task: Task;
    }>`task new Stock --phase approved --brief ${`A stock page like #41`} --acceptance ok`;
    await w.capJson`run start ${other.task.id}`;
    const stock = async () => (await w.capJson<{ task: Task }>`task get ${other.task.id}`).task;
    await until('the stock page', async () => (await stock()).intent === 'verify');
    const refused = await w.cap`task push-to-pr ${other.task.id} ${url(41)}`;
    expect(refused.stderr).toContain('nothing the person said for this task names #41');

    await say(w, words);
    const { task } = await w.capJson<{
      task: Task;
    }>`task new Shorter --phase approved --brief ${`Shorten the page (PR: #41)`} --acceptance ok`;
    const promise = await run(w, `capi captain merge-when-done ${task.id} --words '${words}'`);
    expect(promise).toContain('announce no card');
    await w.capJson`run start ${task.id}`;
    const intent = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task.intent;
    await until('the work', async () => (await intent()) === 'verify');
    const tree = `${w.home}/worktrees/${task.id}`;
    git(tree, 'fetch', '-q', 'origin');
    git(tree, 'merge', '-q', '--no-edit', 'origin/bus');
    // The one that reads the wish for the push.
    const result = JSON.stringify({ say: 'yes', quote: words });
    writeFileSync(answer, JSON.stringify({ is_error: false, result }));
    const pushed = await w.cap`task push-to-pr ${task.id} ${url(41)}`;
    expect(pushed.stdout + pushed.stderr).toContain('bus');
    const now = git(tree, 'rev-parse', 'HEAD');
    const at = new Date(Date.now() + 1000).toISOString();
    const file = (t: string) => [{ filename: 'bus.md', patch: `@@ -0,0 +1 @@\n+${t}` }];
    w.github?.set([
      {
        ...pr,
        headSha: now,
        headAt: at,
        pushedAt: at,
        checks: 'SUCCESS',
        earlier: [{ sha: old, at: '2026-01-01T00:00:00Z' }],
        files: { [old]: file('It leaves every morning at eight.'), [now]: file('Daily at eight.') },
      },
    ]);
    await w.capJson`source poll gh-mine`;
    reads({ 41: 'merge' }, words);
    expect(await merge(w, 41, words)).toContain('已合并');
    expect(questions().at(-1)).toContain('bus.md, now:\n@@\n+Daily at eight.');
  },
);
