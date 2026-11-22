import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { startLoadFixture } from './fixture.mjs';
import { expectCommitted, launchRoundBrowser, pair } from './restart-browser.mjs';

const expectedTask = 'SCALE-00002';
const round = value => Math.round(value * 10) / 10;

async function viewSample(browser, fixture, expectedCount) {
  const context = await browser.newContext();
  try {
    await context.addInitScript(() => {
      const receipt = {};
      Object.defineProperty(window, 'vssReadPhaseTiming', { value: receipt });
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function(record, key) {
        const initial = receipt.cacheStart === undefined && this.name === 'projection' &&
          key === 'current' && this.transaction.db.name.startsWith('vss-round-');
        if (initial) {
          receipt.cacheStart = performance.now();
          this.transaction.addEventListener('complete', () => {
            receipt.cacheComplete = performance.now();
          }, { once: true });
        }
        const result = put.apply(this, arguments);
        if (initial) receipt.cachePutReturned = performance.now();
        return result;
      };
      document.addEventListener('click', event => {
        if (event.target.closest?.('#tasks .task-list > button')) receipt.clicked = performance.now();
      }, { capture: true });
      const observe = new MutationObserver(() => {
        if (receipt.firstTasks === undefined && document.querySelector('#tasks .task-list > button')) {
          receipt.firstTasks = performance.now();
        }
        const detail = document.querySelector('#task-detail .mono');
        if (receipt.clicked !== undefined && detail?.textContent === 'SCALE-00002') {
          receipt.details = performance.now();
          observe.disconnect();
        }
      });
      observe.observe(document, { childList: true, characterData: true, subtree: true });
    });
    const viewer = await pair(context, fixture);
    const list = viewer.page.locator('#tasks .task-list > button');
    assert.equal(await list.count(), expectedCount);
    await list.nth(1).click();
    await viewer.page.locator('#task-detail').getByText(expectedTask, { exact: true }).waitFor();
    await expectCommitted(viewer.page, String(fixture.ready.dataset.historical_events));
    return await viewer.page.evaluate(() => {
      const entries = performance.getEntriesByType('resource');
      const claim = entries.findLast(e => new URL(e.name).pathname === '/api/v1/auth/pairing/claim');
      const snapshot = entries.find(e => new URL(e.name).pathname === '/api/v1/project/overview');
      const events = window.vssReadPhaseTiming;
      return {
        claim_finish: claim?.responseEnd,
        snapshot_request: snapshot?.requestStart,
        snapshot_response_start: snapshot?.responseStart,
        snapshot_response_end: snapshot?.responseEnd,
        ...events,
      };
    });
  } finally {
    await context.close();
  }
}

async function run() {
  assert.equal(process.platform, 'win32');
  assert.ok(process.argv.length === 2 || (process.argv.length === 3 && process.argv[2] === '--smoke'));
  const smoke = process.argv[2] === '--smoke';
  const root = resolve(import.meta.dirname, '../../..');
  const fixture = await startLoadFixture({
    root, executable: process.env.VSS_FIXTURE_EXE, smoke,
    dist: resolve(process.env.VSS_DASHBOARD_FIXTURE_DIST ?? resolve(root, 'dashboard/web/dist')),
  });
  let browser;
  try {
    const expectedCount = smoke ? 100 : 10_000;
    assert.equal(fixture.ready.dataset.tasks, expectedCount);
    assert.equal(fixture.ready.dataset.historical_events, smoke ? 1000 : 1_000_000);
    assert.equal(new URL(fixture.ready.origin).hostname, '127.0.0.1');
    browser = await launchRoundBrowser();
    const samples = [];
    for (let i = 0; i < 5; i++) {
      const t = await viewSample(browser, fixture, expectedCount);
      const durations = {
        navigation_to_approval_claim_ms: t.claim_finish,
        claim_to_snapshot_request_ms: t.snapshot_request - t.claim_finish,
        snapshot_request_to_headers_ms: t.snapshot_response_start - t.snapshot_request,
        snapshot_headers_to_body_ms: t.snapshot_response_end - t.snapshot_response_start,
        body_to_indexeddb_put_ms: t.cacheStart - t.snapshot_response_end,
        indexeddb_put_js_ms: t.cachePutReturned - t.cacheStart,
        indexeddb_commit_ms: t.cacheComplete - t.cachePutReturned,
        persisted_projection_to_first_task_dom_ms: t.firstTasks - t.cacheComplete,
        task_click_to_detail_dom_ms: t.details - t.clicked,
        navigation_to_task_dom_ms: t.firstTasks,
        navigation_to_detail_dom_ms: t.details,
      };
      assert.ok(Object.values(durations).every(value => Number.isFinite(value) && value >= 0), 'first-view timing checkpoints ' + JSON.stringify(t));
      samples.push(Object.fromEntries(Object.entries(durations).map(([label, value]) => [label, round(value)])));
    }
    console.log(JSON.stringify({
      profile: 'ddp09-first-view-phases', smoke, sqlite: fixture.ready.sqlite,
      edge: browser.version(), dataset: fixture.ready.dataset, samples,
    }));
  } finally {
    try { await browser?.close(); } finally { await fixture.close(true); }
  }
}

try {
  await run();
} catch (error) {
  console.error('FAIL ' + (error instanceof Error ? error.message.split('\n')[0] : 'first-view phases'));
  process.exitCode = 1;
}
