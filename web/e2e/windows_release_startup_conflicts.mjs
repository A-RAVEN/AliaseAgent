import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const [releaseArg, reportName, mode] = process.argv.slice(2);
assert(releaseArg && /^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(reportName ?? '') &&
  ['port', 'lock', 'both', '--preflight'].includes(mode) && process.argv.length === 5,
  'node web/e2e/windows_release_startup_conflicts.mjs <release-directory> <report-name> <port|lock|both|--preflight>');
assert(process.platform === 'win32');
const release = fs.realpathSync(releaseArg);
const manifestPath = path.join(release, 'release-manifest.json');
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
const sha = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
assert.equal(manifest.architecture, 'win-x64');
assert.equal(manifest.transport, 'rust');
function component(key, expected) {
  assert.equal(manifest[key], expected);
  const file = path.join(release, expected);
  assert.equal(fs.realpathSync(file).toLowerCase(), file.toLowerCase());
  assert(manifest.files.some(entry => entry.path === expected && entry.sha256.toLowerCase() === sha(file)));
  return file;
}
const shell = component('shell', 'AliasAgent.Desktop.exe');
const host = component('host', 'core/aliasagent-core.exe');
const runtime = component('runtime', 'core/dartvm.exe');
const kernel = component('core', 'core/alias_agent_core.dill');
const capture = path.join(repo, 'scripts', 'capture_windows_release_window.ps1');
const system = process.env.SystemRoot;
const ps = path.join(system, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
const output = path.join(repo, 'build', '1d-transport-discovery', reportName);
assert(fs.existsSync(capture) && fs.existsSync(ps) && !fs.existsSync(output));
if (mode === '--preflight') {
  console.log('Published entry hashes and PID-bound capture helper verified.');
  process.exit(0);
}

function bound(listener, port = 0) {
  return new Promise((resolve, reject) => {
    listener.once('error', reject);
    listener.listen({ port, host: '127.0.0.1', exclusive: true }, () => resolve(listener.address().port));
  });
}
const close = listener => new Promise(resolve => listener.close(resolve));
async function unusedPort() {
  const listener = net.createServer();
  const port = await bound(listener);
  await close(listener);
  return port;
}
async function until(check, ms, message) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await check()) return;
    await delay(250);
  }
  throw new Error(message);
}
const running = child => child?.pid && child.exitCode === null && child.signalCode === null;
function owned(exe, args, cwd, env, options = {}) {
  const child = spawn(exe, args, { cwd, env, windowsHide: true, stdio: 'ignore', ...options });
  child.on('error', () => {});
  return child;
}
function runPS(args, cwd, env) {
  const result = spawnSync(ps, ['-NoProfile', '-NonInteractive', ...args],
    { cwd, env, windowsHide: true, encoding: 'utf8', timeout: 8000 });
  return result.status === 0;
}

async function checkPortFixture(port, marker) {
  return new Promise((resolve, reject) => {
    const client = net.connect(port, '127.0.0.1');
    client.setTimeout(3000, () => client.destroy(new Error('TCP fixture did not respond')));
    let bytes = '';
    client.on('data', chunk => { bytes += chunk.toString('ascii'); });
    client.once('error', reject);
    client.once('end', () => {
      if (bytes === marker) resolve();
      else reject(new Error('TCP fixture did not retain the port'));
    });
  });
}

