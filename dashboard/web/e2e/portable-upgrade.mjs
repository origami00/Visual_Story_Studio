import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { lstat, mkdtemp, readFile, realpath, rename } from 'node:fs/promises';
import { tmpdir, userInfo } from 'node:os';
import { dirname, join, resolve } from 'node:path';

import { startFixture, startRelease } from './fixture.mjs';
import {
  closePlaywright, expectCommitted, get, history, launchRoundBrowser, pair,
  projectId, read, replay, requirePlainDirectory, sessionPath, snapshotPath,
} from './restart-browser.mjs';

const origin = 'http://127.0.0.1:4310';
const scopeKeys = ['instance_id', 'data_generation', 'environment', 'project_id'];

async function movePackage(deployment, from, to) {
  const source = join(deployment, from);
  const target = join(deployment, to);
  assert.equal(dirname(source), deployment);
  assert.equal(dirname(target), deployment);
  await requirePlainDirectory(deployment);
  await requirePlainDirectory(source);
  await assert.rejects(lstat(target), { code: 'ENOENT' });
  await rename(source, target);
  await requirePlainDirectory(target);
}

async function captureSeed(root, temp, localData, dist, browser) {
  const databaseRoot = await mkdtemp(join(temp, 'vss-round-restart-'));
  const fixture = await startFixture({
    root, dist, executable: process.env.VSS_FIXTURE_EXE, databaseRoot,
    reports: true, port: 4310, prepareRelease: true,
  });
  let context;
  let saved;
  try {
    assert.equal(fixture.ready.origin, origin);
    context = await browser.newContext();
    const viewer = await pair(context, fixture);
    for (const command of ['report-create', 'report-seal', 'report-revise']) {
      await fixture.command(command, 'VSS_FIXTURE_REPORT_ACCEPTED');
    }
    const before = await read(viewer, snapshotPath);
    const cursor = before.data.initial_cursor;
    await expectCommitted(viewer.page, cursor);
    await assert.rejects(expectCommitted(viewer.page, (BigInt(cursor) + 1n).toString(), 300),
      /Expected committed cursor/);
    const reports = await history(viewer);
    await viewer.page.close();
    await fixture.command('event', 'VSS_FIXTURE_EVENT_ACCEPTED');
    await fixture.command('observe-task', 'VSS_FIXTURE_EVENT_ACCEPTED');
    const committed = await read(viewer, snapshotPath);
    const observedTask = committed.data.tasks.find(task => task.task_id === 'DDP-03');
    assert.equal(observedTask?.status, 'in_progress');
    assert.equal(BigInt(committed.data.watermark), BigInt(cursor) + 2n);
    saved = { before, cursor, committed, observedTask, reports, stale: viewer };
  } finally {
    try { await closePlaywright(context, 'seed Edge context'); } finally { await fixture.close(true); }
  }

  // Preserve the whole directory initialized by the native runtime and its protected ACLs.
  const source = join(databaseRoot, 'VisualStoryStudio');
  const target = join(localData, 'VisualStoryStudio');
  for (const path of [localData, databaseRoot, source, join(source, 'Dashboard')]) {
    await requirePlainDirectory(path);
  }
  await assert.rejects(lstat(target), { code: 'ENOENT' });
  await rename(source, target);
  await requirePlainDirectory(join(target, 'Dashboard'));
  return saved;
}

async function verifyAssets(service, dist) {
  const hashes = {};
  for (const asset of ['assets/app.js', 'assets/app.css']) {
    const fileHash = createHash('sha256').update(await readFile(join(dist, asset))).digest('hex');
    const response = await fetch(new URL(asset, service.ready.origin));
    assert.equal(response.status, 200, asset);
    const servedHash = createHash('sha256').update(Buffer.from(await response.arrayBuffer())).digest('hex');
    assert.equal(servedHash, fileHash, asset + ' served bytes');
    hashes[asset] = fileHash;
  }
  return hashes;
}

