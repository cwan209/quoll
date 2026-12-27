// Exploratory round 178 (12/27): what an agent changed in `.git/config` stayed. The person's own
// commits were signed "Test <test@example.com>", and without `origin` the work got no PR.
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const git = (w: World, ...args: string[]) =>
  execFileSync('git', ['-C', w.repo, ...args], { encoding: 'utf8' }).trim();

/** Origin is at GitHub as far as git can tell: one on this disk would take the work without a PR. */
function atGithub(w: World): void {
  const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
  const script = `#!/bin/sh
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*) exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
  writeFileSync(join(bin, 'ssh'), script, { mode: 0o755 });
  git(w, 'remote', 'set-url', 'origin', 'git@github.com:acme/app.git');
}

describe.skipIf(!realDaemonAvailable())('an agent upset the settings', { timeout: 120_000 }, () => {
  test('its work gets a PR all the same, and the person their own name back', async () => {
    const w = await world({
      github: { viewer: 'luke' },
      agents: { worker: 'upset-settings', verifier: 'verify-pass' },
      env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
    });
    atGithub(w);
    git(w, 'config', 'user.email', 'ada@lovelace.dev');
    const before = git(w, 'config', '--local', '--list').split('\n').sort();
    const flags = ['--phase', 'approved', '--brief', 'go', '--acceptance', 'ok', '--json'];
    const made = await w.capArgv(['task', 'new', 'Upsets', ...flags]);
    const { data } = JSON.parse(made.stdout) as { data: { task: { id: string } } };
    await w.capJson`run start ${data.task.id}`;

    const creates = () =>
      (w.github?.calls() ?? []).filter((a) => a[0] === 'pr' && a[1] === 'create');
    await expect.poll(creates, { timeout: 60_000, interval: 250 }).toHaveLength(1);
    const after = git(w, 'config', '--local', '--list').split('\n').sort();
    expect(after.filter((l) => !l.startsWith('branch.quoll/'))).toEqual(before);
  });
});
