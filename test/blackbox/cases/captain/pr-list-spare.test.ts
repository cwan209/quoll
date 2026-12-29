// Real Claude, 12/28: 14 lists of PRs in 23 minutes, seven of them with nothing new to do.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { CaptainMessage, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const url = (n: number) => `https://github.com/acme/app/pull/${String(n)}`;
const history = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

async function until(w: World, what: string): Promise<void> {
  await expect
    .poll(async () => (await history(w)).some((m) => m.body.startsWith(what)), { timeout: 30_000 })
    .toBe(true);
}

/** Quoll runs `command` in a loop it started before: as "RUN …" it would be a newer message. */
function run(w: World, command: string): void {
  const script = join(w.home, 'order.sh');
  writeFileSync(`${script}.tmp`, command);
  renameSync(`${script}.tmp`, script);
}

async function listens(w: World): Promise<void> {
  const [loop, script] = [join(w.home, 'loop.sh'), join(w.home, 'order.sh')];
  writeFileSync(
    loop,
    `while [ -e ${loop} ]; do\n  if [ -e ${script} ]; then mv ${script} ${script}.now; sh ${script}.now; fi\n  sleep 0.1\ndone\n`,
  );
  await w.capJson`captain send ${`RUN nohup sh ${loop} >/dev/null 2>&1 &`}`;
}

