// A thread's find, 12/28, with real Yarn: settings that name `${NPM_TOKEN}` make every `yarn` command
// fail where it is not set, `yarn test` too. Agents and checks get no token, so nothing ever passed.
import { execFileSync } from 'node:child_process';
import { chmodSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { node, until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

/** Yarn as far as it matters here: it refuses without the variable, whatever it is asked for. */
const YARN = `#!/bin/sh
[ -n "\${NPM_TOKEN+set}" ] || { echo 'Failed to replace env in config: \${NPM_TOKEN}'; exit 1; }
echo "$1 [$NPM_TOKEN]" >> "$(dirname "$0")/yarn.log"
[ "$1" != install ] || mkdir -p node_modules
`;

test.skipIf(!realDaemonAvailable())(
  'a token that the settings name is empty for checks, and stays with the setup',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_SCHEDULER: '1', NPM_TOKEN: 's3cret' },
    });
    const yarn = join(w.home, '../bin/yarn');
    writeFileSync(yarn, YARN);
    chmodSync(yarn, 0o755);
    writeFileSync(join(w.repo, 'package.json'), '{"name":"app","version":"1.0.0"}');
    writeFileSync(join(w.repo, 'yarn.lock'), '');
    writeFileSync(join(w.repo, '.npmrc'), '//npm.example.com/:_authToken=${NPM_TOKEN}\n');
    writeFileSync(join(w.repo, '.gitignore'), 'node_modules\n');
    const me = ['-c', 'user.name=t', '-c', 'user.email=t@example.com'];
    const git = (...args: string[]) => execFileSync('git', ['-C', w.repo, ...me, ...args]);
    git('add', '-A');
    git('commit', '-qm', 'app');
    git('push', '-q', 'origin', 'HEAD');
    const config = { verify: { commands: ['yarn test'] } };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify(config));

    const what = ['--phase', 'draft', '--brief', 'go', '--acceptance', 'ok', '--json'];
    const out = await w.capArgv(['task', 'new', 'Add a page', ...what]);
    const { id } = (JSON.parse(out.stdout) as { data: { task: Task } }).data.task;
    await w.capJson`plan approve ${id} --expect-version 0`;
    await until('the task', async () => (await node(w, id)).intent === 'done');
    expect((await w.capJson<{ items: Ask[] }>`ask list`).items).toEqual([]);
    const log = join(w.home, '../bin/yarn.log');
    const ran = existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : [];
    expect(ran).toContain('install [s3cret]');
    expect(new Set(ran.filter((l) => l.startsWith('test')))).toEqual(new Set(['test []']));
  },
);
