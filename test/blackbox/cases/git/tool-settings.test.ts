import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, expect, test } from 'vitest';
import { z } from 'zod';
import { closeAllWorlds, world } from '../../harness.ts';

afterEach(closeAllWorlds);

const Task = z.object({ task: z.object({ id: z.string() }) });
const Verdicts = z.object({
  items: z.array(z.object({ result: z.string(), summary: z.string() })),
});

/** A build that works in the person's terminal failed in every task: "JAVA_HOME is not set". */
test('a check knows where the tools of the person are, and no password', async () => {
  const w = await world({
    agents: { worker: 'hand-over-text' },
    env: {
      CAPTAIN_AUTO_VERIFY: '1',
      JAVA_HOME: '/opt/jdk-21',
      GOPRIVATE: 'git.example.com',
      PIP_INDEX_URL: 'https://me:secret@pip.example.com/simple',
    },
  });
  const shows = 'echo "[$JAVA_HOME] [$GOPRIVATE] [$PIP_INDEX_URL]"; false';
  writeFileSync(join(w.home, 'config.json'), JSON.stringify({ verify: { commands: [shows] } }));
  const made = await w.capJson`task new App --phase approved --brief go --acceptance ok`;
  const { task } = Task.parse(made);
  await w.capJson`run start ${task.id}`;
  await expect
    .poll(
      async () => Verdicts.parse(await w.capJson`verdict list ${task.id}`).items[0]?.summary ?? '',
      { timeout: 30_000 },
    )
    .toContain('[/opt/jdk-21] [git.example.com] []');
});
