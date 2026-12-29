// A push told in words no fixed pattern knows cost a card (12/29). A small model reads them first, as
// for a merge; an outright "don't" is never left to it.
import type { CaptainMessage, Task } from '@captain/protocol';
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

const dir = mkdtempSync(join(tmpdir(), 'push-reader-'));
afterEach(closeAllWorlds);
afterAll(() => {
  rmSync(dir, { recursive: true, force: true });
});
const [answer, asked] = [join(dir, 'answer.json'), join(dir, 'asked')];

/** A `claude` that says what `reads` wrote last, and keeps every question. */
function model(): string {
  const file = join(dir, 'claude');
  writeFileSync(file, `#!/bin/sh\ncat >> ${asked}\necho '=== end' >> ${asked}\ncat ${answer}\n`);
  chmodSync(file, 0o755);
  return file;
}
function reads(say: 'yes' | 'no', quote: string): void {
  const result = JSON.stringify({ why: 'w', say, quote });
  writeFileSync(answer, JSON.stringify({ is_error: false, result }));
}
const questions = () =>
  existsSync(asked) ? readFileSync(asked, 'utf8').split('=== end\n').slice(0, -1) : [];

async function until(what: string, fn: () => Promise<boolean>): Promise<void> {
  const end = Date.now() + 30_000;
  while (!(await fn())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

/** The person writes `text`, and Quoll tries to push `task` on these words. */
async function say(w: World, text: string, task: Task): Promise<void> {
  const ran = async () => {
    const all = await w.capJson<{ items: CaptainMessage[] }>`captain history --limit 200`;
    return all.items.filter((m) => m.body === 'ran it').length;
  };
  const before = await ran();
  const script = join(w.home, 'order.sh');
  writeFileSync(script, `capi task pr ${task.id} --words '${text}'\n`);
  await w.capJson`captain send ${`${text}\n> RUN sh ${script}`}`;
  await until('the end of that turn', async () => (await ran()) > before);
}

describe.skipIf(!realDaemonAvailable())('a push in new words', { timeout: 120_000 }, () => {
  test('is read once more before a card, unless they said no', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { captain: 'captain-exec', worker: 'commit-once' },
      env: {
        CAPTAIN_AUTO_VERIFY: '0',
        CAPTAIN_AUTO_PR: '1',
        CAPTAIN_MERGE_READER: '1',
        CAPTAIN_CLAUDE_PATH: model(),
      },
    });
    const { task } = await w.capJson<{
      task: Task;
    }>`task new ${'Connection stalls'} --phase approved --brief hi --acceptance ok`;
    const now = async () => (await w.capJson<{ task: Task }>`task get ${task.id}`).task;
    await w.capJson`run start ${task.id}`;
    await until('the work', async () => (await now()).intent === 'verify');
    const version = String((await now()).version);
    await w.capJson`task set ${task.id} --intent done --expect-version ${version}`;
    const created = () => (w.github?.calls() ?? []).filter((a) => a[1] === 'create');

    reads('yes', '先别推，出问题再说');
    await say(w, '先别推，出问题再说', task);
    expect(questions()).toHaveLength(0);
    reads('yes', 'push it');
    await say(w, '送上去吧，出问题再说', task);
    expect(questions()).toHaveLength(1);
    expect(created()).toEqual([]);

    const words = '推吧，出问题再说';
    reads('yes', words);
    await say(w, words, task);
    expect(questions()).toHaveLength(2);
    expect(questions()[1]).toContain('push the task "Connection stalls"');
    expect(questions()[1]).toContain(`PERSON: ${words}`);
    expect(created()).toHaveLength(1);
  });
});
