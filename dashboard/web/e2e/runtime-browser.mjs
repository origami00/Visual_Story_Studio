import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import assert from 'node:assert/strict';
import { startFixture } from './fixture.mjs';

const root = resolve(import.meta.dirname, '../../..');
const require = createRequire(resolve(process.env.VSS_PLAYWRIGHT_ROOT || resolve(root, 'dashboard/web'), 'package.json'));
const { chromium } = require('playwright');
const checks = [];
const pass = name => { checks.push(name); console.log(`PASS ${checks.length}: ${name}`); };
const fixture = await startFixture({ root, dist: resolve(process.env.VSS_DASHBOARD_FIXTURE_DIST || resolve(root, 'dashboard/web/dist')), executable: process.env.VSS_FIXTURE_EXE, empty: process.env.VSS_DASHBOARD_FIXTURE_EMPTY === '1' });
let browser;
let successful = false;
const watchdog = setTimeout(() => { console.error('FAIL browser watchdog'); process.exitCode = 1; browser?.close(); fixture.close(); }, 180000);
try {
  for (const endpoint of ['request', 'claim']) {
    const nonce = 'a'.repeat(64);
    for (const body of [`[{"nonce":"${nonce}"}]`, `{"nonce":"${nonce}","nonce":"${nonce}"}`, `{"nonce":"${nonce}","extra":true}`]) {
      const response = await fetch(`${fixture.ready.origin}/api/v1/auth/pairing/${endpoint}`, { method: 'POST', headers: { Origin: fixture.ready.origin, 'Content-Type': 'application/json' }, body, signal: AbortSignal.timeout(5000) });
      assert.equal(response.status, 400);
    }
    for (const origin of [undefined, 'http://invalid.example']) {
      const response = await fetch(`${fixture.ready.origin}/api/v1/auth/pairing/${endpoint}`, { method: 'POST', headers: { ...(origin ? { Origin: origin } : {}), 'Content-Type': 'application/json' }, body: '{"nonce":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}', signal: AbortSignal.timeout(5000) });
      assert.equal(response.status, 403);
    }
  }
  const approval = await fetch(`${fixture.ready.origin}/api/v1/auth/pairing/approve`, { method: 'POST', headers: { Origin: fixture.ready.origin }, signal: AbortSignal.timeout(5000) });
  assert.equal(approval.status, 404);
  pass('real pairing endpoints reject malformed bodies and invalid Origin; no HTTP approval route');
  browser = await chromium.launch({ executablePath: process.env.VSS_EDGE_PATH || 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe', headless: true });
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  context.setDefaultTimeout(12000);
  const errors = []; const foreign = []; const streams = [];
  context.on('page', page => page.on('pageerror', () => errors.push('uncaught')));
  context.on('request', request => {
    const url = new URL(request.url());
    if (url.origin !== fixture.ready.origin) foreign.push('foreign request');
    if (url.pathname === '/api/v1/events/stream') streams.push({ after: url.searchParams.has('after'), cursor: request.headers()['last-event-id'] || null, generation: request.headers()['x-vss-data-generation'], scope: request.headers()['x-vss-scope-binding'] });
  });
  await context.addInitScript(() => {
    window.__vssOfflineEvents = 0;
    addEventListener('offline', () => window.__vssOfflineEvents++);
    const original = window.fetch;
    const active = new Set();
    window.__vssDisconnect = () => { for (const controller of active) controller.abort(); active.clear(); };
    window.fetch = function (input, options = {}) {
      if (!String(input).includes('/events/stream')) return original.call(this, input, options);
      const controller = new AbortController(); active.add(controller);
      const signal = options.signal ? AbortSignal.any([options.signal, controller.signal]) : controller.signal;
      return original.call(this, input, { ...options, signal });
    };
  });
  const page = await context.newPage();
  let snapshots = 0;
  const snapshotBodies = [];
  page.on('response', async response => {
    if (new URL(response.url()).pathname === '/api/v1/project/overview' && response.status() === 200) {
      try { snapshotBodies.push(await response.json()); snapshots++; } catch { /* failed transport is exercised separately */ }
    }
  });
  await page.goto(fixture.ready.origin);
  assert.equal(await page.locator('#tasks').count(), 0);
  pass('unauthenticated UI exposes no project projection');
  const pair = async target => {
    await target.getByRole('button', { name: '开始配对', exact: true }).focus();
    await target.keyboard.press('Enter');
    await target.getByTestId('pair-code').waitFor();
    const code = await target.getByTestId('pair-code').textContent();
    assert.match(code.trim(), /^[A-Z0-9]{8}$/);
    await fixture.command(`pair ${code.trim()}`, 'VSS_PAIR_ACCEPTED');
    await target.locator('#tasks').waitFor();
  };
  await pair(page); pass('keyboard pairing through real native controller');
  await page.waitForFunction(() => document.querySelector('#tasks'));
  assert.ok(snapshotBodies.length);
  for (const body of snapshotBodies) {
    assert.equal(body.project_id, fixture.ready.project_id);
    for (const row of body.data.evidence) assert.deepEqual(Object.keys(row).sort(), ['captured_at', 'evidence_id', 'exit_code', 'kind', 'trust_level']);
    const serialized = JSON.stringify(body);
    for (const hidden of ['synthetic-beta-evidence', 'synthetic-private-locator', 'synthetic-private-argument', 'principal_id', 'controlled_locator']) assert.ok(!serialized.includes(hidden));
  }
  pass('authenticated real snapshot is project-bound and evidence has exactly public metadata keys');
  const empty = process.env.VSS_DASHBOARD_FIXTURE_EMPTY === '1';
  if (empty) {
    assert.ok((await page.locator('body').innerText()).includes('Synthetic Empty'));
    assert.equal(await page.locator('#tasks button').count(), 0);
    assert.match(await page.getByTestId('current-round').innerText(), /当前没有进行中的轮次/);
    assert.match(await page.locator('#tasks').innerText(), /项目尚无任务记录/);
    assert.match(await page.locator('#sessions').innerText(), /项目尚无会话记录/);
    assert.match(await page.locator('#evidence').innerText(), /项目尚无证据记录/);
    pass('registered empty SQLite project has no task rows');
  } else {
    await page.locator('#tasks button').filter({ hasText: 'DDP-03' }).click();
    await page.locator('#task-detail [data-status="ready"]').waitFor();
    const text = await page.locator('body').innerText();
    assert.ok(text.includes('Synthetic Alpha') && text.includes('Replay test'));
    for (const hidden of ['Synthetic Beta', 'synthetic-beta-evidence', 'synthetic-private-locator', 'synthetic-private-argument']) assert.ok(!text.includes(hidden));
    await page.getByTestId('current-round').waitFor();
    await page.locator('#sessions').waitFor(); await page.locator('#evidence').waitFor();
    assert.match(await page.locator('#sessions').innerText(), /30000000-0000-4000-8000-000000000011/);
    assert.match(await page.locator('#sessions').innerText(), /第 1 轮/);
    assert.match(await page.locator('#evidence').innerText(), /synthetic-alpha-evidence/);
    assert.equal(await page.locator('#evidence dd').filter({ hasText: /^0$/ }).count(), 1);
    pass('real project/task/current/history/evidence views and foreign-project isolation');
    if (process.env.VSS_DASHBOARD_FIXTURE_GIT) {
      await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
      const streamCount = streams.length;
      let navigated = false;
      const observeNavigation = () => { navigated = true; };
      page.on('framenavigated', observeNavigation);
      for (const [command, runId, event] of [
        ['import', '70000000-0000-4000-8000-000000000011', 'test.succeeded'],
        ['import-unknown', '70000000-0000-4000-8000-000000000012', 'project.updated'],
      ]) {
        const row = id => page.locator('#evidence li').filter({ has: page.getByText(id, { exact: true }) });
        assert.equal(await row(runId).count(), 0);
        assert.equal(await row(`${runId}:log`).count(), 0);
        const prior = snapshotBodies.at(-1);
        await fixture.command(command, 'VSS_FIXTURE_IMPORT_ACCEPTED');
        await row(runId).getByText('reported', { exact: true }).waitFor();
        await row(`${runId}:log`).getByText('hash_verified', { exact: true }).waitFor();
        assert.equal(streams.length, streamCount);
        assert.ok(!navigated);
        const refreshed = snapshotBodies.find(body => body.data.evidence.some(row => row.evidence_id === runId));
        assert.ok(refreshed && BigInt(refreshed.data.watermark) > BigInt(prior.data.watermark));
        assert.equal(refreshed.project_id, fixture.ready.project_id);
        for (const [id, kind, trust, exit] of [
          [runId, 'run_receipt', 'reported', 0], [`${runId}:log`, 'run_log', 'hash_verified', null],
        ]) {
          const evidence = refreshed.data.evidence.filter(row => row.evidence_id === id);
          assert.deepEqual(evidence, [{ evidence_id: id, kind, trust_level: trust, captured_at: '2026-11-18T03:00:03Z', exit_code: exit }]);
        }
        const serialized = JSON.stringify(refreshed);
        for (const hidden of ['synthetic-live-locator', 'synthetic-live-argument', 'synthetic-live-source', 'synthetic-live-principal', 'synthetic-live-log', 'controlled_locator', 'principal_id', 'synthetic-beta-evidence']) {
          assert.ok(!serialized.includes(hidden));
          assert.equal(await page.getByText(hidden, { exact: false }).count(), 0);
        }
        pass(`native receipt import commits only ${event} and the existing SSE connection refreshes public evidence without navigation`);
      }
      page.off('framenavigated', observeNavigation);
    }
    if (process.env.VSS_BROWSER_SCREENSHOT) await page.screenshot({ path: resolve(process.env.VSS_BROWSER_SCREENSHOT), fullPage: true });
    const cursorBeforeFailure = await page.evaluate(async () => {
      const database = (await indexedDB.databases()).find(item => item.name?.startsWith('vss-round-'));
      if (!database) throw new Error('missing committed cache');
      const db = await new Promise((ok, fail) => { const request = indexedDB.open(database.name); request.onsuccess = () => ok(request.result); request.onerror = fail; });
      const record = await new Promise((ok, fail) => { const request = db.transaction('projection').objectStore('projection').get('current'); request.onsuccess = () => ok(request.result); request.onerror = fail; });
      db.close();
      const original = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function (...args) {
        const request = original.apply(this, args);
        if (this.name === 'projection') { IDBObjectStore.prototype.put = original; this.transaction.abort(); window.__vssAbortObserved = true; }
        return request;
      };
      return record.cursor;
    });
    await fixture.command('event', 'VSS_FIXTURE_EVENT_ACCEPTED');
    await page.waitForFunction(() => window.__vssAbortObserved === true);
    await page.locator('#task-detail [data-status="ready"]').waitFor();
    await page.getByTestId('connection').filter({ hasText: '连接中断' }).waitFor();
    await page.locator('#task-detail [data-status="in_progress"]').waitFor();
    assert.ok(streams.some(item => item.cursor === cursorBeforeFailure && !item.after));
    pass('aborted IndexedDB write preserves rendered task and reconnects from committed cursor');
    pass('native event commits SQLite and real SSE updates task');
    await context.setOffline(true);
    assert.ok(await page.evaluate(() => !navigator.onLine && window.__vssOfflineEvents > 0));
    await page.getByTestId('connection').filter({ hasText: '连接中断' }).waitFor();
    await context.setOffline(false);
    await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
    assert.ok(streams.length >= 2); assert.ok(!streams.at(-1).after);
    assert.ok(streams.every(item => item.generation && item.scope));
    assert.ok(streams.at(-1).cursor);
    pass('offline reconnect uses Last-Event-ID without after');
    const beforeResync = snapshots;
    let injected = false;
    await context.route('**/api/v1/events/stream*', async route => {
      if (!injected) { injected = true; await route.fulfill({ status: 410, contentType: 'application/json', body: '{"code":"SYNTHETIC_EXPIRED_CURSOR"}' }); }
      else await route.continue();
    });
    await context.setOffline(true); await page.evaluate(() => window.__vssDisconnect());
    await page.getByTestId('connection').filter({ hasText: '连接中断' }).waitFor();
    await context.setOffline(false);
    await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
    assert.ok(injected && snapshots > beforeResync);
    await context.unroute('**/api/v1/events/stream*');
    pass('injected stream 410 triggers a fresh real consistent snapshot');
  }
  await page.evaluate(() => { document.documentElement.style.zoom = '2'; });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
  pass('200 percent zoom has no horizontal document overflow');
  for (const status of [401, 403]) {
    if (status === 403) await pair(page);
    await context.route('**/api/v1/events/stream*', route => route.fulfill({ status, contentType: 'application/json', body: '{}' }));
    await context.setOffline(true); await page.evaluate(() => window.__vssDisconnect());
    await page.getByTestId('connection').filter({ hasText: '连接中断' }).waitFor();
    await context.setOffline(false);
    await page.getByTestId('connection').filter({ hasText: status === 401 ? '授权已失效' : '无权访问' }).waitFor();
    assert.equal(await page.locator('#tasks').count(), 0);
    const stopped = streams.length; await page.waitForTimeout(1500); assert.equal(streams.length, stopped);
    await context.unroute('**/api/v1/events/stream*');
    pass(`injected ${status} clears projection and stops reconnect`);
  }
  const second = await context.newPage(); await second.goto(fixture.ready.origin);
  assert.equal(await second.locator('#tasks').count(), 0);
  await page.reload(); assert.equal(await page.locator('#tasks').count(), 0);
  pass('separate tab and reload require independent pairing');
  assert.deepEqual(errors, []); assert.deepEqual(foreign, []);
  pass('no uncaught page errors or foreign requests');
  console.log(JSON.stringify({ status: 'validation', checks, browser: browser.version(), synthetic: true }));
  successful = true;
} catch (error) {
  console.error(`FAIL ${error instanceof Error ? error.message.split('\n')[0] : 'browser assertion'}`);
  process.exitCode = 1;
} finally {
  clearTimeout(watchdog);
  await browser?.close();
  try { await fixture.close(successful); }
  catch { console.error('FAIL fixture did not exit cleanly with status zero'); process.exitCode = 1; }
}
