import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstat, mkdtemp, readFile, realpath, rename } from 'node:fs/promises';
import { arch, cpus, release, tmpdir, totalmem, userInfo } from 'node:os';
import { join, resolve } from 'node:path';

import { startRelease } from './fixture.mjs';
import { expectCommitted, launchRoundBrowser, pair, requirePlainDirectory } from './restart-browser.mjs';

const projectId = '10000000-0000-4000-8000-000000000001';
const edgeProcessCount = 3;
const samplesPerProcess = 2;
const sampleCount = edgeProcessCount * samplesPerProcess;
const expected = {
  agents: 30, agent_sessions: 10, historical_events: 1_000_000,
  open_sessions: 10, projects: 1, tasks: 10_000, worktree_records: 20,
};

function seedHistory(executable, databaseRoot) {
  const run = spawnSync(executable, [
    'runtime::tests::scale::prepare_release_store', '--ignored', '--exact', '--nocapture',
  ], {
    env: { ...process.env, VSS_DDP09_SCALE_ROOT: databaseRoot },
    encoding: 'utf8', windowsHide: true, timeout: 240_000, maxBuffer: 1024 * 1024,
  });
  assert.equal(run.status, 0, 'full-volume synthetic database preparation');
  const prefix = 'VSS_SCALE_FIXTURE_READY ';
  const line = run.stdout.split(/\r?\n/).find(line => line.startsWith(prefix));
  assert.ok(line, 'seed returned a synthetic receipt');
  const fixture = JSON.parse(line.slice(prefix.length));
  assert.deepEqual(fixture.dataset, expected);
  assert.ok(Number.isFinite(fixture.database_bytes) && fixture.database_bytes > 0);
  return fixture;
}

function summarize(readings, target) {
  const sorted = readings.toSorted((a, b) => a - b);
  const percentile = p => sorted[Math.ceil(p * sorted.length) - 1];
  return {
    sample_count: sorted.length, first_ms: readings[0], p50_ms: percentile(0.50),
    p95_ms: percentile(0.95), p99_ms: percentile(0.99), max_ms: sorted.at(-1),
    ...(target === undefined ? {} : { target_ms: target, over_target: sorted.filter(ms => ms > target).length }),
    readings_ms: readings,
  };
}

async function trackFirstProjection(context) {
  await context.addInitScript(() => {
    const timings = [];
    Object.defineProperty(window, 'vssFirstProjectionTiming', { value: timings });
    const domTiming = {};
    Object.defineProperty(window, 'vssFirstTaskListTiming', { value: domTiming });
    const observer = new MutationObserver(() => {
      if (document.querySelector('#tasks .task-list > button')) {
        domTiming.ready = performance.now();
        observer.disconnect();
      }
    });
    observer.observe(document, { childList: true, subtree: true });
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function(record, key) {
      const result = put.apply(this, arguments);
      if (timings.length === 0 && this.name === 'projection' && key === 'current' &&
          this.transaction.db.name.startsWith('vss-round-')) {
        timings.push(performance.now());
        this.transaction.addEventListener('complete', () => timings.push(performance.now()), { once: true });
      }
      return result;
    };
  });
}

