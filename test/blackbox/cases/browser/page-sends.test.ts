// The guard holds every request for a moment: what a page or its workers send must arrive whole,
// and none of them reaches Quoll's own port.
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Run, Task } from '@captain/protocol';
import { afterEach, describe, expect, test } from 'vitest';
import { CHROME, workerShell } from '../../browser.ts';
import { closeAllWorlds, realDaemonAvailable, world } from '../../harness.ts';
import { freePort } from '../../ports.ts';

afterEach(closeAllWorlds);

/** Bytes as a photo has them: read as text they are full of halves of characters. */
const PHOTO = `const photo = (n) => { const b = new Uint8Array(n); let x = 7;
  for (let i = 0; i < n; i++) { x = (x * 1103515245 + 12345) % 2147483648; b[i] = x >> 16; } return b; };
  const form = (n) => { const f = new FormData(); f.append('photo', new Blob([photo(n)]), 'a.png'); return f; };
  const send = async (name, body) => { try {
    await fetch('/take?' + name, { method: 'POST', body, signal: AbortSignal.timeout(5000) }); return name + ' sent';
  } catch (e) { return name + ' ' + e.message; } };`;

const PAGE = `<title>Upload</title><script>${PHOTO}
  const heard = (w, port) => new Promise((ok) => { port.onmessage = (m) => ok(m.data);
    w.onerror = () => ok('broken'); setTimeout(() => ok('a worker said nothing'), 5000); });
  (async () => { const said = [];
    for (const n of [10000, 100000, 2000000]) {
      said.push(await send('text-' + n, 'x'.repeat(n)), await send('photo-' + n, photo(n)), await send('form-' + n, form(n)));
    }
    console.log('cut: ' + String.fromCodePoint(0x1f600).slice(0, 1));
    const plain = new Worker('/worker.js?plain'); said.push(await heard(plain, plain));
    const outer = new Worker('/outer.js'); said.push(await heard(outer, outer));
    const shared = new SharedWorker('/worker.js?shared'); said.push(await heard(shared, shared.port));
    await fetch('/done', { method: 'POST', body: said.join('\\n') }); })();
</script>`;

const worker = (quoll: number): string => `${PHOTO}
  const name = location.search.slice(1);
  const work = async (port) => { const sent = await send(name, photo(100000));
    const got = await fetch('http://127.0.0.1:${String(quoll)}/' + name, { mode: 'no-cors' }).then(() => 'reached', () => 'blocked');
    port.postMessage(sent + ', Quoll ' + got); };
  if (name === 'shared') onconnect = (e) => work(e.ports[0]); else work(self);`;

const OUTER = `const w = new Worker('/worker.js?nested'); w.onmessage = (m) => postMessage(m.data);`;

function taker(quoll: number) {
  const sizes: Record<string, number> = {};
  let say: (said: string) => void = () => undefined;
  const done = new Promise<string>((r) => (say = r));
  const server = createServer((req, res) => {
    const parts: Buffer[] = [];
    req.on('data', (b: Buffer) => parts.push(b));
    req.on('end', () => {
      const body = Buffer.concat(parts);
      const url = req.url ?? '';
      if (url.startsWith('/take?')) sizes[url.slice(6)] = body.length;
      if (url === '/done') say(body.toString());
      const script = url.startsWith('/worker.js')
        ? worker(quoll)
        : url === '/outer.js'
          ? OUTER
          : null;
      res.setHeader('content-type', script === null ? 'text/html' : 'text/javascript');
      res.end(script ?? (url === '/' ? PAGE : ''));
    });
  });
  return { server, sizes, done };
}

describe.skipIf(!realDaemonAvailable() || CHROME === null)('browser: what a page sends', () => {
  test('photos and workers get through, whole, and never to Quoll itself', async () => {
    const quoll = await freePort();
    const got = taker(quoll);
    try {
      const w = await world({
        agents: { worker: 'captain-exec' },
        env: {
          CAPTAIN_WEB_PORT: String(quoll),
          CAPTAIN_CHROME: CHROME ?? '',
          CAPTAIN_BROWSER_HEADED: '0',
        },
      });
      await new Promise<void>((r) => got.server.listen(0, '127.0.0.1', r));
      const site = `http://127.0.0.1:${String((got.server.address() as AddressInfo).port)}/`;
      const { task } = await w.capJson<{ task: Task }>`task new ${'Shop'}`;
      const { run } = await w.capJson<{ run: Run }>`run start ${task.id}`;
      await w.capJson`wait --any ${run.id}:idle --timeout 60s`;
      const sh = workerShell(w, run);
      const opened = await sh<{ tab: { id: string } }>(`browser open ${site}`);
      expect(opened.env.error).toBeUndefined();

      expect((await got.done).split('\n')).toEqual([
        ...[10_000, 100_000, 2_000_000].flatMap((n) =>
          ['text', 'photo', 'form'].map((kind) => `${kind}-${String(n)} sent`),
        ),
        'plain sent, Quoll blocked',
        'nested sent, Quoll blocked',
        'shared sent, Quoll blocked',
      ]);
      expect(got.sizes).toMatchObject({ 'photo-2000000': 2_000_000, nested: 100_000 });
      // Half an emoji, as a page that shortens a text leaves it, is still a line of its console.
      const tab = opened.env.data?.tab.id ?? '';
      const lines = await sh<{ entries: { text: string }[] }>(`browser console ${tab} --since 0`);
      expect(lines.env.data?.entries[0]?.text).toContain('cut: \u{FFFD}');
    } finally {
      got.server.closeAllConnections();
      got.server.close();
    }
  }, 90_000);
});
