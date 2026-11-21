import { spawnSync } from 'node:child_process';
import { arch, cpus, release, totalmem } from 'node:os';
import { join } from 'node:path';

const sampleCount = Number(process.argv[2] ?? '20');
if (process.argv.length > 3 || !Number.isSafeInteger(sampleCount) || sampleCount < 1) {
  throw new Error('usage: node dashboard/web/e2e/profile-round.mjs [sample-count]');
}

const script = join(import.meta.dirname, 'restart-browser.mjs');
const metrics = [
  'fresh_fixture', 'reopened_fixture', 'first_dashboard', 'reopened_dashboard',
  'event_round_trip', 'revision_to_committed_cursor', 'snapshot_round_trip',
];
const samples = Object.fromEntries(metrics.map(metric => [metric, []]));
let browser;
let fixtureSize;
let failures = 0;
for (let i = 0; i < sampleCount; i++) {
  const run = spawnSync(process.execPath, [script], {
    encoding: 'utf8', windowsHide: true, timeout: 120000, maxBuffer: 256 * 1024,
  });
  try {
    if (run.status !== 0) throw new Error('native browser round did not complete');
    const resultLine = run.stdout.split(/\r?\n/).findLast(line => line.startsWith('{'));
    const result = JSON.parse(resultLine);
    if (result.status !== 'validation' || result.shutdown !== 'graceful' || result.synthetic !== true ||
        !metrics.every(metric => Number.isFinite(result.elapsed_ms?.[metric]) && result.elapsed_ms[metric] >= 0)) {
      throw new Error('missing synthetic timing receipt');
    }
    if (browser && (result.browser !== browser || JSON.stringify(result.fixture_size) !== JSON.stringify(fixtureSize))) {
      throw new Error('browser or fixture volume changed');
    }
    browser = result.browser;
    fixtureSize = result.fixture_size;
    for (const metric of metrics) samples[metric].push(result.elapsed_ms[metric]);
    console.log('PASS sample ' + (i + 1));
  } catch (error) {
    failures++;
    console.error('FAIL sample ' + (i + 1) + ' ' + error.message);
    const failureLine = run.stderr?.split(/\r?\n/).find(line => line.startsWith('FAIL '));
    if (failureLine) console.error(failureLine);
  }
}

function summarize(values) {
  if (!values.length) return null;
  const sorted = values.toSorted((a, b) => a - b);
  const percentile = p => sorted[Math.ceil(p * sorted.length) - 1];
  return { p50: percentile(0.5), p95: percentile(0.95), p99: percentile(0.99), max: sorted.at(-1) };
}

console.log(JSON.stringify({
  platform: process.platform, os_release: release(), arch: arch(), node: process.version,
  cpu: cpus()[0]?.model, logical_cpus: cpus().length, memory_bytes: totalmem(), browser, fixture_size: fixtureSize,
  attempted: sampleCount, completed: sampleCount - failures, errors: failures, error_rate: failures / sampleCount,
  elapsed_ms: Object.fromEntries(metrics.map(metric => [metric, summarize(samples[metric])])),
}));
process.exitCode = failures ? 1 : 0;
