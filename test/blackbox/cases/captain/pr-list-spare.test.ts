// Real Claude, 12/28: 14 lists of PRs in 23 minutes, seven of them with nothing new to do.
import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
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
});
