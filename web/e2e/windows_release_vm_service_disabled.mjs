import assert from 'node:assert/strict';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { createHash, randomUUID } from 'node:crypto';
import { execFileSync, spawn } from 'node:child_process';
import { setTimeout as delay } from 'node:timers/promises';

assert.equal(process.platform, 'win32');
const [packageArg] = process.argv.slice(2);
assert(packageArg, 'node web/e2e/windows_release_vm_service_disabled.mjs <release-directory>');
const release = fs.realpathSync.native(packageArg);
const manifestPath = path.join(release, 'release-manifest.json');
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
assert.equal(manifest.transport, 'rust');
const sha = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const manifestHash = sha(manifestPath);
const same = (a, b) => path.normalize(a).toLowerCase() === path.normalize(b).toLowerCase();
function packaged(key) {
  const component = manifest[key];
  assert.equal(typeof component, 'string');
  const file = fs.realpathSync.native(path.resolve(release, component));
  assert(file.toLowerCase().startsWith(release.toLowerCase() + path.sep));
  if (key !== 'webRoot') {
    const entry = manifest.files.find(row => row.path === component);
    assert(entry && sha(file) === entry.sha256.toLowerCase(), `Manifest digest mismatch for ${key}`);
  }
  return file;
}
const [host, vm, kernel, cli, webRoot] = ['host', 'runtime', 'core', 'cli', 'webRoot'].map(packaged);

const root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-vm-disabled-')));
const data = path.join(root, 'data');
const home = path.join(root, 'home');
const cwd = path.join(root, 'unrelated-cwd');
for (const dir of [home, cwd, data]) fs.mkdirSync(dir);
const config = path.join(data, 'config.json');
const lock = path.join(data, 'core.lock');
const vmUri = path.join(data, 'core.vmuri');
const heartbeat = path.join(data, 'core.heartbeat');
fs.writeFileSync(config, JSON.stringify({version: 1, core: {health: {vm_service: false}}}));
fs.writeFileSync(vmUri, 'synthetic stale file');
const launchId = randomUUID();
const system = process.env.SystemRoot;
assert(system);
const sys32 = path.join(system, 'System32');
const env = {
  SystemRoot: system, WINDIR: system, ComSpec: path.join(sys32, 'cmd.exe'), Path: sys32,
  TEMP: root, TMP: root, USERPROFILE: home, APPDATA: home, LOCALAPPDATA: home,
  ALIASAGENT_PROGRAM_ROOT: release, ALIASAGENT_DATA_ROOT: data,
  ALIASAGENT_PROFILE: 'test', ALIASAGENT_LAUNCH_ID: launchId,
};
const shell = path.join(sys32, 'WindowsPowerShell/v1.0/powershell.exe');
const psQuote = value => "'" + value.replaceAll("'", "''") + "'";
function power(code) {
  const command = "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; " + code;
  return execFileSync(shell, ['-NoProfile', '-EncodedCommand', Buffer.from(command, 'utf16le').toString('base64')],
    {cwd, env, encoding: 'utf8', windowsHide: true, timeout: 10000}).trim();
}
const processRows = ids => JSON.parse(power(
  `ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Process | Where-Object ProcessId -in @(${ids.join(',')}) | Select-Object ProcessId,ParentProcessId,ExecutablePath)`));
function listeningRows(ids, port) {
  return JSON.parse(power(
    `ConvertTo-Json -Compress -InputObject @(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $_.OwningProcess -in @(${ids.join(',')}) -or $_.LocalPort -eq ${port} } | Select-Object LocalAddress,LocalPort,OwningProcess)`));
}
function lockAvailable() {
  if (!fs.existsSync(lock)) return true;
  return power(`$f=[IO.File]::Open(${psQuote(lock)},'Open','ReadWrite','ReadWrite'); try { try { $f.Lock(0,1); $f.Unlock(0,1); 'free' } catch [IO.IOException] { 'held' } } finally { $f.Dispose() }`) === 'free';
}

