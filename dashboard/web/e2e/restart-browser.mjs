import { setTimeout as delay } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { lstat, mkdtemp, realpath, rename, rm } from 'node:fs/promises';
import { get as httpGet } from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir, userInfo } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { startFixture, startRelease } from './fixture.mjs';

const root = resolve(import.meta.dirname, '../../..');
const web = resolve(root, 'dashboard/web');
const require = createRequire(resolve(process.env.VSS_PLAYWRIGHT_ROOT || web, 'package.json'));
const { chromium } = require('playwright');
const executable = process.env.VSS_FIXTURE_EXE;

const projectId = '10000000-0000-4000-8000-000000000001';
const sessionId = '30000000-0000-4000-8000-000000000071';
const taskEventId = '60000000-0000-4000-8000-000000000011';
const agentEventId = '60000000-0000-4000-8000-000000000012';
const overviewPath = '/api/v1/project/overview';
const snapshotPath = overviewPath + '?snapshot=full';
const sessionPath = '/api/v1/sessions/' + sessionId;
const releasePort = 4310;
const releaseSamples = 20;
const tasks = snapshot => snapshot.data.tasks;
const replayTask = snapshot => tasks(snapshot).find(task => task.task_id === 'DDP-03');
const elapsedMs = start => Math.round((performance.now() - start) * 10) / 10;

export async function requirePlainDirectory(path) {
  const item = await lstat(path);
  const resolved = await realpath(path);
  assert.ok(item.isDirectory() && !item.isSymbolicLink() && resolved.toLowerCase() === path.toLowerCase(),
    'the synthetic Dashboard path must resolve directly to a plain directory');
}

async function installSyntheticStore(sourceRoot, targetDashboard) {
  const shared = join(sourceRoot, 'VisualStoryStudio');
  const dashboard = join(shared, 'Dashboard');
  const source = join(dashboard, 'Development');
  const target = join(targetDashboard, 'Development');
  for (const path of [sourceRoot, shared, dashboard, source, targetDashboard]) {
    await requirePlainDirectory(path);
  }
  await assert.rejects(lstat(target), { code: 'ENOENT' });
  await rename(source, target);
  await requirePlainDirectory(target);
}

function summarizeStartup(readings) {
  const sorted = readings.toSorted((a, b) => a - b);
  const percentile = p => sorted[Math.ceil(sorted.length * p) - 1];
  return {
    sample_count: sorted.length,
    failed: 0,
    p50_ms: percentile(0.5),
    p95_ms: percentile(0.95),
    p99_ms: percentile(0.99),
    max_ms: sorted.at(-1),
    over_5000_ms: sorted.filter(ms => ms > 5000).length,
    readings_ms: readings,
  };
}

export async function pair(context, fixture, timing) {
  let previous = performance.now();
  const mark = stage => {
    if (!timing) return;
    const now = performance.now();
    timing[stage] = now - previous;
    previous = now;
  };
  const page = await context.newPage();
  mark('edge_page_creation_ms');
  page.setDefaultTimeout(15000);
  const navigationStarted = performance.now();
  await page.goto(fixture.ready.origin, { timeout: 15000 });
  const startPairing = page.getByRole('button', { name: '开始配对', exact: true });
  await startPairing.waitFor();
  assert.equal(await page.locator('#tasks').count(), 0);
  mark('page_created_to_pairing_button_ms');
  await startPairing.click();
  const code = await page.getByTestId('pair-code').innerText();
  assert.ok(/^[A-Z0-9]{8}$/.test(code.trim()), 'fixture pairing code shape');
  mark('pairing_button_to_code_ms');
  const [overview] = await Promise.all([
    page.waitForResponse(response => response.status() === 200 && new URL(response.url()).pathname === overviewPath),
    fixture.command('pair ' + code.trim(), 'VSS_PAIR_ACCEPTED'),
  ]);
  mark('pairing_code_to_overview_headers_ms');
  const authorization = await overview.request().headerValue('authorization');
  assert.ok(authorization?.startsWith('Bearer '), 'paired request has a read bearer');
  await page.locator('#tasks').waitFor();
  mark('overview_headers_to_task_list_ms');
  return { page, authorization, origin: fixture.ready.origin, dashboardMs: elapsedMs(navigationStarted) };
}

