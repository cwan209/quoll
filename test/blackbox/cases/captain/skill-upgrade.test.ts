// The daemon writes the task-sizing skill once and keeps a file the person edited; a file still
// byte for byte an earlier default is brought up to date, else an install made before a rule never
// gets it. task-sizing-1220.txt is such a default, one that skills.rs lists: kept whole, so that a
// change of today's text breaks nothing here.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { REPO_ROOT, closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';

afterEach(closeAllWorlds);

/** In today's default only: work is sized by what one session holds, not by its parts (12/21). */
const NEWEST = 'Size the work, not the spec.';
const CURRENT = readFileSync(
  join(REPO_ROOT, 'rust/crates/captain-daemon/src/domains/captain/task_sizing.md'),
  'utf8',
);
const EARLIER = readFileSync(join(import.meta.dirname, 'task-sizing-1220.txt'), 'utf8');

async function until(what: string, fn: () => boolean, ms = 30_000): Promise<void> {
  const end = Date.now() + ms;
  while (!fn()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

describe.skipIf(!realDaemonAvailable())('task-sizing skill upgrade', { timeout: 90_000 }, () => {
  test.each([
    ['an untouched earlier default is updated', EARLIER, CURRENT],
    ['an edited skill is kept', `${EARLIER}\n- Mine.\n`, `${EARLIER}\n- Mine.\n`],
  ])('%s', async (_name, before, after) => {
    const w = await world({ agents: { captain: 'captain' } });
    const skill = join(w.home, 'skills', 'task-sizing', 'SKILL.md');
    mkdirSync(join(w.home, 'skills', 'task-sizing'), { recursive: true });
    writeFileSync(skill, before);
    await w.capJson`captain send ${'hello'}`;
    const inputs = () =>
      w
        .agentLog()
        .filter((e) => e.t === 'input')
        .map((e) => String(e['text']));
    await until('the first message', () => inputs().length >= 1);
    expect(readFileSync(skill, 'utf8')).toBe(after);
    // Captain's instructions carry the skill's text as it is after the upgrade.
    const args = (w.agentLog().find((e) => e.t === 'start')?.['args'] ?? []) as string[];
    const instructions = args[args.indexOf('--append-system-prompt') + 1] ?? '';
    expect(instructions.includes(NEWEST)).toBe(after === CURRENT);
  });
});
