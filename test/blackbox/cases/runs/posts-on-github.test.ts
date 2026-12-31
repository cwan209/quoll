// What an agent may write on GitHub, where it stands under the person's own name.
import type { Ask, Run, Task } from '@captain/protocol';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

const PR = 'https://github.com/acme/app/pull/41';
const REPLIES = 'repos/acme/app/pulls/41/comments/77/replies';

async function until<T>(what: string, fn: () => Promise<T | undefined>): Promise<T> {
  const end = Date.now() + 20_000;
  for (;;) {
    const got = await fn();
    if (got !== undefined) return got;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

/** A worker on a task with this brief, and what the hook says before a command of its. */
async function worker(brief: string) {
  const w = await world({
    github: { viewer: 'luke' },
    agents: { worker: 'captain-exec', captain: 'captain-exec', verifier: 'verify-pass' },
  });
  const { task } = await w.capJson<{
    task: Task;
  }>`task new Greeting --phase approved --brief ${brief} --acceptance ok`;
  const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
  const [input, script, out] = ['call.json', 'call.sh', 'call.out'].map((f) => join(w.home, f));
  if (input === undefined || script === undefined || out === undefined) throw new Error('paths');
  writeFileSync(
    script,
    `capi hook PreToolUse --starts <${input} >${out}.tmp; mv ${out}.tmp ${out}\n`,
  );
  const before = async (command: string) => {
    rmSync(out, { force: true });
    const call = { hook_event_name: 'PreToolUse', tool_name: 'Bash', tool_input: { command } };
    writeFileSync(`${input}.tmp`, JSON.stringify(call));
    renameSync(`${input}.tmp`, input);
    await w.capJson`run send ${run.id} --text ${`RUN sh ${script}`}`;
    return until('the hook', () =>
      Promise.resolve(existsSync(out) ? readFileSync(out, 'utf8') : undefined),
    );
  };
  return { w, before };
}

describe.skipIf(!realDaemonAvailable())('words on GitHub', { timeout: 120_000 }, () => {
  // Luke, 12/31: "too many limits". Each comment was a card, and its words were compared.
  test("are the agent's to post, while a verdict on a PR is the person's", async () => {
    const { w, before } = await worker('Fix the 409. A reviewer had a question.');
    for (const free of [
      `gh api ${REPLIES} -f body='It gets a 409.'`,
      `gh pr comment ${PR} --body-file x.md`,
      `gh pr view ${PR} --comments`,
    ])
      expect(await before(free)).toBe('');
    for (const verdict of [
      `gh pr review ${PR} --approve`,
      `gh pr review ${PR} --request-changes --body no`,
    ])
      expect(await before(verdict)).toContain("the person's own word");
    expect((await w.capJson<{ items: Ask[] }>`ask list --state open`).items).toEqual([]);
  });

  // A worker was started to answer what another one had written (real Claude, 12/25).
  test('do not come back as news, while words the person wrote on GitHub do', async () => {
    const { w, before } = await worker('Fix the 409, then reply to the reviewer on PR #41.');
    const poll = async (...bodies: string[]) => {
      const said = bodies.map((body, n) => ({ id: n + 1, author: 'luke', body }));
      w.github?.set([{ repo: 'acme/app', number: 41, comments: said }]);
      await w.capJson`source poll gh-mine`;
    };
    await w.capJson`source add gh-mine --kind github-pr`;
    await w.cap`watch add --source gh-mine --match ${{ kind: { eq: 'pr.commented' } }} --actions ${[{ do: 'ask_user' }]}`;
    await poll();
    expect(await before(`gh pr comment ${PR} --body 'It gets a 409.'`)).toBe('');
    const news = async () =>
      (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.filter(
        (a) => a.kind === 'event',
      );
    await poll('It gets a 409.');
    expect(await news()).toEqual([]);
    await poll('It gets a 409.', 'Please rename it too.');
    expect((await news()).map((a) => a.body)).toEqual([
      expect.stringContaining('Please rename it too.'),
    ]);
  });
});
