import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { Agent, request } from 'node:http';
import { arch, cpus, release, totalmem } from 'node:os';
import { resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

import { startLoadFixture } from './fixture.mjs';
import { expectCommitted, launchRoundBrowser, pair } from './restart-browser.mjs';

const steadyRate = 20;
const burstRate = 200;
const requestDeadline = 45_000;
// Allow every scheduled request to reach the socket layer even during a full deadline window.
const socketCapacity = burstRate * (requestDeadline / 1000 + 1);
const originPath = '/api/v1/sessions/';
const project = '10000000-0000-4000-8000-000000000001';
const session = 'a2000000-0000-4000-8000-000000000001';
const round = ms => Math.round(ms * 10) / 10;
const eventId = n => 'ee100000-0000-4000-8000-' + String(n).padStart(12, '0');

function rateSummary(values, target) {
  if (!values.length) return null;
  const sorted = values.toSorted((a, b) => a - b);
  const at = p => round(sorted[Math.ceil(p * sorted.length) - 1]);
  return {
    samples: sorted.length, p50_ms: at(0.50), p95_ms: at(0.95), p99_ms: at(0.99),
    max_ms: round(sorted.at(-1)), target_ms: target,
    over_target: sorted.filter(ms => ms > target).length,
  };
}

async function until(when, signal) {
  let remaining = when - performance.now();
  while (remaining > 0) {
    await delay(Math.ceil(remaining), undefined, { signal });
    remaining = when - performance.now();
  }
}

async function nextWriter(fixture) {
  const grant = await fixture.command('writer', 'VSS_LOAD_WRITER ', JSON.parse);
  assert.ok(/^[0-9a-f]{64}$/.test(grant.bearer) && /^[0-9a-f]{64}$/.test(grant.csrf),
    'native load fixture must issue a scoped writer grant');
  return grant;
}

function postEvent(url, agent, grant, n, scheduled) {
  const id = eventId(n);
  const started = performance.now();
  const body = JSON.stringify({
    schema_version: 1, event_id: id, kind: 'agent.started',
    occurred_at: new Date().toISOString(), payload: {},
  });
  return new Promise(resolveResult => {
    let completed = false;
    let flushedAt;
    const complete = result => {
      if (completed) return;
      completed = true;
      clearTimeout(deadline);
      resolveResult({
        id, started, flushedAt, offerLag: Math.max(0, started - scheduled),
        ...result,
      });
    };
    const req = request(url, {
      agent, method: 'POST',
      headers: {
        Authorization: 'Bearer ' + grant.bearer,
        'X-VSS-CSRF-Token': grant.csrf,
        'Idempotency-Key': 'load-' + n,
        Origin: url.origin,
        'Content-Type': 'application/json',
        'Content-Length': Buffer.byteLength(body),
      },
    }, res => {
      let raw = '';
      res.setEncoding('utf8');
      res.on('data', chunk => {
        raw += chunk;
        if (raw.length > 65_536) res.destroy(new Error('receipt exceeds the expected bound'));
      });
      res.on('error', () => complete({ error: 'response stream' }));
      res.on('end', () => {
        if (res.statusCode !== 201) {
          complete({ error: 'HTTP ' + res.statusCode });
          return;
        }
        try {
          const { data } = JSON.parse(raw);
          const sequence = Number(data.sequence_number);
          const elapsedUs = Number(res.headers['x-vss-qa-processing-us']);
          const queueWaitUs = Number(res.headers['x-vss-qa-queue-wait-us']);
          const writerWaitUs = Number(res.headers['x-vss-qa-writer-wait-us']);
          const transactionUs = Number(res.headers['x-vss-qa-transaction-us']);
          const batchSize = Number(res.headers['x-vss-qa-batch-size']);
          const commitRequestedMs = Number(res.headers['x-vss-qa-commit-requested-ms']);
          const commitConfirmedMs = Number(res.headers['x-vss-qa-commit-confirmed-ms']);
          assert.ok(data.event_id === id && data.replayed === false && Number.isSafeInteger(sequence) &&
            [elapsedUs, queueWaitUs, writerWaitUs, transactionUs].every(value =>
              Number.isSafeInteger(value) && value >= 0) &&
            queueWaitUs + writerWaitUs + transactionUs <= elapsedUs &&
            Number.isSafeInteger(batchSize) && batchSize >= 1 && batchSize <= 32 &&
            Number.isSafeInteger(commitRequestedMs) && commitRequestedMs > 0 &&
            Number.isSafeInteger(commitConfirmedMs) && commitConfirmedMs >= commitRequestedMs);
          complete({
            sequence, commitRequestedMs, commitConfirmedMs, batchSize, processingMs: elapsedUs / 1000,
            queueWaitMs: queueWaitUs / 1000, writerWaitMs: writerWaitUs / 1000,
            transactionMs: transactionUs / 1000,
          });
        } catch {
          complete({ error: 'invalid commit receipt' });
        }
      });
    });
    const deadline = setTimeout(() => {
      complete({ error: 'request deadline' });
      req.destroy();
    }, requestDeadline);
    req.once('finish', () => { flushedAt = performance.now(); });
    req.on('error', () => complete({ error: 'transport' }));
    req.end(body);
  });
}

async function openViewer(browser, fixture) {
  const context = await browser.newContext();
  try {
    await context.addInitScript(() => {
      const commits = [];
      performance.setResourceTimingBufferSize(8192);
      Object.defineProperty(window, 'vssLoadCursorReceipts', { value: commits });
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function(record, key) {
        const result = put.apply(this, arguments);
        if (this.name === 'projection' && key === 'current' &&
          this.transaction.db.name.startsWith('vss-round-') && /^[0-9]+$/.test(record?.cursor)) {
          const cursor = Number(record.cursor);
          this.transaction.addEventListener('complete', () => commits.push([cursor, Date.now()]), { once: true });
        }
        return result;
      };
    });
    const viewer = await pair(context, fixture);
    await viewer.page.locator('[data-testid="connection"][data-live="true"]').waitFor();
    const { page } = viewer;
    page.setDefaultTimeout(requestDeadline);
    return { page, context };
  } catch (error) {
    await context.close();
    throw error;
  }
}

async function collectViewerEvidence(viewer, state) {
  const readings = await viewer.page.evaluate(() => {
    const overviewUrl = location.origin + '/api/v1/project/overview?snapshot=full';
    const overviews = performance.getEntriesByName(overviewUrl, 'resource')
      .filter(entry => entry.requestStart > 0 && entry.responseStart >= entry.requestStart)
      .map(entry => ({
        requestedAt: performance.timeOrigin + entry.requestStart,
        headerWait: entry.responseStart - entry.requestStart,
        total: entry.responseEnd - entry.requestStart,
        server: Object.fromEntries(entry.serverTiming.map(item => [item.name, item.duration])),
      }));
    return { cursors: window.vssLoadCursorReceipts, overviews };
  });
  assert.ok(readings.cursors.length &&
    readings.cursors.every(([n, ms]) => Number.isSafeInteger(n) && Number.isSafeInteger(ms)),
    'Edge must record transactions committing project cursors');
  state.cursorSets.push(readings.cursors);
  state.overviewTimings.push(...readings.overviews);
}

async function rotateAt(offsets, started, signal, browser, fixture, state) {
  for (const seconds of offsets) {
    await until(started + seconds * 1000, signal);
    const rotation = { scheduled_s: seconds };
    state.rotations.push(rotation);
    try {
      state.grant = await nextWriter(fixture);
      rotation.writer_ms = round(performance.now() - started);
    } catch {
      rotation.writer_error = true;
    }
    try {
      const previous = state.viewer;
      const next = await openViewer(browser, fixture);
      state.viewer = next;
      rotation.viewer_ms = round(performance.now() - started);
      try {
        await collectViewerEvidence(previous, state);
      } finally {
        await previous.context.close();
      }
    } catch {
      rotation.viewer_error = true;
    }
  }
}

async function offer(phase, firstEvent, url, agent, state, pending) {
  const count = phase.rate * phase.seconds;
  const spacing = 1000 / phase.rate;
  const results = new Array(count);
  for (let index = 0; index < count; index++) {
    const when = phase.start + index * spacing;
    await until(when);
    const number = firstEvent + index;
    const operation = postEvent(url, agent, state.grant, number, when)
      .then(receipt => { results[index] = receipt; })
      .finally(() => pending.delete(operation));
    pending.add(operation);
    state.peakPending = Math.max(state.peakPending, pending.size);
  }
  return results;
}

function sseMilestones(sets, base) {
  // Each Edge context first persists a snapshot as part of pairing.
  const live = sets.flatMap(rows => rows.slice(1)).sort((a, b) => a[1] - b[1]);
  const checkpoints = [];
  for (const entry of live) {
    if (entry[0] > (checkpoints.at(-1)?.[0] ?? base)) checkpoints.push(entry);
  }
  return checkpoints;
}

function timeAtSequence(checkpoints, sequence) {
  let start = 0;
  let end = checkpoints.length;
  while (start < end) {
    const middle = (start + end) >>> 1;
    if (checkpoints[middle][0] < sequence) start = middle + 1;
    else end = middle;
  }
  return checkpoints[start]?.[1];
}

function cursorDelayBounds(commitRequested, commitConfirmed, persisted) {
  if (persisted < commitRequested) return null;
  // SQLite can make the commit visible before the writer receives confirmation.
  // Each wall-clock observation has one millisecond of timestamp granularity.
  return {
    lower: Math.max(0, persisted - commitConfirmed - 1),
    upper: persisted - commitRequested + 1,
  };
}

function phaseReceipt(phase, receipts, checkpoints, overviewTimings) {
  const accepted = receipts.filter(x => x.sequence !== undefined);
  const lowerDelays = [], upperDelays = [];
  let cursorBeforeCommitRequest = 0, confirmationAfterCursor = 0;
  for (const receipt of accepted) {
    const persisted = timeAtSequence(checkpoints, receipt.sequence);
    if (persisted === undefined) continue;
    const bounds = cursorDelayBounds(receipt.commitRequestedMs, receipt.commitConfirmedMs, persisted);
    if (!bounds) {
      cursorBeforeCommitRequest++;
      continue;
    }
    lowerDelays.push(bounds.lower);
    upperDelays.push(bounds.upper);
    if (persisted < receipt.commitConfirmedMs) confirmationAfterCursor++;
  }
  const failures = {};
  for (const receipt of receipts) {
    if (receipt.error) failures[receipt.error] = (failures[receipt.error] ?? 0) + 1;
  }
  const inWindow = time => time >= phase.start && time < phase.start + phase.seconds * 1000;
  const traffic = Array(phase.seconds).fill(0);
  const overviews = overviewTimings.filter(item => inWindow(item.requestedAt - performance.timeOrigin));
  const serverTimings = name => rateSummary(overviews.flatMap(item => item.server[name] ?? []), 500);
  const eventsByBatchSize = {};
  for (const { batchSize } of accepted) {
    eventsByBatchSize[batchSize] = (eventsByBatchSize[batchSize] ?? 0) + 1;
  }
  for (const receipt of receipts) {
    if (inWindow(receipt.flushedAt)) {
      traffic[Math.floor((receipt.flushedAt - phase.start) / 1000)]++;
    }
  }
  return {
    phase: phase.name, intended_events_per_second: phase.rate, duration_seconds: phase.seconds,
    intended_events: phase.rate * phase.seconds,
    started_in_window: receipts.filter(x => inWindow(x.started)).length,
    sent_in_window: traffic.reduce((total, count) => total + count, 0),
    sent_after_window: receipts.filter(x => x.flushedAt >= phase.start + phase.seconds * 1000).length,
    attempts_without_transport_flush: receipts.filter(x => x.flushedAt === undefined).length,
    send_rate_per_second: {
      min: Math.min(...traffic), max: Math.max(...traffic),
      exact_target_seconds: traffic.filter(count => count === phase.rate).length,
    },
    requests: receipts.filter(x => x.started !== undefined).length,
    accepted: accepted.length, errors: failures,
    offer_delay_ms: rateSummary(receipts.flatMap(x => x.offerLag ?? []), 1000 / phase.rate),
    processing_body_to_sqlite_commit_ms: rateSummary(accepted.map(x => x.processingMs), 500),
    writer_queue_wait_ms: rateSummary(accepted.map(x => x.queueWaitMs), 500),
    writer_store_lock_wait_ms: rateSummary(accepted.map(x => x.writerWaitMs), 500),
    batch_to_sqlite_commit_ms: rateSummary(accepted.map(x => x.transactionMs), 500),
    accepted_events_by_batch_size: eventsByBatchSize,
    sqlite_commit_to_edge_cursor_lower_bound_ms: rateSummary(lowerDelays, 1000),
    sqlite_commit_to_edge_cursor_upper_bound_ms: rateSummary(upperDelays, 1000),
    overview_requests: {
      browser_headers_ms: rateSummary(overviews.map(item => item.headerWait), 500),
      browser_response_ms: rateSummary(overviews.map(item => item.total), 500),
      reader_wait_ms: serverTimings('vss_lock'),
      database_ms: serverTimings('vss_db'),
      project_read_ms: serverTimings('vss_project'),
      task_read_ms: serverTimings('vss_tasks'),
      github_views_ms: serverTimings('vss_github'),
      encoding_ms: serverTimings('vss_json'),
    },
    missing_sse_timing: accepted.length - upperDelays.length - cursorBeforeCommitRequest,
    cursor_before_commit_request: cursorBeforeCommitRequest,
    commit_confirmation_after_cursor: confirmationAfterCursor,
  };
}

function eventIdDigest(ids) {
  const hash = createHash('sha256');
  for (const id of ids.toSorted()) hash.update(id + '\n');
  return hash.digest('hex');
}

async function run(smoke) {
  assert.equal(process.platform, 'win32');
  const root = resolve(import.meta.dirname, '../../..');
  const fixture = await startLoadFixture({
    root, executable: process.env.VSS_FIXTURE_EXE, smoke,
    dist: resolve(process.env.VSS_DASHBOARD_FIXTURE_DIST ?? resolve(root, 'dashboard/web/dist')),
  });
  let browser;
  const agent = new Agent({ keepAlive: true, maxSockets: socketCapacity, maxFreeSockets: 16 });
  const signal = new AbortController();
  const state = { rotations: [], cursorSets: [], overviewTimings: [], peakPending: 0 };
  let rotation;
  try {
    const configured = new URL(fixture.ready.origin);
    assert.ok(configured.protocol === 'http:' && configured.hostname === '127.0.0.1' &&
      /^[0-9]+$/.test(configured.port) && !configured.username && !configured.password,
    'load targets the native fixture loopback listener');
    assert.equal(fixture.ready.project_id, project);
    assert.equal(fixture.ready.session_id, session);
    assert.deepEqual(fixture.ready.readers, { overview: true, sse: true },
      'the native fixture must open both read-only connections');
    const history = smoke ? 1000 : 1_000_000;
    assert.deepEqual(fixture.ready.dataset, {
      projects: 1, agents: 30, open_sessions: 10, agent_sessions: 10, worktree_records: 20,
      tasks: smoke ? 100 : 10_000, historical_events: history,
    });
    console.log('Prepared the synthetic load fixture with ' + history + ' historical events.');
    browser = await launchRoundBrowser();
    state.viewer = await openViewer(browser, fixture);
    await expectCommitted(state.viewer.page, String(history), requestDeadline);
    if (smoke) {
      assert.deepEqual(cursorDelayBounds(100, 125, 112), { lower: 0, upper: 13 });
      assert.deepEqual(cursorDelayBounds(100, 125, 135), { lower: 9, upper: 36 });
      assert.equal(cursorDelayBounds(100, 125, 99), null);
      // The writer has not started. The real projection cannot have advanced.
      await assert.rejects(expectCommitted(state.viewer.page, String(history + 1), 300),
        /Expected committed cursor/);
    }
    state.grant = await nextWriter(fixture);

    const started = performance.now() + 100;
    const url = new URL(originPath + session + '/events', configured);
    const steady = { name: 'steady', rate: steadyRate, seconds: smoke ? 5 : 600, start: started };
    const burst = { name: 'burst', rate: burstRate, seconds: smoke ? 1 : 60, start: started + steady.seconds * 1000 };
    rotation = rotateAt(smoke ? [2] : [240, 480], started, signal.signal, browser, fixture, state);
    const pending = new Set();
    const steadyCount = steady.rate * steady.seconds;
    const counts = [
      [steady, await offer(steady, 1, url, agent, state, pending)],
      [burst, await offer(burst, steadyCount + 1, url, agent, state, pending)],
    ];
    await Promise.all(pending);
    await rotation;
    const audit = await fixture.command('audit', 'VSS_LOAD_AUDIT ', JSON.parse);
    let finalCursor = false;
    let tailCheckpoint = false;
    let finalCursorError;
    try {
      const viewerPage = state.viewer.page;
      await expectCommitted(viewerPage, String(audit.last_sequence), requestDeadline);
      finalCursor = true;
      await viewerPage.waitForFunction(expected => window.vssLoadCursorReceipts.at(-1)?.[0] === expected,
        audit.last_sequence, { polling: 50, timeout: requestDeadline });
      tailCheckpoint = true;
    } catch (error) {
      finalCursorError = error instanceof Error ? error.message.split('\n')[0] : 'cursor verification';
    }
    await collectViewerEvidence(state.viewer, state);

    const all = counts.flatMap(x => x[1]);
    const accepted = all.filter(x => x.sequence !== undefined);
    const sorted = accepted.map(x => x.sequence).toSorted((a, b) => a - b);
    const acknowledgedIdsMatchStore = audit.count === accepted.length &&
      audit.sorted_event_id_sha256 === eventIdDigest(accepted.map(receipt => receipt.id));
    const integrity = sorted.every((value, index) => value === history + index + 1) &&
      audit.expected_scope && audit.contiguous && audit.count === all.length && acknowledgedIdsMatchStore &&
      audit.sorted_event_id_sha256 === eventIdDigest(all.map(receipt => receipt.id)) &&
      audit.last_sequence === history + accepted.length;
    const checkpoints = sseMilestones(state.cursorSets, history);
    const phases = counts.map(([phase, receipts]) => phaseReceipt(phase, receipts, checkpoints, state.overviewTimings));
    const functional = integrity && finalCursor && tailCheckpoint &&
      state.rotations.every(item => !item.writer_error && !item.viewer_error);
    const sentAllInWindow = phases.every(phase => phase.sent_in_window === phase.intended_events);
    const timedAllCursors = phases.every(phase =>
      phase.missing_sse_timing === 0 && phase.cursor_before_commit_request === 0);
    console.log(JSON.stringify({
      profile: 'ddp09-native-http-and-edge-load', smoke, synthetic: true,
      platform: process.platform, arch: arch(), os_release: release(), node: process.version,
      cpu: cpus()[0]?.model, logical_cpus: cpus().length, memory_bytes: totalmem(), edge: browser.version(),
      dataset: fixture.ready.dataset, read_connections: fixture.ready.readers,
      sqlite: fixture.ready.sqlite, database_bytes_before_load: fixture.ready.database_bytes,
      seed_ms: round(fixture.ready.seed_ms), workload_event: 'agent.started', peak_pending: state.peakPending,
      rotations: state.rotations, audit, integrity, final_cursor_verified: finalCursor,
      final_cursor_transaction_recorded: tailCheckpoint, final_cursor_error: finalCursorError, functional,
      attempted_all_scheduled: phases.every(phase => phase.requests === phase.intended_events),
      sent_all_in_scheduled_windows: sentAllInWindow, timed_all_cursors: timedAllCursors,
      acknowledged_ids_match_store: acknowledgedIdsMatchStore, socket_capacity: socketCapacity,
      phases,
    }));
    // The one-second smoke burst reports timer jitter. The full run also
    // requires every request to be flushed inside its original load window.
    if (!functional || !timedAllCursors || (!smoke && !sentAllInWindow)) process.exitCode = 1;
  } finally {
    signal.abort();
    try {
      if (rotation) await rotation.catch(error => {
        if (error.name !== 'AbortError') throw error;
      });
    } finally {
      agent.destroy();
      try { await browser?.close(); } finally { await fixture.close(true); }
    }
  }
}

try {
  const args = process.argv.slice(2);
  assert.ok(args.length === 0 || (args.length === 1 && args[0] === '--smoke'));
  await run(args[0] === '--smoke');
} catch (error) {
  console.error('FAIL ' + (error instanceof Error ? error.message.split('\n')[0] : 'scale load controller'));
  process.exitCode = 1;
}