describe.skipIf(!realDaemonAvailable())('lists nobody needs', { timeout: 120_000 }, () => {
  test('after a merge here there is a new list only while another can be merged', async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
    const pr = async (number: number, mergeable: 'MERGEABLE' | 'CONFLICTING') => {
      const { task } = await w.capJson<{ task: Task }>`task new ${`T${String(number)}`}`;
      await w.capJson`artifact add ${url(number)} --task-id ${task.id} --kind pr`;
      return { repo: 'acme/app', number, headRef: branchOf(task), mergeable };
    };
    await listens(w);
    const all = [await pr(41, 'MERGEABLE'), await pr(42, 'MERGEABLE'), await pr(43, 'CONFLICTING')];
    w.github?.set(all);
    await w.capJson`source add gh-mine --kind github-pr`;
    await w.capJson`source poll gh-mine`;
    const list = `可以合 ${url(41)} ${url(42)}，先不合 ${url(43)}`;
    run(w, `capi captain say --pr-list '${list}'`);
    await until(w, 'pr-list ');
    const told = async () =>
      (await history(w)).filter(
        (m) => m.kind === 'user_text' && m.body.includes('since your list'),
      );
    const merge = async (n: number) => {
      const words = `合并 #${String(n)}`;
      await w.capJson`captain send ${words}`;
      await until(w, words);
      run(w, `capi captain pr merge ${url(n)} --words '${words}'`);
      await until(w, `已合并 [#${String(n)}`);
      await w.capJson`source poll gh-mine`;
    };
    await merge(41);
    await expect.poll(async () => (await told()).length, { timeout: 40_000 }).toBe(1);
    const body = (await told())[0]?.body ?? '';
    expect(body).toContain('since your list of PRs: acme/app#41.');
    expect(body).toContain('write nothing at all');
    await merge(42);
    await new Promise((r) => setTimeout(r, 30_000));
    expect((await told()).map((m) => m.body)).toHaveLength(1);
  });

  // Real Claude, 12/29: the same eight PRs, nine seconds after an answer that had them all.
  test('an answer that names all that is open counts as the list', async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
    await listens(w);
    const all = [41, 42, 43, 44].map((number) => ({ repo: 'acme/app', number }));
    const without = (gone: number[]) =>
      all.map((p) => (gone.includes(p.number) ? { ...p, state: 'MERGED' as const } : p));
    w.github?.set(all);
    await w.capJson`source add gh-mine --kind github-pr`;
    await w.capJson`source poll gh-mine`;
    run(w, `capi captain say --pr-list '可以合 ${all.map((p) => url(p.number)).join(' ')}'`);
    await until(w, 'pr-list ');
    const told = async () =>
      (await history(w)).filter(
        (m) => m.kind === 'user_text' && m.body.includes('since your list'),
      );
    w.github?.set(without([41]));
    run(w, `capi captain say '还开着的有 ${url(42)} ${url(43)} ${url(44)}，#41 已合并'`);
    await until(w, '还开着的有');
    await w.capJson`source poll gh-mine`;
    await new Promise((r) => setTimeout(r, 25_000));
    expect((await told()).map((m) => m.body)).toEqual([]);
    // That answer has #42 open.
    w.github?.set(without([41, 42]));
    await w.capJson`source poll gh-mine`;
    await expect.poll(async () => (await told()).length, { timeout: 40_000 }).toBe(1);
    // They are the person's own, and no task's.
    expect((await told())[0]?.body).toContain('- acme/app#43: ');
  });

  // Real Claude, 12/29: four lists in ten minutes named #43, which had to wait for #42 all the time.
  test('a part that waited for the merged one is told of though no list named it', async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
    await listens(w);
    const { task: top } = await w.capJson<{ task: Task }>`task new Fees`;
    const { task: other } = await w.capJson<{ task: Task }>`task new Other`;
    const prs = [];
    for (const [number, parent] of [
      [41, top.id],
      [42, top.id],
      [43, other.id],
    ] as const) {
      const made = await w.capJson<{
        task: Task;
      }>`task new ${`T${String(number)}`} --parent ${parent}`;
      await w.capJson`artifact add ${url(number)} --task-id ${made.task.id} --kind pr`;
      prs.push({ repo: 'acme/app', number, headRef: branchOf(made.task) });
    }
    w.github?.set(prs);
    await w.capJson`source add gh-mine --kind github-pr`;
    await w.capJson`source poll gh-mine`;
    run(w, `capi captain say --pr-list '可以合 ${url(41)}'`);
    await until(w, 'pr-list ');
    w.github?.set(prs.map((p) => (p.number === 41 ? { ...p, state: 'MERGED' as const } : p)));
    await w.capJson`source poll gh-mine`;
    const told = async () =>
      (await history(w)).find((m) => m.kind === 'user_text' && m.body.includes('since your list'))
        ?.body ?? '';
    await expect.poll(told, { timeout: 40_000 }).toContain('- acme/app#42: ');
    expect(await told()).not.toContain('acme/app#43');
  });

  // Real Claude, 12/29: "its checks still run, merge it then", and two minutes later that it can go.
  test('a PR whose first check begins with the merge below it is listed once it has passed', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...args]);
    mkdirSync(join(w.repo, '.github/workflows'), { recursive: true });
    writeFileSync(join(w.repo, '.github/workflows/ci.yml'), 'on: pull_request\n');
    git('add', '.github');
    git('-c', 'user.name=x', '-c', 'user.email=x@example.com', 'commit', '-qm', 'Add CI');
    git('push', '-q', 'origin', 'HEAD:main');
    await listens(w);
    await w.capJson`source add gh-mine --kind github-pr`;
    const heads = [];
    for (const n of [1, 2]) {
      const { task } = await w.capJson<{
        task: Task;
      }>`task new ${`T${String(n)}`} --phase approved --brief hi --acceptance ok`;
      await w.capJson`run start ${task.id}`;
      const prs = async () =>
        (await w.capJson<{ items: { ref: string }[] }>`artifact list --task-id ${task.id}`).items;
      await expect
        .poll(async () => (await prs()).some((a) => a.ref === url(n)), { timeout: 30_000 })
        .toBe(true);
      heads.push(branchOf(task));
    }
    const [one = '', two = ''] = heads;
    const look = async (first: 'OPEN' | 'MERGED', second?: string) => {
      const of = { repo: 'acme/app', mergeable: 'MERGEABLE' as const };
      w.github?.set([
        { ...of, number: 1, headRef: one, checks: 'SUCCESS', state: first },
        { ...of, number: 2, headRef: two, ...(second === undefined ? {} : { checks: second }) },
      ]);
      await w.capJson`source poll gh-mine`;
    };
    await look('OPEN');
    run(w, `capi captain say --pr-list '先合 ${url(1)}，再合 ${url(2)}'`);
    await until(w, 'pr-list ');
    const words = '合并 #1';
    await w.capJson`captain send ${words}`;
    await until(w, words);
    run(w, `capi captain pr merge ${url(1)} --words '${words}'`);
    await until(w, '已合并 [#1');
    const told = async () =>
      (await history(w))
        .filter((m) => m.kind === 'user_text' && m.body.includes('since your list'))
        .map((m) => m.body);
    await look('MERGED');
    // Longer than the news takes to come.
    await new Promise((r) => setTimeout(r, 25_000));
    expect(await told()).toEqual([]);
    await look('MERGED', 'PENDING');
    await new Promise((r) => setTimeout(r, 7000));
    expect(await told()).toEqual([]);
    await look('MERGED', 'SUCCESS');
    await expect.poll(async () => (await told()).length, { timeout: 40_000 }).toBe(1);
    expect((await told())[0]).toContain('The checks of acme/app#2 have passed');
  });

  test('a list begun before the person wrote is held back once', async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
    const say = `capi captain say --pr-list '可以合 ${url(41)}'`;
    await w.capJson`captain send ${`RUN sleep 4; ${say} >${w.home}/one 2>&1; ${say} >${w.home}/two 2>&1`}`;
    await new Promise((r) => setTimeout(r, 1500));
    await w.capJson`captain send ${'41 合了'}`;
    await until(w, 'pr-list ');
    const read = (f: string) => readFileSync(join(w.home, f), 'utf8');
    await expect.poll(() => existsSync(join(w.home, 'two')) && read('two') !== '').toBe(true);
    expect(read('one')).toContain('Not sent: the person wrote this');
    expect(read('one')).toContain('41 合了');
    expect(read('two')).not.toContain('Not sent');
  });

  // Real Claude, 12/29: three of three lists stood before the answer to what the person had just asked.
  test('a list written while the person waits for an answer follows that answer', async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
    const list = `可以合 ${url(41)}`;
    await w.capJson`captain send ${`RUN capi captain say --pr-list '${list}' >${w.home}/one 2>&1; sleep 7`}`;
    await expect.poll(() => existsSync(join(w.home, 'one')), { timeout: 30_000 }).toBe(true);
    await until(w, 'pr-list ');
    expect(readFileSync(join(w.home, 'one'), 'utf8')).toContain('Kept, not shown yet');
    const texts = (await history(w)).filter((m) => m.kind === 'assistant_text');
    expect(texts.at(-1)?.body).toBe(list);
    expect(texts.length).toBeGreaterThan(1);
  });
});