function get(viewer, path) {
  return fetch(viewer.origin + path, {
    headers: { Authorization: viewer.authorization, Connection: 'close' },
    redirect: 'error',
    signal: AbortSignal.timeout(10000),
  });
}

async function read(viewer, path) {
  const response = await get(viewer, path);
  assert.equal(response.status, 200, path);
  return response.json();
}

async function history(viewer) {
  const { page } = viewer;
  const detail = (await read(viewer, sessionPath)).data.session;
  assert.deepEqual(detail.revisions.map(item => item.revision).sort(), [1, 2]);
  assert.equal(detail.session.session_id, sessionId);
  assert.equal(detail.task_uuids.length, 1);
  await page.locator('#report-session').selectOption(sessionId);
  const revisions = [];
  for (const number of [1, 2]) {
    const report = (await read(viewer, sessionPath + '/report?revision=' + number)).data.report;
    const section = page.getByTestId('sealed-report').and(page.locator('[data-revision="' + number + '"]'));
    await page.locator('#report-revision').selectOption(String(number));
    await section.waitFor();
    assert.equal(report.revision, number);
    assert.match(report.content_hash, /^[0-9a-f]{64}$/);
    assert.ok(report.sources.length > 0);
    assert.deepEqual(await section.locator('[data-section]').evaluateAll(nodes => nodes.map(node => node.dataset.section)),
      ['A', 'B', 'C', 'D', 'E', 'F', 'G']);
    assert.ok((await section.getByTestId('report-hash').innerText()).includes(report.content_hash));
    assert.equal(await section.getByTestId('report-cutoff').innerText(), report.cutoff_sequence);
    revisions.push({ report, text: await section.innerText() });
  }
  assert.equal(revisions[0].report.report_id, revisions[1].report.report_id);
  assert.notEqual(revisions[0].report.content_hash, revisions[1].report.content_hash);
  assert.ok(BigInt(revisions[0].report.cutoff_sequence) < BigInt(revisions[1].report.cutoff_sequence));
  return { detail, revisions };
}

