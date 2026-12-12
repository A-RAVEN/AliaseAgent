import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import path from 'node:path';
import net from 'node:net';
import { createHash } from 'node:crypto';
import { REPO_ROOT, waitFor } from './real_core.mjs';
import { exitDesktop } from './desktop_exit.mjs';

// The debug build must be compiled with --features mobile-fixture. Published shells always use their packaged worker.
export async function startShellPairedFixture({ shell, releaseCli, scratch, host, worker,
  prepareConfig, port }) {
  const available = await new Promise(resolve => {
    const socket = net.createServer();
    socket.once('error', () => resolve(false));
    socket.listen({ host: '127.0.0.1', port, exclusive: true }, () => socket.close(() => resolve(true)));
  });
  assert(available, 'The fixture shell port is already claimed');
  const expected = path.join(REPO_ROOT, 'rust/core-host/target/debug/aliasagent-core.exe');
  assert.equal(path.relative(expected, host), '', 'Source shell expects a debug Rust host');
  assert.equal(path.relative(host, worker), '', 'Source host and worker must be the same test build');
  const outer = path.join(scratch, 'shell-test');
  const configDir = path.join(outer, 'aliasagent-test-release-liveness');
  const home = path.join(scratch, 'isolated-home');
  fs.mkdirSync(home);
  fs.mkdirSync(configDir, { recursive: true });
  const config = path.join(configDir, 'config.json');
  fs.writeFileSync(path.join(configDir, '.aliasagent-test-rust-root'), 'aliasagent-shell-rust-test-root-v1\n');
  prepareConfig(config);
  const cleanEnv = {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
      !/key|token|secret|credential|password|codex_home|^git_config_|^aliasagent_|^(?:all|https?|no)_proxy$/i.test(key))),
    USERPROFILE: home, HOME: home, APPDATA: home, LOCALAPPDATA: home,
  };
  const child = spawn(shell, ['--repo-root', REPO_ROOT, '--profile', 'test', '--data-root', outer, '--port', String(port), '--exit-stdin'], {
    windowsHide: false,
    stdio: ['pipe', 'ignore', 'ignore'],
    cwd: scratch,
    env: {
      ...cleanEnv,
      ALIASAGENT_TEST_RUST_ROOT: configDir,
    },
  });
  let spawnFailed = false;
  child.on('error', () => { spawnFailed = true; });
  const exited = () => child.exitCode !== null || child.signalCode !== null;
  const url = `http://127.0.0.1:${port}`;
  const wsUrl = `ws://127.0.0.1:${port}/ws`;
  const cliChildren = new Set();
  async function cli(args, params, timeout = 12000) {
    const invocation = spawn(releaseCli, [
      '--profile', 'test', '--port', String(port), '--config', config, ...args,
    ], {
      cwd: scratch, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'],
      env: { ...cleanEnv, ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: configDir },
    });
    cliChildren.add(invocation);
    const chunks = [];
    invocation.stdout.on('data', chunk => chunks.push(chunk));
    invocation.stdin.on('error', () => {});
    invocation.stdin.end(params === undefined ? undefined : JSON.stringify(params));
    const timer = setTimeout(() => invocation.kill(), timeout);
    try {
      const [code] = await once(invocation, 'close');
      assert.equal(code, 0, `Packaged CLI failed: ${args[0]} ${args[1]}`);
      return JSON.parse(Buffer.concat(chunks).toString('utf8'));
    } catch {
      throw new Error(`Packaged CLI failed: ${args[0]} ${args[1]}`);
    } finally {
      clearTimeout(timer);
      cliChildren.delete(invocation);
    }
  }
  const call = (method, params, timeout) => cli(['call', method], params, timeout);
  const processes = () => JSON.parse(execFileSync('powershell.exe', ['-NoProfile', '-Command',
    '[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,ExecutablePath | ConvertTo-Json -Compress'],
  { encoding: 'utf8', windowsHide: true, timeout: 5000 }));
  const owner = () => {
    const stats = execFileSync('netstat.exe', ['-ano', '-p', 'tcp'], {
      encoding: 'utf8', windowsHide: true, timeout: 5000,
    });
    return stats.split(/\r?\n/).map(line => line.trim().split(/\s+/))
      .filter(([protocol, local, foreign]) => protocol === 'TCP' && local === `127.0.0.1:${port}` && foreign?.endsWith(':0'))
      .map(row => Number(row.at(-1)));
  };
  const same = (left, right) => left && path.normalize(left).toLowerCase() === path.normalize(right).toLowerCase();
  let owned;
  const startup = { checkpoint: 'shell-spawn', shellPid: child.pid ?? null, port, configDir };
  const findOwned = () => {
    const rows = processes();
    const hostRow = rows.find(row => row.ParentProcessId === child.pid && same(row.ExecutablePath, host));
    const workerRow = rows.find(row => row.ParentProcessId === hostRow?.ProcessId && same(row.ExecutablePath, worker));
    const hostPid = hostRow?.ProcessId;
    const workerPid = workerRow?.ProcessId;
    Object.assign(startup, { hostPid: hostPid ?? null, workerPid: workerPid ?? null });
    if (!hostPid || !workerPid) return;
    const listening = owner().join(',') === String(hostPid);
    startup.listenerOwned = listening;
    return listening ? { hostPid, workerPid } : undefined;
  };
  async function stop() {
    for (const invocation of cliChildren) {
      if (invocation.exitCode === null && invocation.signalCode === null && invocation.pid) invocation.kill();
    }
    try {
      if (owned && !exited() && owner().join(',') === String(owned.hostPid)) await exitDesktop(child);
    } finally {
      if (child.pid && !exited()) {
        try {
          if (owned) await waitFor(() => owner().length === 0 && !processes().some(row =>
            [owned.hostPid, owned.workerPid].includes(row.ProcessId)), 'shell fixture listener and workers released', 15000);
        } finally {
          child.kill();
          await waitFor(exited, 'owned fixture shell exited', 5000);
        }
      }
      if (owned) assert(owner().length === 0 && !processes().some(row =>
        [owned.hostPid, owned.workerPid].includes(row.ProcessId)), 'Fixture worker or port remains after shell exit');
    }
  }
  try {
    await waitFor(async () => {
      assert(!exited(), 'Fixture shell exited before ready');
      startup.checkpoint = 'identify-shell-host-worker';
      owned = findOwned();
      if (!owned) return false;
      startup.checkpoint = 'packaged-cli-business-ping';
      try {
        // Use the CLI budget here, keeping the host readiness deadline separate.
        return (await call('core.ping')).profile === 'test';
      } catch {
        return false;
      }
    }, 'shell-owned fixture ready', 30000);
  } catch (error) {
    const shellLog = path.join(configDir, 'logs', 'desktop-shell.log');
    const exitCode = child.exitCode;
    const cleanupConfirmed = await stop().then(() => true, () => false);
    const result = { ...startup, exitCode, cleanupConfirmed,
      category: spawnFailed ? 'shell-spawn-failed' : error.name,
      shellLogPath: shellLog, shellLogExisted: fs.existsSync(shellLog) };
    if (result.shellLogExisted) {
      try {
        const content = fs.readFileSync(shellLog, 'utf8');
        result.bindLogged = content.includes('[rust-core] loopback bound');
        result.workerReadyLogged = content.includes('[rust-core] worker ready');
      } catch { result.shellLogReadable = false; }
    }
    const dir = path.join(REPO_ROOT, 'build', '1d-transport-discovery');
    fs.mkdirSync(dir, { recursive: true });
    const report = path.join(dir, `shell-ready-failure-${path.basename(scratch)}.json`);
    fs.writeFileSync(report, JSON.stringify(result, null, 2));
    throw new Error(`shell-owned fixture ready failed (${result.checkpoint}, ${result.category}); ${report}`);
  }
  const sha256 = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
  console.log(JSON.stringify({
    source: 'source-shell + isolated TLS fixture worker', shellPid: child.pid, ...owned, port,
    shellSha256: sha256(shell), hostSha256: sha256(host), workerSha256: sha256(worker),
    cliSha256: sha256(releaseCli),
  }));
  return { configDir, url, wsUrl, stop, cli, call, child: { pid: owned.hostPid } };
}
