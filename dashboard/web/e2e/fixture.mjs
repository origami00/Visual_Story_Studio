import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { createInterface } from 'node:readline';

// Never forward child output: readiness and approval lines can contain bindings.
export async function startFixture({ root, dist, executable, empty = false, reports = false, databaseRoot = '', reopen = false, port = 0, prepareRelease = false }) {
  const args = ['runtime::tests::browser_fixture', '--ignored', '--exact', '--nocapture'];
  return startProcess({
    root, executable: executable || 'cargo', native: Boolean(executable),
    args: executable ? args : ['test', '--manifest-path', 'dashboard/service/Cargo.toml', '--lib', ...args.slice(0, 1), '--', ...args.slice(1)],
    readyPrefix: 'VSS_FIXTURE_READY ', readyTimeout: 120000,
    env: {
      ...process.env,
      VSS_DASHBOARD_FIXTURE_DIST: dist,
      VSS_DASHBOARD_FIXTURE_EMPTY: empty ? '1' : '0',
      VSS_DASHBOARD_FIXTURE_REPORTS: reports ? '1' : '0',
      VSS_DASHBOARD_FIXTURE_ROOT: databaseRoot,
      VSS_DASHBOARD_FIXTURE_REOPEN: reopen ? '1' : '0',
      VSS_DASHBOARD_FIXTURE_PORT: String(port),
      VSS_DASHBOARD_FIXTURE_PREPARE_RELEASE: prepareRelease ? '1' : '0',
    },
  });
}

export async function startLoadFixture({ root, dist, executable, smoke }) {
  if (!executable) throw new Error('A built Windows test executable is required');
  return startProcess({
    root, executable, native: true,
    args: ['runtime::tests::scale::load::serve_load_fixture', '--ignored', '--exact', '--nocapture'],
    readyPrefix: 'VSS_LOAD_READY ', readyTimeout: 300000,
    env: {
      ...process.env,
      VSS_DASHBOARD_FIXTURE_DIST: dist,
      VSS_DDP09_SCALE_SMOKE: smoke ? '1' : '0',
    },
  });
}

export async function startRelease({ root, dist, executable, projectId }) {
  return startProcess({
    root, executable, native: true, args: ['development', projectId, '--browser-resources', dist],
    readyPrefix: '{', readyTimeout: 15000, bootstrap: true,
  });
}

async function startProcess({ root, executable, native, args, env, readyPrefix, readyTimeout, bootstrap = false }) {
  const startedAt = performance.now();
  const child = spawn(executable, args, {
    cwd: root, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'], env,
  });
  const lines = createInterface({ input: child.stdout });
  const pending = new Set();
  let readiness;
  let startupMs;
  let exited = false;
  let exitCode;
  let exitSignal;
  const closed = new Promise(resolve => child.once('close', resolve));
  let releaseStderr = '';
  child.stderr.on('data', chunk => {
    if (bootstrap && releaseStderr.length < 1024) {
      releaseStderr += chunk.toString('utf8').slice(0, 1024 - releaseStderr.length);
    }
  });
  const fail = (error = new Error('fixture exited before checkpoint')) => {
    for (const item of pending) { clearTimeout(item.timer); item.reject(error); }
    pending.clear();
  };
  child.stdin.on('error', () => { if (!bootstrap) fail(); });
  child.once('close', () => {
    if (bootstrap) {
      const labels = [
        'dashboard path is outside its Windows trust boundary',
        'dashboard database lifecycle check failed',
        'dashboard startup I/O failed',
        'asset path rejected',
        'the dashboard listen port is in use',
        'the configured project is absent or invalid',
        'dashboard authenticated readiness check failed',
      ];
      const reason = labels.find(label => releaseStderr.includes(label)) ?? ('exit ' + exitCode);
      fail(new Error('native Release exited before checkpoint (' + reason + ')'));
    }
  });
  const wait = (prefix, timeout = 60000, decode = () => true) => new Promise((resolve, reject) => {
    if (exited) return reject(new Error('fixture exited before checkpoint'));
    if (prefix === readyPrefix && readiness) return resolve(readiness);
    const item = { prefix, resolve, reject, decode };
    item.timer = setTimeout(() => { pending.delete(item); reject(new Error(`fixture timeout: ${prefix.trim()}`)); }, timeout);
    pending.add(item);
  });
  lines.on('line', line => {
    if (!(bootstrap && line.startsWith(readyPrefix))) {
      const index = line.indexOf('VSS_');
      if (index < 0) return;
      line = line.slice(index);
    }
    if (line.startsWith(readyPrefix)) {
      startupMs = Math.round((performance.now() - startedAt) * 10) / 10;
      try {
        readiness = JSON.parse(bootstrap ? line : line.slice(readyPrefix.length));
      } catch {
        fail(new Error('fixture readiness was not valid JSON'));
        return;
      }
    }
    for (const item of pending) if (line.startsWith(item.prefix)) {
      clearTimeout(item.timer);
      pending.delete(item);
      try {
        item.resolve(item.prefix === readyPrefix ? readiness : item.decode(line.slice(item.prefix.length)));
      } catch {
        item.reject(new Error('invalid fixture checkpoint: ' + item.prefix.trim()));
      }
    }
  });
  child.on('error', () => { exited = true; fail(); });
  child.on('exit', (code, signal) => {
    exited = true;
    exitCode = code;
    exitSignal = signal;
    if (!bootstrap) fail();
  });
  async function waitForClose() {
    let timer;
    try {
      await Promise.race([closed, new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error('fixture shutdown timed out')), 5000);
      })]);
    } finally { clearTimeout(timer); }
  }
  async function close(expectSuccess = false) {
    try {
      if (!exited) child.stdin.end('stop\n');
      await waitForClose();
    } catch (error) {
      child.kill();
      await waitForClose();
      if (expectSuccess) throw error;
    } finally { lines.close(); }
    if (expectSuccess && exitCode !== 0) throw new Error('fixture did not exit cleanly with status zero');
  }
  try {
    const readyResult = wait(readyPrefix, readyTimeout);
    if (bootstrap && !exited) child.stdin.write(randomBytes(32).toString('hex') + '\n');
    const ready = await readyResult;
    return {
      pid: child.pid,
      ready,
      startupMs,
      async command(command, receipt, decode) {
        const result = wait(receipt, 60000, decode);
        if (!exited) child.stdin.write(command + '\n');
        return result;
      },
      close,
      async terminate() {
        if (!native || exited || !child.kill('SIGKILL')) {
          throw new Error('fixture could not be forcibly stopped');
        }
        try {
          await waitForClose();
        } finally {
          lines.close();
        }
        if (exitCode !== null || exitSignal !== 'SIGKILL') {
          throw new Error('fixture did not confirm forced termination');
        }
        return exitSignal;
      },
    };
  } catch (error) { await close(); throw error; }
}