async function run() {
  // The PowerShell launcher validates the hosted runner and the child's SID and privileges.
  assert.ok(process.platform === 'win32' && /^VssCi[0-9a-f]{12}$/.test(userInfo().username),
    'test requires a disposable standard Windows CI user');

  assert.equal(process.argv.length, 4, 'expected package directory and disposable LocalAppData');
  const packageRoot = await realpath(resolve(process.argv[2]));
  const localData = await realpath(resolve(process.argv[3]));
  const temp = await realpath(tmpdir());
  assert.equal(temp.toLowerCase(), join(localData, 'Temp').toLowerCase());
  assert.ok(packageRoot.toLowerCase().startsWith(join(temp, 'vss-ddp09-package-').toLowerCase()),
    'extracted package must be in the disposable profile');

  const shared = join(localData, 'VisualStoryStudio');
  await requirePlainDirectory(localData);
  await assert.rejects(lstat(shared), { code: 'ENOENT' });
  const databaseRoot = await mkdtemp(join(temp, 'vss-ddp09-scale-'));
  await requirePlainDirectory(databaseRoot);
  const fixture = seedHistory(process.env.VSS_FIXTURE_EXE, databaseRoot);
  console.log('Prepared 1,000,000 synthetic events and 10,000 task projections in ' +
    Math.round(fixture.seed_ms) + ' ms.');
  const sourceProfile = join(databaseRoot, 'VisualStoryStudio');
  await requirePlainDirectory(sourceProfile);
  // The in-volume rename keeps the native Dashboard's protected DACLs.
  await rename(sourceProfile, shared);
  await requirePlainDirectory(join(shared, 'Dashboard'));

  const executable = join(packageRoot, 'vss-dashboard.exe');
  const dist = join(packageRoot, 'dist');
  const executableSha256 = createHash('sha256').update(await readFile(executable)).digest('hex');
  const indexSha256 = createHash('sha256').update(await readFile(join(dist, 'index.html'))).digest('hex');
  const startup = [], firstView = [], snapshot = [], claims = [], trials = [];
  let browser;
  let browserVersion;
  let service;
  try {
    for (let sample = 0; sample < sampleCount; sample++) {
      const freshEdgeProcess = sample % samplesPerProcess === 0;
      if (freshEdgeProcess) {
        await browser?.close();
        browser = await launchRoundBrowser();
        browserVersion = browser.version();
      }
      service = await startRelease({ root: packageRoot, dist, executable, projectId });
      assert.equal(service.ready.origin, 'http://127.0.0.1:4310');
      assert.equal(service.ready.environment, 'development');
      assert.equal(service.ready.project_id, projectId);
      assert.equal(service.ready.instance_id, fixture.instance_id);
      assert.equal(service.ready.data_generation, fixture.data_generation);
      assert.ok(Number.isFinite(service.startupMs) && service.startupMs > 0);
      startup.push(service.startupMs);
      const context = await browser.newContext();
      try {
        await trackFirstProjection(context);
        const stages = {};
        const navigation = performance.now();
        const viewer = await pair(context, service, stages);
        const tasksReady = performance.now();
        const tasks = viewer.page.locator('#tasks .task-list > button');
        await tasks.nth(1).click();
        await viewer.page.locator('#task-detail').getByText('SCALE-00002', { exact: true }).waitFor();
        const interacted = performance.now();
        firstView.push(interacted - navigation);
        stages.task_list_to_interaction_ms = interacted - tasksReady;
        assert.equal(await tasks.count(), expected.tasks);
        assert.equal(await viewer.page.locator('#sessions .records > li').count(), expected.open_sessions);
        await viewer.page.locator('[data-testid="connection"][data-live="true"]').waitFor();
        await expectCommitted(viewer.page, String(expected.historical_events));
        const timing = await viewer.page.evaluate(() => {
          const entry = performance.getEntriesByName(location.origin + '/api/v1/project/overview?snapshot=full')[0];
          const responses = performance.getEntriesByName(location.origin + '/api/v1/auth/pairing/claim');
          const [cachePut, cacheCommitted] = window.vssFirstProjectionTiming;
          return {
            dom_content_loaded_ms: performance.getEntriesByType('navigation')[0]?.domContentLoadedEventEnd,
            claim_end_ms: responses.at(-1)?.responseEnd,
            snapshot_request_ms: entry?.requestStart,
            snapshot_headers_ms: entry?.responseStart,
            snapshot_end_ms: entry?.responseEnd,
            cache_put_ms: cachePut,
            cache_committed_ms: cacheCommitted,
            task_list_dom_ms: window.vssFirstTaskListTiming.ready,
          };
        });
        const { claim_end_ms, snapshot_request_ms, snapshot_headers_ms, snapshot_end_ms,
          cache_put_ms, cache_committed_ms, dom_content_loaded_ms, task_list_dom_ms } = timing;
        assert.ok([dom_content_loaded_ms, claim_end_ms, snapshot_request_ms, snapshot_headers_ms,
          snapshot_end_ms, cache_put_ms, cache_committed_ms, task_list_dom_ms].every(value => Number.isFinite(value) && value > 0),
        'browser returned the pairing, snapshot and initial IndexedDB timestamps');
        assert.ok(claim_end_ms <= snapshot_request_ms && snapshot_request_ms <= snapshot_headers_ms &&
          snapshot_headers_ms <= snapshot_end_ms && snapshot_end_ms <= cache_put_ms &&
          cache_put_ms <= cache_committed_ms, 'browser timestamps follow the initial data flow');
        snapshot.push(snapshot_end_ms - snapshot_request_ms);
        claims.push(claim_end_ms);
        trials.push({
          fresh_edge_process: freshEdgeProcess,
          first_interaction_ms: interacted - navigation,
          driver_stages: stages,
          browser_timestamps_from_navigation_ms: timing,
        });
      } finally {
        await context.close();
      }
      await service.close(true);
      service = undefined;
      console.log('PASS packaged Release and Edge sample ' + (sample + 1));
    }
    console.log(JSON.stringify({
      profile: 'ddp09-packaged-release-cold-edge-timing',
      synthetic: true, standard_user: true, browser: browserVersion, node: process.version,
      windows: release(), arch: arch(), cpu: cpus()[0]?.model,
      logical_cpus: cpus().length, memory_bytes: totalmem(),
      dataset: fixture.dataset, sqlite: fixture.sqlite, database_bytes: fixture.database_bytes,
      seed_ms: fixture.seed_ms, executable_sha256: executableSha256, index_html_sha256: indexSha256,
      attempted: sampleCount, completed: sampleCount, errors: 0,
      edge_processes: edgeProcessCount, samples_per_process: samplesPerProcess, trials,
      release_to_authenticated_status_ms: summarize(startup, 5000),
      navigation_to_task_interaction_ms: summarize(firstView, 2000),
      navigation_to_successful_pairing_claim_ms: summarize(claims),
      full_snapshot_browser_request_ms: summarize(snapshot, 500),
    }));
  } finally {
    try { await browser?.close(); } finally { await service?.close(); }
  }
}

try {
  await run();
} catch (error) {
  console.error('FAIL ' + (error instanceof Error ? error.message.split('\n')[0] : 'scale Edge validation'));
  process.exitCode = 1;
}
