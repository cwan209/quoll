// Luke set the app to English and the agents went over to Chinese in the middle of the day (12/24):
// the daemon did not know the app's language, and a message with two Chinese characters in it carried
// an order to write the whole turn in Chinese. A task whose brief quoted a Chinese sentence did the
// same to its worker.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';

afterEach(closeAllWorlds);

const QUOTE = 'Use this sentence as the criterion: 每个子任务都要有验收标准';
const CHANGED = '[system] Your instructions changed since this session started';

const speak = (w: World, saved: Record<string, string>) => {
  writeFileSync(join(w.home, 'desktop-language.json'), JSON.stringify(saved));
};

async function until<T>(what: string, fn: () => T | false, ms = 30_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = fn();
    if (v !== false) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

const promptOf = (w: World, runId: string) =>
  until('the agent to start', () => {
    const args = w.agentLog().find((e) => e.t === 'start' && e['runId'] === runId)?.['args'];
    if (!Array.isArray(args)) return false;
    return String(args[args.indexOf('--append-system-prompt') + 1]);
  });

const input = (w: World, start: string) =>
  until(`the input ${start}`, () => {
    const found = w.agentLog().find((e) => e.t === 'input' && String(e['text']).startsWith(start));
    return found === undefined ? false : String(found['text']);
  });

describe.skipIf(!realDaemonAvailable())('the language of the app', { timeout: 90_000 }, () => {
  test('the chat stays in it when a message quotes Chinese, and follows a switch', async () => {
    const w = await world({ agents: { captain: 'captain' } });
    speak(w, { language: 'english', shows: 'en' });
    const { runId } = await w.capJson<{ runId: string }>`captain send ${QUOTE}`;
    expect(await promptOf(w, runId)).toContain('The person reads you in English');
    const first = await input(w, QUOTE);
    expect(first).not.toContain('这一轮所有文字都用中文');
    expect(first).toContain('write every line of this turn in English');

    // The session that is running learns of a switch with the next message.
    speak(w, { language: 'system', shows: 'zh' });
    await w.capJson`captain send ${'and now'}`;
    const second = await input(w, 'and now');
    expect(second).toContain(CHANGED);
    expect(second).toContain('The person reads you in Chinese');
    // Not all of the instructions again: that cost a long reading at every switch.
    expect(second).not.toContain('You are Quoll');
  });

  test('lively mode reaches a running chat with the next message, on and off', async () => {
    const w = await world({ agents: { captain: 'captain' } });
    speak(w, { language: 'english', shows: 'en' });
    const lively = (on: boolean) => {
      writeFileSync(join(w.home, 'desktop-lively.json'), JSON.stringify({ lively: on }));
    };
    const { runId } = await w.capJson<{ runId: string }>`captain send ${'hello'}`;
    expect(await promptOf(w, runId)).not.toContain('Lively mode');
    lively(true);
    await w.capJson`captain send ${'first'}`;
    const on = await input(w, 'first');
    expect(on).toContain('Lively mode is on');
    expect(on).not.toContain('You are Quoll');
    lively(false);
    await w.capJson`captain send ${'second'}`;
    const off = await input(w, 'second');
    expect(off).toContain('Lively mode is off');
    expect(off).not.toContain('You are Quoll');
  });

  test('a worker writes to the person in it, whatever its brief quotes', async () => {
    const w = await world({ agents: { worker: 'idle' } });
    speak(w, { language: 'english', shows: 'en' });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Add criteria'} --brief ${QUOTE}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id} --model haiku`;
    const prompt = await promptOf(w, run.id);
    expect(prompt).not.toContain('Your task is written in Chinese');
    expect(prompt).toContain('The person reads Quoll in English');
    // Ahead of a `language` in the person's own Claude Code settings (12/28).
    const args = w.agentLog().find((e) => e.t === 'start' && e['runId'] === run.id)?.['args'];
    const file = Array.isArray(args) ? String(args[args.indexOf('--settings') + 1]) : '';
    expect(JSON.parse(readFileSync(file, 'utf8'))).toMatchObject({ language: 'english' });
  });

  test('a worker that runs already is told with every prompt, and follows a switch', async () => {
    const w = await world({ agents: { worker: 'idle' } });
    speak(w, { language: 'english', shows: 'en' });
    const { task } = await w.capJson<{ task: Task }>`task new ${'Add criteria'} --brief ${QUOTE}`;
    const { run } = await w.capJson<{ run: Run }>`run start ${task.id} --model haiku`;
    const beside = (n: number) =>
      until(`prompt ${n}`, () => {
        const hooks = w
          .agentLog()
          .filter((e) => e.t === 'hook' && e['event'] === 'UserPromptSubmit');
        const hook = hooks[n];
        return hook === undefined ? false : String(hook['stdout']);
      });
    expect(await beside(0)).toContain('the person reads you in English');
    speak(w, { language: 'chinese', shows: 'zh' });
    await w.capJson`run send ${run.id} --text ${'and now'}`;
    expect(await beside(1)).toContain('the person reads you in Chinese');
  });
});
