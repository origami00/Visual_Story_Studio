import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';

// Never forward child output: readiness and approval lines can contain bindings.
export async function startFixture({ root, dist, executable, empty = false, reports = false, databaseRoot = '', reopen = false, port = 0 }) {
  const args = ['runtime::tests::browser_fixture', '--ignored', '--exact', '--nocapture'];
  const child = spawn(executable || 'cargo', executable ? args : ['test', '--manifest-path', 'dashboard/service/Cargo.toml', '--lib', ...args.slice(0, 1), '--', ...args.slice(1)], {
    cwd: root, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'],
    env: {
      ...process.env,
      VSS_DASHBOARD_FIXTURE_DIST: dist,
      VSS_DASHBOARD_FIXTURE_EMPTY: empty ? '1' : '0',
      VSS_DASHBOARD_FIXTURE_REPORTS: reports ? '1' : '0',
      VSS_DASHBOARD_FIXTURE_ROOT: databaseRoot,
      VSS_DASHBOARD_FIXTURE_REOPEN: reopen ? '1' : '0',
      VSS_DASHBOARD_FIXTURE_PORT: String(port),
    },
  });
  const lines = createInterface({ input: child.stdout });
  const pending = new Set();
  let readiness;
  let exited = false;
  let exitCode;
  let exitSignal;
  const closed = new Promise(resolve => child.once('close', resolve));
  child.stderr.resume();
  child.stdin.on('error', () => fail());
  const wait = (prefix, timeout = 60000) => new Promise((resolve, reject) => {
    if (exited) return reject(new Error('fixture exited before checkpoint'));
    if (prefix === 'VSS_FIXTURE_READY ' && readiness) return resolve(readiness);
    const item = { prefix, resolve, reject };
    item.timer = setTimeout(() => { pending.delete(item); reject(new Error(`fixture timeout: ${prefix.trim()}`)); }, timeout);
    pending.add(item);
  });
  lines.on('line', line => {
    const index = line.indexOf('VSS_');
    if (index < 0) return;
    line = line.slice(index);
    if (line.startsWith('VSS_FIXTURE_READY ')) readiness = JSON.parse(line.slice(18));
    for (const item of pending) if (line.startsWith(item.prefix)) {
      clearTimeout(item.timer); pending.delete(item); item.resolve(item.prefix === 'VSS_FIXTURE_READY ' ? readiness : true);
    }
  });
  const fail = () => { for (const item of pending) { clearTimeout(item.timer); item.reject(new Error('fixture exited before checkpoint')); } pending.clear(); };
  child.on('error', () => { exited = true; fail(); });
  child.on('exit', (code, signal) => {
    exited = true;
    exitCode = code;
    exitSignal = signal;
    fail();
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
    const ready = await wait('VSS_FIXTURE_READY ', 120000);
    return {
      pid: child.pid,
      ready,
      async command(command, receipt) {
        const result = wait(receipt);
        if (!exited) child.stdin.write(command + '\n');
        return result;
      },
      close,
      async terminate() {
        if (!executable || exited || !child.kill('SIGKILL')) {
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