async function verifyPackage(browser, active, saved, phase) {
  const executable = join(active, 'vss-dashboard.exe');
  const executableSha256 = createHash('sha256').update(await readFile(executable)).digest('hex');
  const dist = join(active, 'dist');
  const service = await startRelease({ root: active, executable, dist, projectId });
  let context;
  try {
    assert.equal(service.ready.origin, origin);
    const assets = await verifyAssets(service, dist);
    for (const key of scopeKeys) assert.equal(service.ready[key], saved.before[key], key);
    const oldBearer = await get(saved.stale, sessionPath);
    assert.equal(oldBearer.status, 401);
    await oldBearer.body?.cancel();
    context = await browser.newContext();
    const viewer = await pair(context, service);
    const snapshot = await read(viewer, snapshotPath);
    for (const key of scopeKeys) assert.equal(snapshot[key], saved.before[key], key);
    assert.equal(snapshot.data.scope_binding, saved.before.data.scope_binding);
    assert.equal(snapshot.data.watermark, saved.committed.data.watermark);
    assert.deepEqual(snapshot.data.tasks, saved.committed.data.tasks);
    assert.deepEqual(await history(viewer), saved.reports);
    const replayed = await replay(viewer, saved.before, saved.cursor, saved.observedTask, snapshot.data.watermark);
    await expectCommitted(viewer.page, snapshot.data.watermark);
    saved.stale = viewer;
    return {
      phase, executable_sha256: executableSha256, asset_sha256: assets,
      startup_ms: service.startupMs, edge_cursor: snapshot.data.watermark, replayed,
    };
  } finally {
    try { await closePlaywright(context, 'package Edge context'); } finally { await service.close(true); }
  }
}

async function run() {
  assert.ok(process.platform === 'win32' && /^VssCi[0-9a-f]{12}$/.test(userInfo().username),
    'the portable package test requires its disposable Windows user');
  assert.equal(process.argv.length, 4);
  const localData = await realpath(resolve(process.argv[2]));
  const deployment = await realpath(resolve(process.argv[3]));
  const temp = await realpath(tmpdir());
  assert.equal(temp.toLowerCase(), join(localData, 'Temp').toLowerCase());
  assert.equal(dirname(deployment).toLowerCase(), temp.toLowerCase());
  assert.match(deployment.split(/[\\/]/).at(-1), /^vss-ddp09-upgrade-[0-9a-f]{32}$/);
  await requirePlainDirectory(deployment);
  const root = resolve(import.meta.dirname, '../../..');
  const dist = join(deployment, 'before', 'dist');
  const browser = await launchRoundBrowser();
  try {
    const saved = await captureSeed(root, temp, localData, dist, browser);
    const active = join(deployment, 'active');
    await movePackage(deployment, 'before', 'active');
    const before = await verifyPackage(browser, active, saved, 'before');
    await movePackage(deployment, 'active', 'before');
    await movePackage(deployment, 'candidate', 'active');
    const upgraded = await verifyPackage(browser, active, saved, 'upgraded');
    await movePackage(deployment, 'active', 'candidate');
    await movePackage(deployment, 'before', 'active');
    const rolledBack = await verifyPackage(browser, active, saved, 'rolled_back');
    assert.notEqual(upgraded.executable_sha256, before.executable_sha256);
    assert.equal(rolledBack.executable_sha256, before.executable_sha256);
    assert.deepEqual(rolledBack.asset_sha256, before.asset_sha256);
    assert.notEqual(upgraded.asset_sha256['assets/app.js'], before.asset_sha256['assets/app.js']);

    console.log(JSON.stringify({
      profile: 'ddp09-portable-release-upgrade-and-rollback', synthetic: true,
      standard_user: true, edge: browser.version(), phases: [before, upgraded, rolledBack],
      instance_id: saved.before.instance_id, data_generation: saved.before.data_generation,
      previous_cursor: saved.cursor, committed_watermark: saved.committed.data.watermark,
      report_revisions: saved.reports.revisions.map(({ report }) => ({
        revision: report.revision, content_hash: report.content_hash, cutoff: report.cutoff_sequence,
      })),
    }));
  } finally {
    await closePlaywright(browser, 'Edge process');
  }
}

try {
  await run();
} catch (error) {
  console.error('FAIL ' + (error instanceof Error ? error.message.split('\n')[0] : 'portable upgrade'));
  process.exitCode = 1;
}
