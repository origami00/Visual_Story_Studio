import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import assert from 'node:assert/strict';
import { startFixture } from './fixture.mjs';

const root = resolve(import.meta.dirname, '../../..');
const require = createRequire(resolve(process.env.VSS_PLAYWRIGHT_ROOT || resolve(root, 'dashboard/web'), 'package.json'));
const { chromium } = require('playwright');
const checks = [];
const pass = name => { checks.push(name); console.log(`PASS ${checks.length}: ${name}`); };
const empty = process.env.VSS_DASHBOARD_FIXTURE_EMPTY === '1';
const liveGitHub = !empty && process.env.VSS_DASHBOARD_FIXTURE_GITHUB === '1';
const reportMode = process.env.VSS_DASHBOARD_FIXTURE_REPORTS === '1';
const fixture = await startFixture({ root, dist: resolve(process.env.VSS_DASHBOARD_FIXTURE_DIST || resolve(root, 'dashboard/web/dist')), executable: process.env.VSS_FIXTURE_EXE, empty, reports: reportMode });
let browser;
let successful = false;
let reportRevisions;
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
  if (liveGitHub) await page.clock.install();
  let snapshots = 0;
  const snapshotBodies = [];
  let overviewRequest;
  page.on('response', async response => {
    if (new URL(response.url()).pathname === '/api/v1/project/overview' && response.status() === 200) {
      try {
        snapshotBodies.push(await response.json());
        overviewRequest = response.request();
        snapshots++;
      } catch { /* failed transport is exercised separately */ }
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
  if (empty) {
    assert.ok((await page.locator('body').innerText()).includes('Synthetic Empty'));
    assert.equal(await page.locator('#tasks button').count(), 0);
    assert.match(await page.getByTestId('current-round').innerText(), /当前没有进行中的轮次/);
    assert.match(await page.locator('#tasks').innerText(), /项目尚无任务记录/);
    assert.match(await page.locator('#sessions').innerText(), /项目尚无会话记录/);
    assert.match(await page.locator('#evidence').innerText(), /项目尚无证据记录/);
    pass('registered empty SQLite project has no task rows');
    if (reportMode) {
      const authorization = await overviewRequest.headerValue('authorization');
      const response = await page.request.get(fixture.ready.origin + '/api/v1/sessions', { headers: { Authorization: authorization } });
      assert.equal(response.status(), 200);
      assert.deepEqual((await response.json()).data.sessions, []);
      await page.locator('#round-report').getByText('暂无可查看报告的开发轮次。', { exact: true }).waitFor();
      assert.equal(await page.getByTestId('sealed-report').count(), 0);
      pass('empty project has no report history through UI and authenticated API');
    }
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
    if (liveGitHub) {
      await checkGitHub({ page, fixture, streams, overviewRequest, initial: snapshotBodies.at(-1) });
    }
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
    if (reportMode) reportRevisions = await checkReports({ page, context, pair, streams, overviewRequest });
    else if (process.env.VSS_BROWSER_SCREENSHOT) await page.screenshot({ path: resolve(process.env.VSS_BROWSER_SCREENSHOT), fullPage: true });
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
  console.log(JSON.stringify({ status: 'validation', checks, browser: browser.version(), synthetic: true, report_revisions: reportRevisions }));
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

async function checkReports({ page, context, pair, streams, overviewRequest }) {
  const firstSession = '30000000-0000-4000-8000-000000000071';
  const nextSession = '30000000-0000-4000-8000-000000000072';
  const agentSession = '40000000-0000-4000-8000-000000000071';
  const foreignSession = '30000000-0000-4000-8000-000000000073';
  const taskUuid = '50000000-0000-4000-8000-000000000071';
  const firstSource = 'evidence:70000000-0000-4000-8000-000000000071';
  const lateSource = 'evidence:70000000-0000-4000-8000-000000000072';
  const localGitSource = 'evidence:70000000-0000-4000-8000-000000000073';
  const firstSummary = 'Synthetic delivery at initial review';
  const revisedSummary = 'Synthetic delivery with late verification metadata';
  const base = fixture.ready.origin + '/api/v1/sessions';
  const panel = page.locator('#round-report');
  const selector = panel.locator('#report-session');
  const revision = panel.locator('#report-revision');
  const report = page.getByTestId('sealed-report');
  const authorization = await overviewRequest.headerValue('authorization');
  assert.ok(authorization);
  const read = async (suffix, status = 200) => {
    const response = await page.request.get(base + suffix, { headers: { Authorization: authorization }, maxRedirects: 0 });
    assert.equal(response.status(), status);
    const body = await response.json();
    if (status !== 200) return;
    assert.equal(body.project_id, fixture.ready.project_id);
    const serialized = JSON.stringify(body.data);
    for (const marker of [
      foreignSession, 'foreign-only', 'synthetic-beta-evidence', 'controlled_locator', 'principal_id',
      'synthetic-private-locator', 'synthetic-report-locator', 'synthetic-live-argument', 'synthetic-live-log',
      'synthetic-github-raw-pr', 'synthetic-github-raw-check',
    ]) assert.ok(!serialized.includes(marker), 'history returned private or foreign fixture data');
    return body.data;
  };
  assert.equal((await page.request.get(base, { maxRedirects: 0 })).status(), 401);
  const summaries = await read('');
  assert.ok(summaries.sessions.every(row => row.session_id !== foreignSession));
  await read('/' + foreignSession, 404);
  await read('/' + foreignSession + '/report', 404);
  assert.equal(await selector.locator('option[value="' + foreignSession + '"]').count(), 0);
  pass('history reads require a viewer and omit a second project’s genuine sealed round');

  for (const [path, data] of [
    ['', { session_id: firstSession, task_uuids: [taskUuid], goal: 'Read credential must be rejected' }],
    ['/' + firstSession + '/finalize', { expected_session_version: 0, summary: 'Read credential must be rejected', evidence_ids: [], revise: false }],
  ]) {
    const response = await page.request.post(base + path, {
      data,
      headers: { Authorization: authorization, Origin: fixture.ready.origin, 'Idempotency-Key': 'blocked-viewer', 'X-CSRF-Token': '0'.repeat(64) },
      maxRedirects: 0,
    });
    assert.equal(response.status(), 401);
  }
  await read('/' + firstSession, 404);
  pass('paired read bearer cannot create or finalize a round');

  await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
  const streamCount = streams.length;
  await fixture.command('report-create', 'VSS_FIXTURE_REPORT_ACCEPTED');
  await selector.locator('option[value="' + firstSession + '"]').waitFor({ state: 'attached' });
  const opened = (await read('/' + firstSession)).session;
  assert.deepEqual(opened.task_uuids, [taskUuid]);
  assert.deepEqual(opened.agent_sessions, [{ agent_session_id: agentSession, agent_id: 'G03' }]);
  assert.deepEqual(opened.revisions, []);
  assert.notEqual(opened.session.session_status, 'done');
  assert.match(await page.getByTestId('current-round').innerText(), new RegExp('第 ' + opened.session.session_number + ' 轮'));
  await panel.getByText('本轮尚无已封存报告。', { exact: true }).waitFor();
  assert.equal(await report.count(), 0);
  assert.equal(streams.length, streamCount);
  pass('native HTTP creates once, replays the same key and rejects conflicts; open round appears on existing SSE');

  await fixture.command('report-seal', 'VSS_FIXTURE_REPORT_ACCEPTED');
  await selector.selectOption(firstSession);
  await report.and(page.locator('[data-revision="1"]')).waitFor();
  const original = (await read('/' + firstSession + '/report?revision=1')).report;
  const originalText = await report.innerText();
  const roundMeta = panel.locator('.report-meta');
  await roundMeta.getByText('本轮执行会话登记', { exact: true }).waitFor();
  await roundMeta.getByText('G03', { exact: true }).waitFor();
  await roundMeta.getByText(agentSession, { exact: true }).waitFor();
  pass('the selected round shows the registered agent session returned by the native service');
  const sourceIndex = new Map(original.sources.map(source => [source.id, source]));
  const section = code => report.locator('[data-section="' + code + '"]');
  assert.deepEqual(await report.locator('[data-section]').evaluateAll(nodes => nodes.map(node => node.dataset.section)), ['A', 'B', 'C', 'D', 'E', 'F', 'G']);
  await section('B').locator('[data-kind="declaration"]').filter({ hasText: firstSummary }).waitFor();
  await section('C').locator('[data-kind="fact"]').filter({ hasText: 'round-report-notes.txt' }).waitFor();
  const remote = original.sections.find(item => item.code === 'D').entries
    .find(entry => entry.kind === 'fact' && /PR #41.*[:：]\s*success[.。]/.test(entry.text));
  assert.ok(remote?.source_ids.some(id => sourceIndex.get(id)?.kind === 'github_observation'));
  assert.ok(sourceIndex.has(firstSource) && sourceIndex.has(localGitSource) && !sourceIndex.has(lateSource));
  assert.ok(original.gaps.length > 0);
  assert.ok(original.sections.every(item => item.entries.length && item.entries.every(entry => entry.source_ids.every(id => sourceIndex.has(id)))));
  assert.match((await report.locator('[data-kind="gap"]').allTextContents()).join('\n'), /unknown|unavailable|missing|未知|未采集/i);
  assert.ok((await report.getByTestId('report-hash').innerText()).includes(original.content_hash));
  assert.equal(await report.getByTestId('report-cutoff').innerText(), original.cutoff_sequence);
  const evidenceLink = report.getByRole('link', { name: firstSource, exact: true }).first();
  assert.match(await evidenceLink.getAttribute('href'), /^#/);
  await evidenceLink.click();
  await page.waitForFunction(id => document.querySelector(':target')?.getAttribute('data-source-id') === id, firstSource);
  pass('sealed report renders A–G, attributed local and GitHub evidence, explicit gaps and safe source navigation');

  await fixture.command('report-revise', 'VSS_FIXTURE_REPORT_ACCEPTED');
  await report.and(page.locator('[data-revision="2"]')).waitFor();
  const latest = (await read('/' + firstSession + '/report')).report;
  assert.equal(latest.revision, 2);
  assert.notEqual(latest.content_hash, original.content_hash);
  assert.ok(BigInt(latest.cutoff_sequence) > BigInt(original.cutoff_sequence));
  await section('B').locator('[data-kind="declaration"]').filter({ hasText: revisedSummary }).waitFor();
  assert.ok(latest.sources.some(source => source.id === lateSource));
  assert.ok(latest.sections.find(item => item.code === 'D').entries.some(entry =>
    entry.source_ids.includes(lateSource) && /unknown|unavailable|missing|not recorded|未知|未记录|缺少/i.test(entry.text)));
  await report.locator('#report-sources [data-source-id="' + lateSource + '"]').waitFor();
  const detail = (await read('/' + firstSession)).session;
  assert.equal(detail.session.session_status, 'done');
  assert.deepEqual(detail.revisions.map(item => item.revision).sort(), [1, 2]);
  await page.locator('#tasks button').filter({ hasText: 'DDP-07' }).click();
  await page.locator('#task-detail [data-status="ready"]').waitFor();
  assert.equal(streams.length, streamCount);
  pass('late unknown-coverage test evidence creates an explicit second revision without advancing its task or reconnecting SSE');
  if (process.env.VSS_BROWSER_SCREENSHOT) await panel.screenshot({ path: resolve(process.env.VSS_BROWSER_SCREENSHOT) });

  await revision.selectOption('1');
  await report.and(page.locator('[data-revision="1"]')).waitFor();
  assert.equal(await report.innerText(), originalText);
  await fixture.command('report-new', 'VSS_FIXTURE_REPORT_ACCEPTED');
  await selector.locator('option[value="' + nextSession + '"]').waitFor({ state: 'attached' });
  assert.equal(await selector.inputValue(), firstSession);
  assert.equal(await report.innerText(), originalText);
  assert.deepEqual((await read('/' + firstSession + '/report?revision=1')).report, original);
  assert.equal(streams.length, streamCount);

  const reopened = await context.newPage();
  await reopened.goto(fixture.ready.origin);
  await pair(reopened);
  const current = (await read('/' + nextSession)).session;
  assert.deepEqual(current.agent_sessions, []);
  const reopenedMeta = reopened.locator('#round-report .report-meta');
  await reopenedMeta.getByText('本轮尚无执行会话登记记录。', { exact: true }).waitFor();
  assert.equal(await reopenedMeta.getByText(agentSession, { exact: true }).count(), 0);
  assert.match(await reopened.getByTestId('current-round').innerText(), new RegExp('第 ' + current.session.session_number + ' 轮'));
  await reopened.locator('#round-report').getByText('本轮尚无已封存报告。', { exact: true }).waitFor();
  assert.equal(await reopened.getByTestId('sealed-report').count(), 0);
  await reopened.locator('#report-session').selectOption(firstSession);
  await reopenedMeta.getByText(agentSession, { exact: true }).waitFor();
  await reopened.getByTestId('sealed-report').and(reopened.locator('[data-revision="2"]')).waitFor();
  await reopened.locator('#report-revision').selectOption('1');
  const reopenedOriginal = reopened.getByTestId('sealed-report').and(reopened.locator('[data-revision="1"]'));
  await reopenedOriginal.waitFor();
  assert.equal(await reopenedOriginal.innerText(), originalText);
  await reopened.close();
  await page.locator('#tasks button').filter({ hasText: 'DDP-03' }).click();
  pass('new session updates live history, and an independently paired tab reopens the immutable first report');

  return [original, latest].map(({ revision, cutoff_sequence, content_hash }) => ({ revision, cutoff_sequence, content_hash }));
}

async function checkGitHub({ page, fixture, streams, overviewRequest, initial }) {
  const repository = 'fixture-owner/synthetic-alpha';
  const head = 'abcdef0123456789abcdef0123456789abcdef01';
  const rows = body => body.data.github_pull_requests;
  const pull = (body, number) => rows(body).find(row => row.pull_number === number);
  const detail = number => page.locator('#task-detail .pull-detail').filter({
    has: page.getByRole('link', { name: `${repository} #${number}`, exact: true }),
  });
  const field = (card, label) => card.locator('dl > div').filter({
    has: page.getByText(label, { exact: true }),
  }).locator('dd');
  const hidden = [
    'synthetic-beta-github', 'synthetic-github-private-source', 'synthetic-github-private-principal',
    'synthetic-github-raw-pr', 'synthetic-github-raw-check', 'synthetic-github-raw-error',
  ];
  const publicKeys = [
    'task_uuid', 'development_session_id', 'repository', 'pull_number', 'pr', 'ci', 'checks',
    'sync_status', 'last_attempt_at', 'last_success_at', 'last_success_head', 'issue', 'fresh_until', 'next_sync_at',
  ].sort();
  function assertProjection(body) {
    assert.equal(body.project_id, fixture.ready.project_id);
    assert.deepEqual(rows(body).map(row => row.pull_number).sort((a, b) => a - b), [41, 42]);
    const serialized = JSON.stringify(body);
    for (const marker of hidden) assert.ok(!serialized.includes(marker));
    for (const row of rows(body)) {
      assert.equal(row.repository, repository);
      assert.equal(row.task_uuid, body.data.tasks.find(task => task.task_id === 'DDP-03').task_uuid);
      assert.equal(row.development_session_id, body.data.sessions[0].session_id);
      assert.deepEqual(Object.keys(row).sort(), publicKeys);
    }
  }
  assertProjection(initial);
  for (const number of [41, 42]) {
    const row = pull(initial, number);
    assert.equal(row.sync_status, 'never');
    assert.equal(row.ci, 'unknown');
    assert.equal(row.last_attempt_at, null);
    assert.equal(row.last_success_at, null);
    assert.equal(await field(detail(number), '同步状态').innerText(), '尚未采集');
    assert.equal(await field(detail(number), '当前 CI 汇总').innerText(), '未知');
  }
  pass('registered GitHub targets initially show unknown and the full snapshot includes only this project');

  await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
  const streamCount = streams.length;
  let navigated = false;
  const observeNavigation = () => { navigated = true; };
  page.on('framenavigated', observeNavigation);
  async function sync(command, number, matches, prior) {
    const refresh = page.waitForResponse(async response => {
      if (response.status() !== 200 || new URL(response.url()).pathname !== '/api/v1/project/overview') return false;
      return matches(pull(await response.json(), number));
    });
    const [, response] = await Promise.all([fixture.command(command, 'VSS_FIXTURE_GITHUB_ACCEPTED'), refresh]);
    const refreshed = await response.json();
    assertProjection(refreshed);
    assert.ok(BigInt(refreshed.data.watermark) > BigInt(prior.data.watermark));
    assert.equal(streams.length, streamCount);
    assert.equal(navigated, false);
    return refreshed;
  }

  const success = await sync('github-success', 41, row => row?.ci === 'success', initial);
  const good = pull(success, 41);
  assert.equal(good.sync_status, 'fresh');
  assert.equal(good.issue, null);
  assert.deepEqual(good.pr, { head_sha: head, base_branch: 'main', state: 'open', updated_at: '2026-11-18T03:01:00Z' });
  assert.equal(good.last_success_head, head);
  assert.ok(good.last_success_at > 0 && good.last_attempt_at > 0);
  assert.ok(good.fresh_until > good.last_success_at);
  assert.ok(good.next_sync_at >= good.last_attempt_at + 240 && good.fresh_until < good.next_sync_at);
  assert.deepEqual(good.checks, [{ name: 'synthetic-required-check', app_id: 15368, state: 'success' }]);
  await field(detail(41), '当前 CI 汇总').filter({ hasText: /^通过$/u }).waitFor();
  assert.equal(await field(detail(41), '最近观测的提交').innerText(), head);
  assert.match(await field(detail(41), '必需检查').innerText(), /synthetic-required-check.*通过/u);
  assert.equal(await detail(41).getByRole('link').getAttribute('href'), `https://github.com/${repository}/pull/41`);
  assert.equal(await field(detail(41), '最近同步成功').locator('time').getAttribute('datetime'), new Date(good.last_success_at * 1000).toISOString());
  pass('same-head completed required check and last success reach the UI on the existing SQLite/SSE connection');

  const limited = await sync('github-limit', 42, row => row?.issue === 'rate_limited', success);
  const unknown = pull(limited, 42);
  assert.equal(unknown.sync_status, 'stale');
  assert.equal(unknown.ci, 'unknown');
  assert.equal(unknown.pr, null);
  assert.equal(unknown.last_success_at, null);
  assert.equal(unknown.last_success_head, null);
  assert.deepEqual(unknown.checks, []);
  assert.ok(unknown.next_sync_at >= unknown.last_attempt_at + 120);
  await field(detail(42), '同步状态').filter({ hasText: /^已过期 · 请求受限（403 \/ 429）$/u }).waitFor();
  assert.equal(await field(detail(42), '当前 CI 汇总').innerText(), '未知');
  assert.equal(await detail(42).getByText('通过', { exact: false }).count(), 0);
  assert.equal(await field(detail(41), '当前 CI 汇总').innerText(), '通过');
  for (const marker of hidden) assert.equal(await page.getByText(marker, { exact: false }).count(), 0);
  assert.equal(streams.length, streamCount);
  assert.equal(navigated, false);
  page.off('framenavigated', observeNavigation);
  pass('synthetic 429 persists a bounded retry and renders unknown without a pass or disclosure');

  const endpoint = `${fixture.ready.origin}/api/v1/git/pull-requests`;
  const anonymous = await page.request.get(endpoint, { maxRedirects: 0 });
  assert.equal(anonymous.status(), 401);
  const authorization = await overviewRequest.headerValue('authorization');
  assert.ok(authorization);
  const authorized = await page.request.get(endpoint, {
    headers: { Authorization: authorization },
    maxRedirects: 0,
  });
  assert.equal(authorized.status(), 200);
  const response = await authorized.json();
  assert.equal(response.project_id, fixture.ready.project_id);
  assert.deepEqual(response.data.pull_requests, rows(limited));
  pass('standalone GitHub read requires a paired viewer and matches the project-bound public snapshot');

  let expiryReads = 0;
  const observeOverview = request => {
    if (new URL(request.url()).pathname === '/api/v1/project/overview') expiryReads++;
  };
  page.on('request', observeOverview);
  const remaining = good.fresh_until * 1000 - await page.evaluate(() => Date.now());
  assert.ok(remaining > 0);
  await page.clock.fastForward(remaining + 500);
  await field(detail(41), '同步状态').filter({ hasText: /^已过期$/u }).waitFor();
  assert.equal(await field(detail(41), '当前 CI 汇总').innerText(), '未知');
  assert.match(await field(detail(41), '必需检查').innerText(), /synthetic-required-check.*未知/u);
  assert.equal(await field(detail(41), '最近观测的提交').innerText(), head);
  assert.ok(await page.evaluate(() => Date.now()) < good.next_sync_at * 1000);
  await page.getByTestId('connection').filter({ hasText: '实时连接' }).waitFor();
  assert.equal(streams.length, streamCount);
  assert.equal(expiryReads, 0);
  page.off('request', observeOverview);
  pass('freshness expires before the deferred retry and Edge shows unknown on the existing snapshot and SSE connection');
}
