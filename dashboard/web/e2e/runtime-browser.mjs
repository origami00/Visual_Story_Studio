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
const watchdog = setTimeout(() => { console.error('FAIL browser watchdog'); process.exitCode = 1; browser?.close(); fixture.close(); }, 180000);
try {
  browser = await chromium.launch({ executablePath: process.env.VSS_EDGE_PATH || 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe', headless: true });
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  context.setDefaultTimeout(12000);
  const errors = []; const foreign = []; const streams = [];
  context.on('page', page => page.on('pageerror', () => errors.push('uncaught')));
  context.on('request', request => {
    const url = new URL(request.url());
    if (url.origin !== fixture.ready.origin) foreign.push('foreign request');
    if (url.pathname === '/api/v1/events/stream') streams.push({ after: url.searchParams.has('after'), cursor: request.headers()['last-event-id'] || null });
  });
  const page = await context.newPage();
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
  const empty = process.env.VSS_DASHBOARD_FIXTURE_EMPTY === '1';
  if (empty) {
    assert.ok((await page.locator('body').innerText()).includes('Synthetic Empty'));
    assert.equal(await page.locator('#tasks button').count(), 0);
    pass('registered empty SQLite project has no task rows');
  } else {
    await page.locator('#tasks button').filter({ hasText: 'DDP-03' }).click();
    await page.locator('#task-detail [data-status="ready"]').waitFor();
    const text = await page.locator('body').innerText();
    assert.ok(text.includes('Synthetic Alpha') && text.includes('Replay test'));
    for (const hidden of ['Synthetic Beta', 'synthetic-beta-evidence', 'synthetic-private-locator', 'synthetic-private-argument']) assert.ok(!text.includes(hidden));
    await page.getByTestId('current-round').waitFor();
    await page.locator('#sessions').waitFor(); await page.locator('#evidence').waitFor();
    pass('real project/task/current/history/evidence views and foreign-project isolation');
    await fixture.command('event', 'VSS_FIXTURE_EVENT_ACCEPTED');
    await page.locator('#task-detail [data-status="in_progress"]').waitFor();
    pass('native event commits SQLite and real SSE updates task');
    await context.setOffline(true);
    await page.getByTestId('connection').filter({ hasText: '连接中断' }).waitFor();
    await context.setOffline(false);
    await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
    assert.ok(streams.length >= 2); assert.ok(streams.every(item => !item.after));
    assert.ok(streams.at(-1).cursor);
    pass('offline reconnect uses Last-Event-ID without after');
  }
  await page.evaluate(() => { document.documentElement.style.zoom = '2'; });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
  pass('200 percent zoom has no horizontal document overflow');
  const second = await context.newPage(); await second.goto(fixture.ready.origin);
  assert.equal(await second.locator('#tasks').count(), 0);
  await page.reload(); assert.equal(await page.locator('#tasks').count(), 0);
  pass('separate tab and reload require independent pairing');
  assert.deepEqual(errors, []); assert.deepEqual(foreign, []);
  pass('no uncaught page errors or foreign requests');
  console.log(JSON.stringify({ status: 'validation', checks, browser: browser.version(), synthetic: true }));
} finally { clearTimeout(watchdog); await browser?.close(); await fixture.close(); }
