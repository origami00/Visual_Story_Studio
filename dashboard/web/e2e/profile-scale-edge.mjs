import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstat, mkdtemp, readFile, realpath, rename } from 'node:fs/promises';
import { arch, cpus, release, tmpdir, totalmem, userInfo } from 'node:os';
import { join, resolve } from 'node:path';

import { startRelease } from './fixture.mjs';
import { expectCommitted, launchRoundBrowser, pair, requirePlainDirectory } from './restart-browser.mjs';

const projectId = '10000000-0000-4000-8000-000000000001';
const sampleCount = 20;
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
  const startup = [], firstView = [], snapshot = [], claims = [];
  let browser;
  let service;
  try {
    browser = await launchRoundBrowser();
    const browserVersion = browser.version();
    for (let sample = 0; sample < sampleCount; sample++) {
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
        const navigation = performance.now();
        const viewer = await pair(context, service);
        const tasks = viewer.page.locator('#tasks .task-list > button');
        await tasks.nth(1).click();
        await viewer.page.locator('#task-detail').getByText('SCALE-00002', { exact: true }).waitFor();
        firstView.push(performance.now() - navigation);
        assert.equal(await tasks.count(), expected.tasks);
        assert.equal(await viewer.page.locator('#sessions .records > li').count(), expected.open_sessions);
        await viewer.page.locator('[data-testid="connection"][data-live="true"]').waitFor();
        await expectCommitted(viewer.page, String(expected.historical_events));
        const timing = await viewer.page.evaluate(() => {
          const entry = performance.getEntriesByName(location.origin + '/api/v1/project/overview?snapshot=full')[0];
          const responses = performance.getEntriesByName(location.origin + '/api/v1/auth/pairing/claim');
          return {
            snapshot: entry?.requestStart ? entry.responseEnd - entry.requestStart : null,
            claim: responses.at(-1)?.responseEnd ?? null,
          };
        });
        assert.ok(Number.isFinite(timing.snapshot) && timing.snapshot > 0,
          'browser measured the full authenticated snapshot response');
        assert.ok(Number.isFinite(timing.claim) && timing.claim > 0,
          'browser measured the successful pairing claim');
        snapshot.push(timing.snapshot);
        claims.push(timing.claim);
      } finally {
        await context.close();
      }
      await service.close(true);
      service = undefined;
      console.log('PASS packaged Release and Edge sample ' + (sample + 1));
    }
    console.log(JSON.stringify({
      profile: 'ddp09-packaged-release-full-volume-edge',
      synthetic: true, standard_user: true, browser: browserVersion, node: process.version,
      windows: release(), arch: arch(), cpu: cpus()[0]?.model,
      logical_cpus: cpus().length, memory_bytes: totalmem(),
      dataset: fixture.dataset, sqlite: fixture.sqlite, database_bytes: fixture.database_bytes,
      seed_ms: fixture.seed_ms, executable_sha256: executableSha256, index_html_sha256: indexSha256,
      attempted: sampleCount, completed: sampleCount, errors: 0,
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