const reserve = net.createServer();
const port = await new Promise((resolve, reject) => {
  reserve.once('error', reject);
  reserve.listen(0, '127.0.0.1', () => {
    const assigned = reserve.address().port;
    reserve.close(error => error ? reject(error) : resolve(assigned));
  });
});
assert(Number.isInteger(port) && port > 0);
const start = Date.now();
const child = spawn(host, [
  '--worker', vm, `--worker-arg=${kernel}`, '--profile', 'test',
  '--port', String(port), '--config', config, '--lock', lock, '--web-root', webRoot,
], { cwd, env, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
let stdout = '';
let stderr = '';
let spawnError;
child.on('error', error => { spawnError = error; });
child.stdout.on('data', bytes => { stdout += bytes; });
child.stderr.on('data', bytes => { stderr += bytes; });
const exited = () => child.exitCode !== null || child.signalCode !== null;
const cliCall = method => JSON.parse(execFileSync(
  cli, ['--profile', 'test', '--port', String(port), 'call', method, '--empty'],
  { cwd, env, windowsHide: true, encoding: 'utf8', timeout: 10000 },
));
async function until(condition, description) {
  const deadline = Date.now() + 30000;
  do {
    if (condition()) return;
    await delay(150);
  } while (Date.now() < deadline);
  assert.fail(description);
}
try {
  const workerReady = `[rust-core] worker ready; preparing HTTP at 127.0.0.1:${port}`;
  await until(() => (stdout.includes(`URL:       http://127.0.0.1:${port}`) &&
    stderr.includes(workerReady)) || exited() || spawnError,
    'Packaged Rust host did not report readiness');
  if (spawnError) throw spawnError;
  assert(!exited(), `Host exited before ready (${child.exitCode})`);
  const ping = cliCall('core.ping');
  assert.equal(ping.ok, true);
  assert.equal(ping.profile, 'test');
  assert.equal(ping.launchId, launchId);
  assert(same(ping.dataRoot, data));
  assert(!fs.existsSync(vmUri), 'Disabled VM service left a stale URI file');
  const {pid: workerPid} = JSON.parse(fs.readFileSync(heartbeat, 'utf8'));
  assert(Number.isSafeInteger(workerPid) && workerPid > 0 && workerPid !== child.pid);
  const ids = [child.pid, workerPid];
  const rows = processRows(ids);
  assert.equal(rows.length, 2);
  assert(same(rows.find(row => row.ProcessId === child.pid).ExecutablePath, host));
  const worker = rows.find(row => row.ProcessId === workerPid);
  assert.equal(worker.ParentProcessId, child.pid);
  assert(same(worker.ExecutablePath, vm));
  assert.deepEqual(listeningRows(ids, port), [
    {LocalAddress: '127.0.0.1', LocalPort: port, OwningProcess: child.pid},
  ], 'Unexpected listening endpoint in the host/worker');
  assert(!lockAvailable(), 'Worker must hold the isolated data lock');
  assert(!fs.existsSync(vmUri), 'Disabled VM service unexpectedly wrote a URI file');
  assert.equal(cliCall('core.shutdown').ok, true);
  await until(exited, 'Rust host did not exit after CLI shutdown');
  assert.equal(child.exitCode, 0);
  assert.deepEqual(processRows(ids), []);
  assert.deepEqual(listeningRows(ids, port), []);
  assert.equal(fs.existsSync(vmUri), false);
  assert.equal(fs.existsSync(heartbeat), false);
  assert(lockAvailable(), 'Data lock did not release');
  const result = {
    profile: 'test', vmService: false, manifestSha256: manifestHash,
    hostSha256: sha(host), runtimeSha256: sha(vm), kernelSha256: sha(kernel),
    readyAndIdentityVerified: true, isolatedRoot: root, port,
    workerOwnedNoListener: true, staleVmUriRemoved: true, healthFilesClean: true,
    processesAndListenerReleased: true, lockReleased: true, elapsedMs: Date.now() - start,
  };
  fs.writeFileSync(path.join(root, 'vm-service-disabled.json'), JSON.stringify(result, null, 2));
  console.log(JSON.stringify(result));
} finally {
  if (child.pid && !exited()) {
    const own = processRows([child.pid]).some(row => row.ProcessId === child.pid && same(row.ExecutablePath, host));
    if (own) {
      execFileSync(path.join(sys32, 'taskkill.exe'), ['/PID', String(child.pid), '/T', '/F'],
        { cwd, env, windowsHide: true, stdio: 'ignore', timeout: 10000 });
      await until(exited, 'Owned Rust process remained after failure cleanup');
    }
  }
}
