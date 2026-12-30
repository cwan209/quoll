// Exploratory round 243 (12/29): `origin` is the person's fork and `upstream` the project it comes
// from. gh then takes `upstream`, where the pushed branch is not, so no PR could be opened.
import { execFileSync } from 'node:child_process';
import { renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

test.skipIf(!realDaemonAvailable())(
  'a PR is opened where the branch was pushed, not in upstream',
  { timeout: 120_000 },
  async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'commit-task', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
    const gh = join(bin, 'gh');
    renameSync(gh, `${gh}.real`);
    // As the real gh: `GH_REPO`, or else the remote called upstream.
    const fake = `#!/bin/sh
case "$1 $2" in "pr create"|"pr list")
  [ "$GH_REPO" = github.com/acme/app ] || {
    [ "$2" = list ] && { echo '[]'; exit 0; }
    echo 'pull request create failed: GraphQL: Head ref must be a branch (createPullRequest)' >&2
    exit 1
  } ;;
esac
exec "${gh}.real" "$@"
`;
    writeFileSync(gh, fake, { mode: 0o755 });
    const ssh = `#!/bin/sh
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*) exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
    writeFileSync(join(bin, 'ssh'), ssh, { mode: 0o755 });
    const url = 'git@github.com:acme/app.git';
    execFileSync('git', ['-C', w.repo, 'remote', 'set-url', 'origin', url]);

    const theirs = 'git@github.com:project/app.git';
    execFileSync('git', ['-C', w.repo, 'remote', 'add', 'upstream', theirs]);

    const { task } = await w.capJson<{
      task: Task;
    }>`task new Greeting --phase approved --brief go --acceptance ok`;
    await w.capJson`run start ${task.id}`;
    const cards = async () => (await w.capJson<{ items: Ask[] }>`ask list --state open`).items;
    const said = async () => (await w.cap`task history ${task.id}`).stdout;
    await until(
      'a PR or a card',
      async () => (await said()).includes('PR attached') || (await cards()).length > 0,
      60_000,
    );
    expect((await cards()).map((c) => c.body)).toEqual([]);
    expect(await said()).toContain('https://github.com/acme/app/pull/1');
  },
);
