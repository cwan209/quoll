// Exploratory test, 12/27: GitHub refuses a push with a secret in any commit, or one against a rule
// of the repository. The person got all of git's output and a "Try again" that could not work.
import { execFileSync } from 'node:child_process';
import { rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Ask, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { branchOf, closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { until } from '../m3/live-tree.ts';

afterEach(closeAllWorlds);

const git = (w: World, ...args: string[]) =>
  execFileSync('git', ['-C', w.repo, ...args], { encoding: 'utf8' }).trim();

const RULES = `error: GH013: Repository rule violations found for refs/heads/x.
Review all repository rules at https://github.com/acme/app/rules?ref=x

`;
const SECRET = `${RULES}- GITHUB PUSH PROTECTION
  ————————————————
    Resolve the following violations before pushing again

    - Push cannot contain secrets

      —— Example API Token ————————
       locations:
         - commit: 1111111111111111111111111111111111111111
           path: work.txt:1

       (?) To push, remove secret from commit(s) or follow this URL to allow the secret.
       https://github.com/acme/app/security/secret-scanning/unblock-secret/2ab
`;

/** Origin is at GitHub as far as git can tell, and refuses with `says` what `refuses` matches. */
function atGithub(w: World, refuses: string, says: string): void {
  const bin = (w.env['PATH'] ?? '').split(':')[0] ?? '';
  const script = `#!/bin/sh
case "$*" in
  *git-upload-pack*) exec git upload-pack "${w.remote}" ;;
  *git-receive-pack*) exec git receive-pack "${w.remote}" ;;
esac
exit 255
`;
  writeFileSync(join(bin, 'ssh'), script, { mode: 0o755 });
  writeFileSync(join(w.remote, 'says'), says);
  const hook = `#!/bin/sh
while read -r old new ref; do
  if git log -p "$new" --not --all | grep -q "${refuses}"; then
    cat "${w.remote}/says" >&2
    exit 1
  fi
done
`;
  writeFileSync(join(w.remote, 'hooks/pre-receive'), hook, { mode: 0o755 });
  git(w, 'remote', 'set-url', 'origin', 'git@github.com:acme/app.git');
}

async function start(w: World): Promise<Task> {
  const { task } = await w.capJson<{
    task: Task;
  }>`task new One --phase approved --brief go --acceptance ok`;
  await w.cap`run start ${task.id}`;
  return task;
}

const cards = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.map((a) => a.body);

const setup = () =>
  world({
    github: { viewer: 'luke' },
    agents: { worker: 'commit-secret', verifier: 'verify-pass' },
    env: { CAPTAIN_AUTO_VERIFY: '1', CAPTAIN_AUTO_PR: '1' },
  });

describe.skipIf(!realDaemonAvailable())('a push GitHub refuses', { timeout: 120_000 }, () => {
  test('for a secret goes back to the agent, and the PR has the work without it', async () => {
    const w = await setup();
    atGithub(w, 'made-up-secret', SECRET);
    const task = await start(w);
    await until(
      'the PR',
      () =>
        Promise.resolve((w.github?.calls() ?? []).some((a) => a[0] === 'pr' && a[1] === 'create')),
      60_000,
    );
    expect(git(w, 'log', '-p', '--format=%s', `main..${branchOf(task)}`)).not.toContain('made-up');
    expect(await cards(w)).toEqual([]);
  });

  test('by a rule about something else says which, and where to change it', async () => {
    const w = await setup();
    atGithub(w, 'the work', `${RULES}- Branch name must match a given regex: ^fix/\n`);
    await start(w);
    await until('the card', async () => (await cards(w)).length > 0, 60_000);
    const [card] = await cards(w);
    expect(card).toMatch(
      /GitHub refuses it by a rule: Branch name must match a given regex: \^fix\/\. Change that at https:\/\/github\.com\/acme\/app\/rules\?ref=x, then try again\.\n/,
    );
  });

  // Exploratory round 204 (12/29): GitHub's setting about private emails stops every task alike.
  test('one card for a setting that stops every task, and all go out once it is changed', async () => {
    const w = await setup();
    atGithub(w, 'the work', 'error: GH007: Your push would publish a private email address.\n');
    const tasks = [await start(w), await start(w), await start(w)];
    const waits = async () => {
      const said = await Promise.all(tasks.map((t) => w.cap`task history ${t.id}`));
      return said.filter((h) => h.stdout.includes('private email')).length;
    };
    await until('all three to be refused', async () => (await waits()) === 3, 60_000);
    expect(await cards(w)).toHaveLength(1);
    rmSync(join(w.remote, 'hooks/pre-receive'));
    const { items } = await w.capJson<{ items: Ask[] }>`ask list --state open`;
    await w.cap`ask answer ${items[0]?.id ?? ''} --text ${'Try again'}`;
    const prs = () =>
      (w.github?.calls() ?? []).filter((a) => a[0] === 'pr' && a[1] === 'create').length;
    await until('three PRs', () => Promise.resolve(prs() === 3), 60_000);
    await until('no card', async () => (await cards(w)).length === 0, 30_000);
  });
});
