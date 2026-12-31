// The person pushed a branch of their own with Run and had asked for its PR. A worker asked on a card
// whether to open it (real Claude, 12/29): Quoll opens the draft itself, from that branch only.
import type { CaptainMessage } from '@captain/protocol';
import { execFileSync } from 'node:child_process';
import { existsSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const rows = async (w: World) =>
  (await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`).items;

/** The person writes `text`, and Quoll runs `command`, which stands in a file: not in their words. */
async function say(w: World, text: string, command: string): Promise<void> {
  const ended = async () => (await rows(w)).filter((m) => m.body === 'ran it').length;
  const before = await ended();
  const script = join(w.home, 'order.sh');
  const over = join(w.home, 'over');
  rmSync(over, { force: true });
  writeFileSync(script, `${command}\ntouch '${over}'\n`);
  await w.capJson`captain send ${`${text}\nRUN sh ${script}`}`;
  const end = Date.now() + 30_000;
  while (!existsSync(over) || (await ended()) <= before) {
    if (Date.now() > end) throw new Error('timed out waiting for the end of that turn');
    await new Promise((r) => setTimeout(r, 100));
  }
}

describe.skipIf(!realDaemonAvailable())('a PR from their own branch', { timeout: 120_000 }, () => {
  test('Quoll opens the draft of the branch they pushed with Run, and no other', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'commit-once' },
    });
    const git = (...args: string[]) =>
      execFileSync('git', ['-C', w.repo, '-c', 'user.name=l', '-c', 'user.email=l@x.y', ...args], {
        encoding: 'utf8',
      });
    const here = git('branch', '--show-current').trim();
    for (const branch of ['fix/login', 'fix/other']) {
      git('checkout', '-q', '-b', branch, here);
      git('commit', '-q', '--allow-empty', '-m', `work on ${branch}`);
    }
    git('push', '-q', 'origin', 'fix/login', 'fix/other');
    git('checkout', '-q', here);
    const created = () => (w.github?.calls() ?? []).filter((a) => a[1] === 'create');
    const order = (branch: string) =>
      `capi captain open-pr ${branch} --words 'raise the PR then' --title 'Fix the login'`;

    await say(w, 'give me the push command and raise the PR then', order('fix/login'));
    expect(created()).toEqual([]);

    await w.capJson`captain ran ${'git push origin fix/login'} --exit-code 0 --output done`;
    await say(w, 'thanks', order('fix/other'));
    expect(created()).toEqual([]);
    await say(w, 'thanks', order('fix/login'));
    expect(created()).toHaveLength(1);
    expect(created()[0]).toEqual(expect.arrayContaining(['--draft', '--head', 'fix/login']));
    const open = await w.capJson<{ items: unknown[] }>`ask list --state open`;
    expect(open.items).toEqual([]);
  });

  // Real Claude, 12/31: it had made and pushed the branch for that very order, and was refused.
  test('the branch Quoll made and pushed for the order needs no card', async () => {
    const w = await world({ github: { viewer: 'luke' }, agents: { captain: 'captain-exec' } });
    const git = `git -C "${w.repo}" -c user.name=l -c user.email=l@x.y`;
    const make = (branch: string) =>
      `${git} checkout -q -b ${branch} && ${git} commit -q --allow-empty -m 'say it' && ${git} push -q -u origin ${branch} && ${git} checkout -q -`;
    const words = 'open a PR for that sentence';
    const open = (branch: string) =>
      `capi captain open-pr ${branch} --words '${words}' --title 'Say it'`;
    const created = () => (w.github?.calls() ?? []).filter((a) => a[1] === 'create');
    await say(w, 'good morning', make('fix/older'));
    await say(
      w,
      words,
      `sleep 1.1; ${open('fix/older')}; ${make('fix/sentence')}; ${open('fix/sentence')}`,
    );
    expect(created()).toHaveLength(1);
    expect(created()[0]).toEqual(expect.arrayContaining(['--draft', '--head', 'fix/sentence']));
  });
});