async function runScenario(scenario) {
  const folder = path.join(output, scenario);
  const home = path.join(folder, 'synthetic-home');
  const data = path.join(home, '.aliasagent-dev');
  const temp = path.join(folder, 'temp');
  const cwd = path.join(folder, 'unrelated-cwd');
  for (const dir of [data, temp, cwd]) fs.mkdirSync(dir, { recursive: true });
  const env = { SystemRoot: system, WINDIR: system, ComSpec: path.join(system, 'System32', 'cmd.exe'),
    Path: path.join(system, 'System32'), TEMP: temp, TMP: temp,
    USERPROFILE: home, HOME: home, APPDATA: home, LOCALAPPDATA: home };
  const config = path.join(data, 'config.json');
  const lock = path.join(data, 'core.lock');
  const log = path.join(data, 'logs', 'desktop-shell.log');
  const lockHeld = path.join(folder, 'lock-held');
  const dialog = path.join(folder, 'error-dialog.png');
  const marker = 'isolated-port-probe';
  const fixture = scenario === 'port' ? net.createServer(socket => socket.end(marker)) : null;
  const port = fixture ? await bound(fixture) : await unusedPort();
  let lockProcess, desktop;
  try {
    fs.writeFileSync(config, '{"version":1,"core":{"health":{"vm_service":false}}}');
    if (scenario === 'lock') {
      const helper = `
$ErrorActionPreference='Stop'
$lock=[IO.File]::Open($env:QA_LOCK_PATH,'OpenOrCreate','ReadWrite','ReadWrite')
try {
  $lock.Lock(0,1)
  [IO.File]::WriteAllText($env:QA_LOCK_READY,'held')
  [void][Console]::ReadLine()
} finally { $lock.Dispose() }
`;
      lockProcess = owned(ps, ['-NoProfile', '-NonInteractive', '-EncodedCommand',
        Buffer.from(helper, 'utf16le').toString('base64')], cwd,
      { ...env, QA_LOCK_PATH: lock, QA_LOCK_READY: lockHeld }, { stdio: ['pipe', 'ignore', 'ignore'] });
      lockProcess.stdin.on('error', () => {});
      await until(() => running(lockProcess) && fs.existsSync(lockHeld), 8000, 'The test lock was not acquired');
    }
    // Daily uses the fixed desktop mutex even with a different USERPROFILE.
    desktop = owned(shell, ['--profile', 'dev', '--port', String(port)], cwd, env, { windowsHide: false });
    const logs = () => fs.existsSync(log) ? fs.readFileSync(log, 'utf8') : '';
    const failureText = scenario === 'port' ? '无法绑定端口 ' + port : '单实例锁已被占用';
    await until(() => logs().includes(failureText) && logs().includes('[shell] 启动失败'),
      20000, 'The shell did not report the expected conflict');
    const shellLog = logs();
    if (scenario === 'port') {
      assert(!shellLog.includes('[shell] 启动核心：'), 'Shell attempted to start a core despite the occupied port');
      await checkPortFixture(port, marker);
    } else {
      assert(running(lockProcess), 'The original lock holder did not survive');
      assert(shellLog.includes('[shell] 启动核心：') && shellLog.includes('worker exited before ready'),
        'The production worker never reached the contested lock');
      assert(!fs.existsSync(path.join(data, 'aliasagent.db')), 'The contender created a database before acquiring its lock');
      const rebind = net.createServer();
      assert.equal(await bound(rebind, port), port);
      await close(rebind);
    }
    assert(running(desktop), 'The owned shell did not retain its error dialog');
    await until(() => running(desktop) &&
      runPS(['-File', capture, '-WindowPid', String(desktop.pid), '-ShellPath', shell, '-Dest', dialog], cwd, env),
    10000, 'The owned error dialog could not be captured');
    assert.equal(fs.readFileSync(dialog).subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    fs.writeFileSync(path.join(folder, 'observation.json'), JSON.stringify({
      scenario, version: manifest.version, shellPid: desktop.pid, port, dialogSha256: sha(dialog),
      expectedConflictLogged: true, ownShellOnly: true, visualReview: 'pending',
      ...(fixture ? { foreignListenerRetained: true, contenderCoreNotStarted: true } :
        { productionWorkerDenied: true, lockHolderRetained: true, noDatabaseCreated: true, portReleased: true }),
    }, null, 2) + '\n');
  } finally {
    try {
      if (running(desktop)) {
        desktop.kill();
        await until(() => !running(desktop), 7000, 'The owned modal shell did not exit');
      }
    } finally {
      try {
        if (running(lockProcess)) {
          lockProcess.stdin.end();
          await until(() => !running(lockProcess), 7000, 'The owned file lock holder did not exit');
        }
      } finally {
        if (fixture) {
          assert(fixture.listening, 'The original TCP fixture did not survive the shell');
          await close(fixture);
        }
      }
    }
  }
  const rebind = net.createServer();
  assert.equal(await bound(rebind, port), port);
  await close(rebind);
  if (scenario === 'lock') {
    const checkLock = `
$ErrorActionPreference='Stop'
$file=[IO.File]::Open($env:QA_LOCK_PATH,'Open','ReadWrite','ReadWrite')
try { $file.Lock(0,1); $file.Unlock(0,1) } finally { $file.Dispose() }
`;
    assert(runPS(['-EncodedCommand', Buffer.from(checkLock, 'utf16le').toString('base64')], cwd,
      { ...env, QA_LOCK_PATH: lock }), 'The independent holder did not release the data lock');
  }
  fs.writeFileSync(path.join(folder, 'cleanup.json'), JSON.stringify({
    ownedShellClosed: true, portReleased: true, ...(scenario === 'lock' && { lockReleased: true }),
  }) + '\n');
}

fs.mkdirSync(output);
fs.writeFileSync(path.join(output, 'artifact.json'), JSON.stringify({
  version: manifest.version, manifestSha256: sha(manifestPath), shellSha256: sha(shell), hostSha256: sha(host),
  workerVmSha256: sha(runtime), productionKernelSha256: sha(kernel),
}, null, 2) + '\n');
for (const scenario of mode === 'both' ? ['port', 'lock'] : [mode]) await runScenario(scenario);
