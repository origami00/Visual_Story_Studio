import { arch, cpus, release, totalmem } from 'node:os';
import { closePlaywright, launchRoundBrowser, runRound } from './restart-browser.mjs';

const sampleCount = Number(process.argv[2] ?? '20');
if (process.argv.length > 3 || !Number.isSafeInteger(sampleCount) || sampleCount < 1) {
  throw new Error('usage: node dashboard/web/e2e/profile-round.mjs [sample-count]');
}

const metrics = [
  'fresh_fixture', 'reopened_fixture', 'first_dashboard', 'reopened_dashboard',
  'event_round_trip', 'revision_to_committed_cursor', 'snapshot_round_trip',
];
const samples = Object.fromEntries(metrics.map(metric => [metric, []]));
const browser = await launchRoundBrowser();
const browserVersion = browser.version();
let fixtureSize;
let failures = 0;
try {
  for (let i = 0; i < sampleCount; i++) {
    let stage = 'open fresh synthetic project';
    try {
      const result = await runRound({ browser, check: detail => { stage = detail; } });
      if (browser.contexts().length !== 0) throw new Error('a profile sample left a browser context open');
      if (result.status !== 'validation' || result.shutdown !== 'graceful' || result.synthetic !== true ||
          !metrics.every(metric => Number.isFinite(result.elapsed_ms?.[metric]) && result.elapsed_ms[metric] >= 0)) {
        throw new Error('missing synthetic timing receipt');
      }
      if (fixtureSize && JSON.stringify(result.fixture_size) !== JSON.stringify(fixtureSize)) {
        throw new Error('fixture volume changed');
      }
      fixtureSize = result.fixture_size;
      for (const metric of metrics) samples[metric].push(result.elapsed_ms[metric]);
      console.log('PASS sample ' + (i + 1));
    } catch (error) {
      failures++;
      console.error('FAIL sample ' + (i + 1) + ' after ' + stage + ': ' +
        (error instanceof Error ? error.message.split('\n')[0] : 'native browser round error'));
    }
  }
} finally {
  await closePlaywright(browser, 'Edge profile process');
}

function summarize(values) {
  if (!values.length) return null;
  const sorted = values.toSorted((a, b) => a - b);
  const percentile = p => sorted[Math.ceil(p * sorted.length) - 1];
  return { p50: percentile(0.5), p95: percentile(0.95), p99: percentile(0.99), max: sorted.at(-1) };
}

console.log(JSON.stringify({
  platform: process.platform, os_release: release(), arch: arch(), node: process.version,
  cpu: cpus()[0]?.model, logical_cpus: cpus().length, memory_bytes: totalmem(), browser: browserVersion, fixture_size: fixtureSize, browser_process_reused: true,
  attempted: sampleCount, completed: sampleCount - failures, errors: failures, error_rate: failures / sampleCount,
  elapsed_ms: Object.fromEntries(metrics.map(metric => [metric, summarize(samples[metric])])),
}));
process.exitCode = failures ? 1 : 0;
