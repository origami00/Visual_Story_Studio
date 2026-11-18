import { chromium } from 'playwright';
import { createServer, request } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import assert from 'node:assert/strict';

const executablePath = process.env.T04_EDGE_PATH ?? 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe';
const tokens = new Map();
const observed = [];
let origin;
let foreignHits = 0;
const foreign = createServer((_req, res) => { foreignHits++; res.end('unexpected'); });
await new Promise(resolve => foreign.listen(0, '127.0.0.1', resolve));
const foreignOrigin = `http://127.0.0.1:${foreign.address().port}`;
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, origin);
    if (url.pathname.startsWith('/api/')) {
      if (req.headers.host !== new URL(origin).host) { res.writeHead(403).end(); return; }
      if (req.headers.origin && req.headers.origin !== origin) { res.writeHead(403).end(); return; }
      if (req.method !== 'GET' && req.headers.origin !== origin) { res.writeHead(403).end(); return; }
      if (url.pathname === '/api/pair' && req.method === 'POST') {
        const bearer = randomUUID(); const csrf = randomUUID();
        tokens.set(`Bearer ${bearer}`, csrf);
        res.setHeader('Content-Type', 'application/json');
        res.end(JSON.stringify({ bearer, csrf })); return;
      }
      const csrf = tokens.get(req.headers.authorization);
      if (!csrf) { res.writeHead(401).end(); return; }
      if (req.method !== 'GET' && req.headers['x-csrf-token'] !== csrf) { res.writeHead(403).end(); return; }
      if (url.pathname === '/api/staging') { res.writeHead(403).end(); return; }
      if (url.pathname === '/api/redirect') { res.writeHead(302, { Location: `${foreignOrigin}/capture` }).end(); return; }
      if (url.pathname === '/api/events') {
        const cursor = req.headers['last-event-id'];
        observed.push({ cursor: cursor ?? null, after: url.searchParams.has('after') });
        if (cursor === 'g:0') { res.writeHead(410).end(); return; }
        if (cursor && cursor !== 'g:2') { res.writeHead(400).end(); return; }
        res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' });
        if (cursor === 'g:2') { res.end('id: g:3\ndata: {"total":3}\n\n'); return; }
        // Real chunk boundaries split UTF-8/JSON framing; next event arrives later.
        res.write('id: g:1\nda');
        setTimeout(() => res.write('ta: {"total":1}\n\n'), 20);
        setTimeout(() => res.end('id: g:2\ndata: {"total":2}\n\n'), 700);
        return;
      }
      res.writeHead(200, { 'Content-Type': 'application/json' }).end('{"synthetic":true}'); return;
    }
    const path = url.pathname === '/' ? '/index.html' : url.pathname;
    if (!/^\/(index\.html|assets\/[A-Za-z0-9_.-]+)$/.test(path)) { res.writeHead(404).end(); return; }
    const body = await readFile(resolve('dist', `.${path}`));
    res.setHeader('Content-Type', path.endsWith('.js') ? 'text/javascript' : path.endsWith('.css') ? 'text/css' : 'text/html');
    res.end(body);
  } catch { res.writeHead(500).end('synthetic fixture error'); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
origin = `http://127.0.0.1:${server.address().port}`;
const checkpoints = [];
const pass = name => { checkpoints.push(name); console.log(`PASS ${checkpoints.length}: ${name}`); };
let browser;
try {
  browser = await chromium.launch({ executablePath, headless: true });
  console.log(JSON.stringify({ browser: await browser.version(), node: process.version, platform: process.platform, arch: process.arch, executablePath, origin, synthetic: true }));
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await context.newPage();
  const pageErrors = [];
  page.on('pageerror', error => pageErrors.push(error.message));
  await page.goto(origin);
  await page.waitForFunction(() => !!window.fixture);
  assert.equal(await page.evaluate(async () => (await window.fixture.api('/api/status')).status), 401);
  pass('unauthenticated request rejected 401');
  await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), 'Pair synthetic session');
  await page.keyboard.press('Enter');
  await page.getByRole('status').filter({ hasText: 'Paired in memory' }).waitFor();
  await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), 'Read synthetic stream');
  pass('keyboard Tab and Enter pairing; predictable focus on stream button');
  assert.equal(await page.evaluate(async () => (await window.fixture.api('/api/status')).status), 200);
  assert.equal(await page.evaluate(async () => (await window.fixture.api('/api/staging')).status), 403);
  assert.equal(await page.evaluate(async () => (await window.fixture.api('/api/write', { method: 'POST' })).status), 200);
  assert.equal(await page.evaluate(async () => (await fetch('/api/write', { method: 'POST' })).status), 401);
  pass('in-memory bearer works, synthetic wrong audience denied, authenticated CSRF write accepted');
  // Direct synthetic transport checks use independent random test credentials;
  // these never enter persistent storage or logs.
  const pairResponse = await fetch(`${origin}/api/pair`, { method: 'POST', headers: { Origin: origin } });
  const pair = await pairResponse.json();
  const auth = { Authorization: `Bearer ${pair.bearer}` };
  assert.equal((await fetch(`${origin}/api/write`, { method: 'POST', headers: { ...auth, Origin: origin } })).status, 403);
  assert.equal((await fetch(`${origin}/api/write`, { method: 'POST', headers: { ...auth, Origin: foreignOrigin, 'X-CSRF-Token': pair.csrf } })).status, 403);
  assert.equal((await fetch(`${origin}/api/write`, { method: 'POST', headers: { ...auth, 'X-CSRF-Token': pair.csrf } })).status, 403);
  const wrongHost = await new Promise((resolve, reject) => {
    const outgoing = request(`${origin}/api/status`, { headers: { ...auth, Host: 'evil.invalid' } }, response => { response.resume(); resolve(response.statusCode); });
    outgoing.on('error', reject); outgoing.end();
  });
  assert.equal(wrongHost, 403);
  pass('missing CSRF, foreign/missing Origin, and wrong Host rejected 403');
  assert.equal(await page.evaluate(async () => { try { await window.fixture.api('/api/redirect'); return false; } catch { return true; } }), true);
  assert.equal(await page.evaluate(async target => { try { await window.fixture.api(target); return false; } catch { return true; } }, `${foreignOrigin}/api/status`), true);
  assert.equal(foreignHits, 0);
  pass('cross-port absolute URL guard and redirect:error prevent foreign requests');
  await page.evaluate(() => { window.t04Stream = window.fixture.stream(); });
  await page.waitForFunction(async () => (await window.fixture.read())?.total === 1);
  pass('live fetch SSE first frame applied before stream closes');
  assert.equal(await page.evaluate(() => window.t04Stream), 200);
  assert.deepEqual(await page.evaluate(() => window.fixture.read()), { total: 2, cursor: 'g:2' });
  pass('split SSE chunk plus later live frame commits state and cursor');
  assert.equal(await page.evaluate(async () => { try { await window.fixture.apply({ total: 999, cursor: 'g:999' }, true); return false; } catch { return true; } }), true);
  assert.deepEqual(await page.evaluate(() => window.fixture.read()), { total: 2, cursor: 'g:2' });
  pass('IndexedDB abort after queued state write leaves accepted state and cursor unchanged');
  assert.equal(await page.evaluate(async () => window.fixture.stream('reconnect', (await window.fixture.read()).cursor)), 200);
  assert.deepEqual(await page.evaluate(() => window.fixture.read()), { total: 3, cursor: 'g:3' });
  assert.equal(await page.evaluate(() => window.fixture.stream('old', 'g:0')), 410);
  assert.deepEqual(await page.evaluate(() => window.fixture.read()), { total: 3, cursor: 'g:3' });
  assert.deepEqual(observed, [{ cursor: null, after: false }, { cursor: 'g:2', after: false }, { cursor: 'g:0', after: false }]);
  pass('reconnect uses committed Last-Event-ID only; old bound 410 does not overwrite state');
  const second = await context.newPage();
  await second.goto(origin); await second.waitForFunction(() => !!window.fixture);
  assert.notEqual(await second.evaluate(() => window.fixture.scope), await page.evaluate(() => window.fixture.scope));
  assert.equal(await second.evaluate(() => window.fixture.read()), null);
  assert.equal(await second.evaluate(async () => (await window.fixture.api('/api/status')).status), 401);
  pass('second same-origin tab has separate cache scope and no inherited bearer');
  const stored = await page.evaluate(async () => {
    const db = await new Promise((resolve, reject) => { const r = indexedDB.open('vss-t04-synthetic', 1); r.onsuccess = () => resolve(r.result); r.onerror = reject; });
    const values = await new Promise(resolve => { const r = db.transaction('accepted', 'readonly').objectStore('accepted').getAll(); r.onsuccess = () => resolve(r.result); });
    db.close();
    return { local: Object.keys(localStorage), session: Object.keys(sessionStorage), values };
  });
  assert.deepEqual(stored.local, []); assert.deepEqual(stored.session, ['t04-tab']);
  assert.deepEqual(stored.values.filter(x => typeof x === 'string'), ['g:3']);
  assert.deepEqual(stored.values.filter(x => typeof x === 'object'), [{ total: 3 }]);
  await page.reload(); await page.waitForFunction(() => !!window.fixture);
  assert.equal(await page.evaluate(async () => (await window.fixture.api('/api/status')).status), 401);
  assert.deepEqual(await page.evaluate(() => window.fixture.read()), { total: 3, cursor: 'g:3' });
  pass('storage contains synthetic state/cursor and non-secret tab ID only; reload loses bearer');
  await page.evaluate(() => { document.documentElement.style.zoom = '2'; });
  assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).zoom), '2');
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await page.getByRole('button', { name: 'Pair synthetic session' }).focus();
  await page.keyboard.press('Enter');
  await page.getByRole('status').filter({ hasText: 'Paired in memory' }).waitFor();
  pass('200% CSS zoom reflow and keyboard activation; native browser chrome zoom not exercised');
  assert.deepEqual(pageErrors, []);
  pass('no browser page errors');
  console.log(JSON.stringify({ result: 'passed', checkpoints: checkpoints.length, sseRequests: observed.length, foreignHits, caveat: 'synthetic compatibility fixture; not production auth/security/accessibility acceptance' }));
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.close(resolve));
  await new Promise(resolve => foreign.close(resolve));
}