// Read the projection through a separate IndexedDB transaction. Playwright
// waitForFunction treats a returned Promise as truthy before its value settles.
export async function expectCommitted(page, cursor, timeout = 15_000) {
  const deadline = performance.now() + timeout;
  let actual;
  do {
    actual = await page.evaluate(async () => {
      const entry = (await indexedDB.databases()).find(db => db.name?.startsWith('vss-round-'));
      if (!entry) return null;
      const db = await new Promise((resolve, reject) => {
        const request = indexedDB.open(entry.name);
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      try {
        if (!db.objectStoreNames.contains('projection')) return null;
        const record = await new Promise((resolve, reject) => {
          const request = db.transaction('projection').objectStore('projection').get('current');
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => reject(request.error);
        });
        return record?.cursor ?? null;
      } finally {
        db.close();
      }
    });
    if (actual === cursor) return;
    const remaining = deadline - performance.now();
    if (remaining > 0) await delay(Math.min(50, remaining));
  } while (performance.now() < deadline);
  throw new Error('Expected committed cursor ' + cursor + ', last read ' + (actual ?? 'none'));
}

function replay(viewer, before, cursor, afterTask, watermark) {
  const expected = [
    { id: taskEventId, type: 'task.updated', sequence: afterTask.last_event_sequence },
    { id: agentEventId, type: 'agent.task_started', sequence: watermark },
  ];

  return new Promise((resolve, reject) => {
    let request;
    let response;
    let finished = false;
    let buffer = '';
    let quiet;
    const sequences = [];
    const deadline = setTimeout(() => finish(new Error('SSE replay did not verify within twelve seconds')), 12000);

    function finish(error) {
      if (finished) return;
      finished = true;
      clearTimeout(deadline);
      clearTimeout(quiet);
      response?.destroy();
      request?.destroy();
      if (error) reject(error);
      else resolve(sequences);
    }

    function onChunk(chunk) {
      if (finished) return;
      buffer = (buffer + chunk).replaceAll('\r\n', '\n');
      try {
        let end;
        while ((end = buffer.indexOf('\n\n')) !== -1) {
          const lines = buffer.slice(0, end).split('\n');
          buffer = buffer.slice(end + 2);
          const dataLine = lines.find(line => line.startsWith('data: '));
          if (!dataLine) continue;
          const event = expected[sequences.length];
          assert.ok(event, 'unexpected extra replay frame');
          const frame = JSON.parse(dataLine.slice(6));
          assert.ok(lines.includes('event: ' + event.type), 'ordered SSE event type');
          assert.ok(lines.includes('id: ' + event.sequence), 'persisted SSE sequence');
          assert.equal(frame.sequence_number, event.sequence);
          assert.equal(frame.event_id, event.id);
          if (event.type === 'task.updated') {
            assert.equal(frame.entity_id, afterTask.task_uuid);
            assert.equal(frame.row_version, afterTask.row_version);
            assert.equal(frame.projection_delta.last_event_sequence, afterTask.last_event_sequence);
          } else {
            assert.equal(frame.task_uuid, afterTask.task_uuid);
          }
          sequences.push(frame.sequence_number);
          // Keep reading through one replay poll. Any extra data frame fails.
          if (sequences.length === expected.length) quiet = setTimeout(() => finish(), 1250);
        }
      } catch (error) {
        finish(error);
      }
    }

    try {
      request = httpGet(new URL('/api/v1/events/stream', viewer.origin), {
        agent: false,
        headers: {
          Authorization: viewer.authorization,
          Accept: 'text/event-stream',
          'Last-Event-ID': cursor,
          'X-VSS-Data-Generation': before.data_generation,
          'X-VSS-Scope-Binding': before.data.scope_binding,
        },
      }, incoming => {
        response = incoming;
        response.once('error', finish);
        try {
          assert.equal(response.statusCode, 200);
          assert.match(response.headers['content-type'] ?? '', /^text\/event-stream/);
          response.setEncoding('utf8');
          response.on('data', onChunk);
          response.once('end', () => finish(new Error('SSE stream ended before replay verification')));
          response.once('aborted', () => finish(new Error('SSE stream aborted before replay verification')));
        } catch (error) {
          finish(error);
        }
      });
      request.once('error', finish);
    } catch (error) {
      finish(error);
    }
  });
}

export async function closePlaywright(resource, label) {
  if (!resource) return;
  let timer;
  try {
    await Promise.race([resource.close(), new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(label + ' shutdown timed out')), 15000);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

export function launchRoundBrowser() {
  return chromium.launch({
    executablePath: process.env.VSS_EDGE_PATH || 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    headless: true,
    timeout: 25000,
  });
}

export async function runRound({
  browser: providedBrowser,
  forceStop = false,
  releaseLocalData,
  check = detail => console.log('PASS ' + detail),
} = {}) {
  if (!executable) throw new Error('Set VSS_FIXTURE_EXE to the prebuilt Windows libtest executable');
  const tempRoot = await realpath(tmpdir());
  let releaseDashboard;
  if (releaseLocalData) {
    assert.ok(process.platform === 'win32' && /^VssCi[0-9a-f]{12}$/.test(userInfo().username),
      'project-scoped Release verification requires the disposable Windows CI user');
    assert.ok(tempRoot.toLowerCase() === join(releaseLocalData, 'Temp').toLowerCase(),
      'the fixture temp directory must be inside the disposable LocalAppData');
    const releaseShared = join(releaseLocalData, 'VisualStoryStudio');
    releaseDashboard = join(releaseShared, 'Dashboard');
    for (const path of [releaseLocalData, tempRoot, releaseShared, releaseDashboard]) {
      await requirePlainDirectory(path);
    }
    await assert.rejects(lstat(join(releaseDashboard, 'Development')), { code: 'ENOENT' });
  }
  const databaseRoot = await mkdtemp(join(tempRoot, 'vss-round-restart-'));
  const options = {
    root, executable, databaseRoot, reports: true,
    dist: resolve(process.env.VSS_DASHBOARD_FIXTURE_DIST || resolve(web, 'dist')),
  };
  let browser = providedBrowser;
  let context;
  let fixture;
  try {
    browser ??= await launchRoundBrowser();
    const browserVersion = browser.version();
    context = await browser.newContext();

    const freshStart = performance.now();
    fixture = await startFixture(releaseDashboard ? { ...options, port: releasePort, prepareRelease: true } : options);
    const freshFixtureMs = elapsedMs(freshStart);
    const firstPid = fixture.pid;
    const origin = new URL(fixture.ready.origin);
    assert.equal(origin.protocol, 'http:');
    assert.equal(origin.hostname, '127.0.0.1');
    const port = Number(origin.port);
    assert.ok(Number.isInteger(port) && port > 0 && port <= 65535);
    const first = await pair(context, fixture);
    for (const command of ['report-create', 'report-seal']) {
      await fixture.command(command, 'VSS_FIXTURE_REPORT_ACCEPTED');
    }
    const revisionStarted = performance.now();
    await fixture.command('report-revise', 'VSS_FIXTURE_REPORT_ACCEPTED');
    const queryStarted = performance.now();
    const before = await read(first, snapshotPath);
    const queryRoundTripMs = elapsedMs(queryStarted);
    assert.equal(before.project_id, projectId);
    assert.equal(before.environment, 'development');
    assert.ok(before.instance_id && before.data_generation && before.data.scope_binding, 'complete persisted identity');
    const cursor = before.data.initial_cursor;
    assert.equal(cursor, before.data.watermark);
    await expectCommitted(first.page, cursor);
    const revisionToCommittedCursorMs = elapsedMs(revisionStarted);
    const saved = await history(first);
    assert.equal(replayTask(before).status, 'ready');
    check('Edge committed the first process cursor with two sealed A–G revisions available');

    await first.page.close();
    const eventStarted = performance.now();
    await fixture.command('event', 'VSS_FIXTURE_EVENT_ACCEPTED');
    const eventRoundTripMs = elapsedMs(eventStarted);
    await fixture.command('observe-task', 'VSS_FIXTURE_EVENT_ACCEPTED');
    const independentlyObserved = await read(first, snapshotPath);
    const watermark = independentlyObserved.data.watermark;
    const missed = replayTask(independentlyObserved);
    assert.equal(missed.status, 'in_progress');
    assert.equal(BigInt(missed.last_event_sequence), BigInt(cursor) + 1n);
    assert.equal(BigInt(watermark), BigInt(missed.last_event_sequence) + 1n);
    assert.equal(BigInt(missed.row_version), BigInt(replayTask(before).row_version) + 1n);
    let firstSignal = null;
    if (forceStop) {
      firstSignal = await fixture.terminate();
      check('first native process was forcibly stopped after both disconnected events committed');
    } else {
      await fixture.close(true);
      check('first native process stopped with exit zero after committing both disconnected events');
    }
    fixture = undefined;

    const reopenStarted = performance.now();
    const releaseReadings = [];
    if (releaseDashboard) {
      await installSyntheticStore(databaseRoot, releaseDashboard);
      const binary = join(root, 'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe');
      for (let sample = 1; sample <= releaseSamples; sample++) {
        fixture = await startRelease({ root, dist: options.dist, executable: binary, projectId });
        assert.equal(fixture.ready.origin, origin.origin);
        for (const key of ['project_id', 'instance_id', 'environment', 'data_generation']) {
          assert.equal(fixture.ready[key], before[key], 'authenticated Release scope: ' + key);
        }
        assert.ok(Number.isFinite(fixture.startupMs) && fixture.startupMs > 0, 'valid Release readiness duration');
        releaseReadings.push(fixture.startupMs);
        if (sample < releaseSamples) {
          await fixture.close(true);
          fixture = undefined;
        }
      }
      check('twenty native Release processes reopened the populated project and reported authenticated readiness');
    } else {
      fixture = await startFixture({ ...options, reopen: true, port });
    }
    const reopenedFixtureMs = releaseDashboard ? fixture.startupMs : elapsedMs(reopenStarted);
    const secondPid = fixture.pid;
    assert.notEqual(secondPid, firstPid);
    assert.equal(fixture.ready.origin, origin.origin);
    const staleResponse = await get({ ...first, origin: fixture.ready.origin }, sessionPath);
    assert.equal(staleResponse.status, 401);
    await staleResponse.body?.cancel();
    const second = await pair(context, fixture);
    const after = await read(second, snapshotPath);
    for (const key of ['project_id', 'instance_id', 'environment', 'data_generation']) {
      assert.equal(after[key], before[key], key);
    }
    assert.ok(after.data.scope_binding === before.data.scope_binding, 'same persisted project binding');
    assert.equal(after.data.watermark, watermark);
    assert.deepEqual(tasks(after), tasks(independentlyObserved));
    assert.deepEqual(await history(second), saved);
    check('second process rejects the old bearer, then Edge reopens both unchanged revisions with a new pairing');
    check('native SSE replay started after the historical report check');
    const replayed = await replay(second, before, cursor, missed, watermark);
    check('Last-Event-ID replays both committed frames in order without duplicates');

    const reportTask = tasks(after).find(task => task.task_uuid === saved.detail.task_uuids[0]);
    assert.ok(reportTask && reportTask.status === 'ready', 'report task must retain its state');
    await closePlaywright(context, 'Edge context');
    context = undefined;
    await fixture.close(true);
    fixture = undefined;
    check('second native process stopped with exit zero');
    return {
      status: 'validation', synthetic: true, browser: browserVersion,
      shutdown: forceStop ? 'forced' : 'graceful',
      process_ids: [firstPid, secondPid], exit_codes: [forceStop ? null : 0, 0],
      first_exit_signal: firstSignal,
      loopback_origin: origin.origin,
      fixture_size: { tasks: before.data.tasks.length, sessions: before.data.sessions.length, evidence: before.data.evidence.length },
      elapsed_ms: {
        fresh_fixture: freshFixtureMs,
        reopened_fixture: reopenedFixtureMs,
        first_dashboard: first.dashboardMs,
        reopened_dashboard: second.dashboardMs,
        event_round_trip: eventRoundTripMs,
        revision_to_committed_cursor: revisionToCommittedCursorMs,
        snapshot_round_trip: queryRoundTripMs,
      },
      instance_id: after.instance_id, data_generation: after.data_generation, cursor, replayed,
      task: { task_id: reportTask.task_id, status: reportTask.status, row_version: reportTask.row_version },
      revisions: saved.revisions.map(({ report: { report_id, revision, cutoff_sequence, content_hash } }) =>
        ({ report_id, revision, cutoff_sequence, content_hash })),
      ...(releaseDashboard ? { release_project_startup: summarizeStartup(releaseReadings) } : {}),
    };
  } finally {
    try {
      if (providedBrowser) await closePlaywright(context, 'Edge context');
      else await closePlaywright(browser, 'Edge process');
    } finally {
      try {
        await fixture?.close();
      } finally {
        const cleanupRoot = await realpath(databaseRoot);
        assert.equal(cleanupRoot, databaseRoot);
        assert.equal(dirname(cleanupRoot), tempRoot);
        assert.ok(basename(cleanupRoot).startsWith('vss-round-restart-'));
        await rm(cleanupRoot, { recursive: true, force: true });
      }
    }
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const forceStop = args.length === 1 && args[0] === '--force-stop';
  const releaseLocalData = args.length === 2 && args[0] === '--release-project' ? resolve(args[1]) : undefined;
  if (args.length !== 0 && !forceStop && !releaseLocalData) {
    throw new Error('usage: restart-browser.mjs [--force-stop | --release-project <disposable LocalAppData>]');
  }
  try {
    console.log(JSON.stringify(await runRound({ forceStop, releaseLocalData })));
  } catch (error) {
    console.error('FAIL ' + (error instanceof Error ? error.message.split('\n')[0] : 'restart verification'));
    process.exitCode = 1;
  }
}
