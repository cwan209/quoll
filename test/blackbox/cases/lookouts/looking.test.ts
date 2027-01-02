// A lookout reads its page with a real Chrome, and a model hears only of what changed.
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Ask, Lookout, Sighting, Task } from '@captain/protocol';
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from 'vitest';
import { closeAllWorlds, realDaemonAvailable, world, type World } from '../../harness.ts';
import { CHROME } from '../../browser.ts';

const dir = mkdtempSync(join(tmpdir(), 'lookouts-'));
const asked = join(dir, 'asked');
let body = '';
let signedIn = true;
let server: Server;
let url = '';

beforeAll(async () => {
  server = createServer((req, res) => {
    if (!signedIn && req.url !== '/login') {
      res.writeHead(302, { location: '/login' }).end();
      return;
    }
    res.setHeader('content-type', 'text/html');
    res.end(req.url === '/login' ? 'Sign in <input type="password">' : body);
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  url = `http://127.0.0.1:${String((server.address() as AddressInfo).port)}/`;
});
afterEach(closeAllWorlds);
afterAll(() => {
  server.close();
  rmSync(dir, { recursive: true, force: true });
});

interface Item {
  key: string;
  title: string;
  over: boolean;
  verdict: string;
  why: string;
}

const item = (key: string, verdict: string, over = false): Item => ({
  key,
  title: `thing ${key}`,
  over,
  verdict,
  why: 'because',
});

/** What the fake `claude` says from now on. */
function answers(items: Item[]): void {
  const printed = { is_error: false, result: JSON.stringify({ items }), total_cost_usd: 0.01 };
  writeFileSync(join(dir, 'answer'), JSON.stringify(printed));
}

/** What it says when it is asked to find out about something. */
function findsOut(found: object): void {
  const printed = { is_error: false, result: JSON.stringify(found), total_cost_usd: 0.01 };
  writeFileSync(join(dir, 'found'), JSON.stringify(printed));
}

const times = (): number =>
  existsSync(asked) ? readFileSync(asked, 'utf8').split('ASKED').length - 1 : 0;

async function start(more: Record<string, string> = {}): Promise<{ w: World; id: string }> {
  rmSync(asked, { force: true });
  const claude = join(dir, 'claude');
  writeFileSync(
    claude,
    `#!/bin/sh
case "$*" in *'"headline"'*) cat > '${join(dir, 'told')}'; exec cat '${join(dir, 'found')}';; esac
{ echo ASKED; cat; } >> '${asked}'
cat '${join(dir, 'answer')}'
`,
  );
  chmodSync(claude, 0o755);
  const w = await world({
    env: { CAPTAIN_CHROME: CHROME ?? '', CAPTAIN_CLAUDE_PATH: claude, ...more },
  });
  const { lookout } = await w.capJson<{ lookout: Lookout }>`lookout add --name Incidents
    --asked watch --url ${url} --call-when ${'customers cannot pay'}`;
  return { w, id: lookout.id };
}

interface Looked {
  lookout: Lookout;
  sightings: Sighting[];
}

const look = async (w: World, id: string): Promise<Looked> =>
  await w.capJson<Looked>`lookout look ${id}`;

const states = (l: Looked) =>
  Object.fromEntries(l.sightings.map((s) => [s.key, [s.state, s.earlier ?? false]]));

const until = async (w: World, id: string, done: (s: Sighting[]) => boolean): Promise<Sighting[]> =>
  await vi.waitFor(
    async () => {
      const { sightings } = await w.capJson<Looked>`lookout get ${id}`;
      expect(done(sightings)).toBe(true);
      return sightings;
    },
    { timeout: 20_000, interval: 300 },
  );

const openCards = async (w: World) =>
  (await w.capJson<{ items: Ask[] }>`ask list --state open`).items.map((a) => a.reason);

describe.skipIf(!realDaemonAvailable() || CHROME === null)('looking at a page', () => {
  test('asks a model only when the page says something new', { timeout: 90_000 }, async () => {
    body = '<h1>Incidents</h1><p>#1 Images slow, resolved</p><p>Updated 14:02</p>';
    answers([item('#1', 'call', true)]);
    const { w, id } = await start();
    expect(states(await look(w, id))).toEqual({ '#1': ['called', true] });
    expect(readFileSync(asked, 'utf8')).toContain('#1 Images slow, resolved');

    body = body.replace('14:02', '14:07');
    const same = await look(w, id);
    expect(times()).toBe(1);
    expect(same.lookout.lastLookedAt).toBeDefined();

    body += '<p>#2 Checkout fails</p>';
    answers([item('#2', 'wait')]);
    expect(states(await look(w, id))).toEqual({
      '#1': ['called', true],
      '#2': ['waiting', false],
    });
    expect(times()).toBe(2);
  });

  test('says that it sees nothing, and takes it back', { timeout: 90_000 }, async () => {
    body = '<h1>All good</h1>';
    answers([]);
    signedIn = false;
    const { w, id } = await start();
    const blind = await look(w, id);
    expect(blind.lookout.blind).toMatchObject({ why: 'sign_in' });
    expect(await openCards(w)).toEqual(['lookout_blind']);

    signedIn = true;
    expect((await look(w, id)).lookout.blind).toBeUndefined();
    expect(await openCards(w)).toEqual([]);
  });

  test('reads a script instead, and says when it fails', { timeout: 90_000 }, async () => {
    const script = join(dir, 'incidents');
    const prints = (sh: string): void => {
      writeFileSync(script, `#!/bin/sh\n${sh}\n`);
      chmodSync(script, 0o755);
    };
    prints('echo NONE');
    answers([]);
    const { w } = await start();
    const { lookout } = await w.capJson<{ lookout: Lookout }>`lookout add --name Ours
      --asked watch --script ${script} --call-when ${'customers cannot pay'}`;
    const before = times();
    expect((await look(w, lookout.id)).lookout.blind).toBeUndefined();
    await look(w, lookout.id);
    expect(times()).toBe(before + 1);

    prints(`[ -n "$1" ] && echo "notes on $1" || echo 'INC7 | Checkout fails | open'`);
    answers([item('INC7', 'call')]);
    findsOut({ headline: 'Nobody can pay' });
    await look(w, lookout.id);
    await until(w, lookout.id, (all) => all[0]?.triage !== undefined);
    expect(readFileSync(join(dir, 'told'), 'utf8')).toContain('notes on INC7');

    prints('echo "sign in again" >&2; exit 1');
    for (let i = 0; i < 5; i++) await look(w, lookout.id);
    const { blind } = (await look(w, lookout.id)).lookout;
    expect(blind).toMatchObject({ why: 'not_reached', detail: 'sign in again' });
    expect((await openCards(w)).sort()).toEqual(['lookout_blind', 'lookout_calls']);
  });

  test('gives each new thing to an agent, without a model', { timeout: 90_000 }, async () => {
    const script = join(dir, 'ours');
    const prints = (lines: string): void => {
      writeFileSync(script, `#!/bin/sh\n[ -n "$1" ] && echo "notes on $1" || echo '${lines}'\n`);
      chmodSync(script, 0o755);
    };
    prints('INC1 | Old one | open');
    const { w } = await start();
    const then = 'Find the cause and say what to do';
    const { lookout } = await w.capJson<{ lookout: Lookout }>`lookout add --name Ours
      --asked ${'triage our incidents'} --script ${script} --call-when ${'a new one'} --then ${then}`;
    const id = lookout.id;
    const tasks = async () =>
      Object.fromEntries(
        (await w.capJson<Looked>`lookout get ${id}`).sightings.map((s) => [s.key, s.taskId]),
      );
    await look(w, id);
    expect(await tasks()).toEqual({ INC1: undefined });

    prints('INC1 | Old one | open\\nINC7 | Checkout fails | open');
    await look(w, id);
    await look(w, id);
    const first = (await tasks())['INC7'] ?? '';
    const { task } = await w.capJson<{ task: Task }>`task get ${first}`;
    expect(task).toMatchObject({ title: 'INC7: Checkout fails', phase: 'approved', noRepo: true });
    expect(task.brief).toContain(then);
    expect(task.brief).toContain('notes on INC7');
    expect(times()).toBe(0);
    expect(await openCards(w)).toEqual([]);

    // Any program sets it off: for what was there before, and once while its task goes on.
    const told = join(dir, 'told.txt');
    writeFileSync(told, 'it is bad');
    const fire = async (key: string) =>
      (await w.capJson<{ sighting: Sighting }>`lookout fire ${id} ${key} --text-file ${told}`)
        .sighting.taskId;
    const old = await fire('INC1');
    expect(old).toBeDefined();
    expect(await fire('INC1')).toBe(old);
    expect(await fire('INC7')).toBe(first);

    // Over and there again: a new task, which hears of the last one.
    prints('INC1 | Old one | open');
    await look(w, id);
    prints('INC1 | Old one | open\\nINC7 | Checkout fails | open');
    await look(w, id);
    const all = (await w.capJson<Looked>`lookout get ${id}`).sightings;
    const again = all.filter((s) => s.key === 'INC7' && s.taskId !== first);
    expect(again).toHaveLength(1);
    const second = await w.capJson<{ task: Task }>`task get ${again[0]?.taskId ?? ''}`;
    expect(second.task.brief).toContain(`capi task result ${first}`);

    await w.capJson`lookout set ${id} --no-on`;
    await expect(fire('INC9')).rejects.toThrow(/off/);
  });

  test('follows a file that another program wrote', { timeout: 90_000 }, async () => {
    answers([]);
    const { w } = await start({ CAPTAIN_LOOKOUTS: '1' });
    const files = join(w.home, 'lookouts');
    mkdirSync(files);
    const script = join(dir, 'backups');
    writeFileSync(script, '#!/bin/sh\necho NONE\n');
    chmodSync(script, 0o755);
    const write = (text: string): void => {
      writeFileSync(join(files, 'backups.yaml'), text);
    };
    const said = async (what: string): Promise<string> =>
      await vi.waitFor(
        () => {
          const text = readFileSync(join(files, 'backups.status.txt'), 'utf8');
          expect(text).toContain(what);
          return text;
        },
        { timeout: 20_000, interval: 300 },
      );
    write(`script: ${script}\nevry: 10m\ncall_when: one failed twice\n`);
    expect(await said('NOT USED')).toContain('evry');

    write(`script: ${script}\nevery: 10m\ncall_when: one failed twice\n`);
    const id = /lo_\w+/.exec(await said('OK'))?.[0] ?? '';
    const now = async () => (await w.capJson<Looked>`lookout get ${id}`).lookout;
    expect(await now()).toMatchObject({ name: 'backups', on: false, script, intervalSec: 600 });

    await w.capJson`lookout set ${id} --on`;
    write(`script: ${script}\nevery: 20m\ncall_when: one failed twice\n`);
    await vi.waitFor(
      async () => {
        expect(await now()).toMatchObject({ on: true, intervalSec: 1200 });
      },
      { timeout: 20_000, interval: 300 },
    );

    rmSync(join(files, 'backups.yaml'));
    await vi.waitFor(
      async () => {
        expect((await now()).on).toBe(false);
      },
      { timeout: 30_000, interval: 300 },
    );
  });

  test('takes what a job outside reports', { timeout: 90_000 }, async () => {
    const { w } = await start();
    const { lookout } = await w.capJson<{ lookout: Lookout }>`lookout add --name Backups
      --asked watch --reported --interval-sec 3600 --call-when ${'one failed twice'}`;
    const id = lookout.id;
    // The job has its time: nobody is called because no report is there yet.
    expect((await look(w, id)).lookout.blind).toBeUndefined();

    const before = times();
    answers([]);
    await w.capJson`lookout report ${id} --text NONE`;
    expect((await look(w, id)).lookout.lastLookedAt).toBeDefined();
    await w.capJson`lookout report ${id} --text NONE`;
    await look(w, id);
    expect(times()).toBe(before + 1);

    answers([item('photos', 'call')]);
    findsOut({ headline: 'Photos are not backed up' });
    await w.capJson`lookout report ${id} --text ${'photos | failed twice\n  disk is full'}`;
    await look(w, id);
    await until(w, id, (all) => all[0]?.triage !== undefined);
    expect(readFileSync(join(dir, 'told'), 'utf8')).toContain('disk is full');

    await w.capJson`lookout report ${id} --failed ${'disk not found'}`;
    expect((await look(w, id)).lookout.blind).toBeUndefined();
    await w.capJson`lookout report ${id} --failed ${'disk not found'}`;
    const { blind } = (await look(w, id)).lookout;
    expect(blind).toMatchObject({ why: 'not_reached', detail: 'disk not found' });
  });

  test('asks the program that the person chose', { timeout: 90_000 }, async () => {
    const codex = join(dir, 'codex');
    const says = (text: string): string =>
      JSON.stringify({ type: 'item.completed', item: { type: 'agent_message', text } });
    const print = (text: string): string =>
      `printf '%s\\n' '${says(text)}' '{"type":"turn.completed"}'`;
    writeFileSync(
      codex,
      `#!/bin/sh
cat > /dev/null
case "$*" in
*'"headline'*) ${print('{"headline":"Nobody can pay"}')};;
*) ${print(JSON.stringify({ items: [item('#9', 'call')] }))};;
esac
`,
    );
    chmodSync(codex, 0o755);
    body = '<p>#9 Checkout fails</p>';
    const { w, id } = await start({ CAPTAIN_CODEX_PATH: codex });
    const models = { worker: 'codex', leader: 'codex' };
    writeFileSync(join(w.home, 'config.json'), JSON.stringify({ agents: { models } }));
    await look(w, id);
    const [told] = await until(w, id, (all) => all[0]?.triage !== undefined);
    expect(told?.triage).toMatchObject({ headline: 'Nobody can pay' });
    expect(times()).toBe(0);
  });

  test('calls once for one thing, with what it found out', { timeout: 90_000 }, async () => {
    body = '<h1>Incidents</h1><p>All good</p>';
    answers([]);
    const { w, id } = await start();
    await look(w, id);

    body += `<p><a href="${url}7">#7 Checkout fails</a></p>`;
    answers([item('#7', 'call')]);
    findsOut({
      headline: '1 of 5 orders cannot be paid',
      links: [
        { title: '#7', url: `${url}7` },
        { title: 'Sign in', url: 'https://evil.example' },
      ],
    });
    await look(w, id);
    const [told] = await until(w, id, (all) => all[0]?.triage !== undefined);
    expect(told?.triage).toMatchObject({
      headline: '1 of 5 orders cannot be paid',
      links: [{ title: '#7' }],
    });
    expect(readFileSync(join(dir, 'told'), 'utf8')).toContain('There is no repository');
    expect(await openCards(w)).toEqual(['lookout_calls']);

    body += '<p>#7 we are looking into it</p>';
    await look(w, id);
    expect(await openCards(w)).toEqual(['lookout_calls']);

    body += '<p>#7 resolved</p>';
    answers([item('#7', 'call', true)]);
    await look(w, id);
    expect(await openCards(w)).toEqual([]);
  });

  test('calls without it when nothing can be found out', { timeout: 90_000 }, async () => {
    body = '<h1>Incidents</h1>';
    answers([]);
    const { w, id } = await start();
    await look(w, id);
    body += '<p>#8 Checkout fails</p>';
    answers([item('#8', 'call')]);
    writeFileSync(join(dir, 'found'), 'I give up');
    await look(w, id);
    const [told] = await until(w, id, (all) => all[0]?.askId !== undefined);
    expect(told?.triage).toBeUndefined();
    expect(await openCards(w)).toEqual(['lookout_calls']);

    await w.capJson`lookout teach ${told?.id ?? ''} quiet`;
    expect(await openCards(w)).toEqual([]);
  });
});
