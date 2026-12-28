// A thread's find, 12/28: every task asked origin for the newest code before it started, one after the
// other. With a slow fetch, or no network, the third of three separate tasks waited for three of them.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

/** A world whose origin answers a fetch only once `hold` is gone, with `then`. */
async function slow(then: string) {
  const w = await world({
    agents: { worker: 'commit-task', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1' },
  });
  const [hold, asked, answers] = ['hold', 'asked', 'upload-pack'].map((f) => join(w.home, f)) as [
    string,
    string,
    string,
  ];
  writeFileSync(hold, '');
  const wait = `while [ -e "${hold}" ]; do sleep 0.1; done`;
  writeFileSync(answers, `#!/bin/sh\necho asked >> "${asked}"\n${wait}\n${then}\n`, {
    mode: 0o755,
  });
  execFileSync('git', ['-C', w.repo, 'config', 'remote.origin.uploadpack', answers]);
  const looks = () =>
    existsSync(asked) ? readFileSync(asked, 'utf8').trim().split('\n').length : 0;
  const approved = async (title: string) => {
    const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
    const out = await w.capArgv(['task', 'new', title, ...what]);
    const { id } = (JSON.parse(out.stdout) as { data: { task: Task } }).data.task;
    await w.capJson`plan approve ${id} --expect-version 0`;
    return id;
  };
  return {
    w,
    looks,
    approved,
    answer: () => {
      rmSync(hold);
    },
  };
}

describe.skipIf(!realDaemonAvailable())('a slow origin', { timeout: 120_000 }, () => {
  test.each([
    ['answers', 'exec git-upload-pack "$@"'],
    ['does not answer', 'exit 1'],
  ])('that %s is asked once for the tasks that start together', async (_, then) => {
    const { w, looks, approved, answer } = await slow(then);
    const ids = [await approved('First')];
    await until('the first look', () => Promise.resolve(looks() === 1));
    // Approved after that look began, so they need another one, but no more than that.
    for (const title of ['Second', 'Third', 'Fourth']) ids.push(await approved(title));
    answer();
    for (const id of ids) {
      await until(id, async () => (await node(w, id)).intent === 'done');
    }
    expect(looks()).toBe(2);
  });
});
