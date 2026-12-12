import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { createHash, randomUUID, X509Certificate } from 'node:crypto';
import dgram from 'node:dgram';
import fs from 'node:fs';
import https from 'node:https';
import net from 'node:net';
import path from 'node:path';
import tls from 'node:tls';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const [releaseArg, reportName, workerArg, mode] = process.argv.slice(2);
assert(releaseArg && /^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(reportName ?? '') && workerArg &&
  (mode === undefined || mode === '--preflight') && process.argv.length <= 6,
  'node web/e2e/android_paired_acceptance.mjs <release-directory> <report-name> <test-worker.dill> [--preflight]');
const fixture = path.join(repo, 'build', 'cli-gui-proof-b7566878');
const output = path.join(repo, 'build', '1d-transport-discovery', reportName);
const avdRoot = path.join(repo, 'build', 'mobile-transport-avd-546fa393');
const emulator = path.join(repo, 'build', 'rust-android-emulator-37.3.10', 'emulator', 'emulator.exe');
const adb = path.join(process.env.LOCALAPPDATA, 'Android', 'Sdk', 'platform-tools', 'adb.exe');
const ps = path.join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
const root = path.join(process.env.TEMP, 'aliasagent-advanced-preview-n6Bk4l', 'data');
const tlsDir = path.join(process.env.TEMP, 'aliasagent-mobile-test-tls-a9aefdc3f4cb4bc1b0e3e536c0173d1d');
const domain = 'aliasagent-fixture.cpolar.cn';
const avd = 'rustmobile';
const packageName = 'com.aliasagent.mobile.acceptance';
const serial = 'emulator-5558';
const consolePort = 5558;
const corePort = 55224;
const tlsPort = 19466;
const proxyPort = 19445;
const localPorts = [consolePort, consolePort + 1, corePort, tlsPort, proxyPort];
const launchId = randomUUID();
const config = path.join(root, 'config.json');
const portMarker = path.join(root, 'mobile-fixture-port');
const samePath = (left, right) => path.normalize(left).toLowerCase() === path.normalize(right).toLowerCase();
const ownedEnv = {
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
    !/key|token|secret|credential|password|codex_home|^git_config_|^aliasagent_/i.test(key))),
  ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: root, ALIASAGENT_LAUNCH_ID: launchId,
  ANDROID_AVD_HOME: avdRoot,
};

const release = fs.realpathSync(releaseArg);
const manifest = JSON.parse(fs.readFileSync(path.join(release, 'release-manifest.json'), 'utf8'));
const sha = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
function releaseFile(key, expected) {
  assert.equal(manifest[key], expected);
  const file = path.join(release, expected);
  assert(samePath(fs.realpathSync(file), file));
  assert(manifest.files.some(item => item.path === expected && item.sha256.toLowerCase() === sha(file)),
    'Packaged component does not match its manifest: ' + key);
  return file;
}
assert.equal(manifest.transport, 'rust');
const hostFile = releaseFile('host', 'core/aliasagent-core.exe');
const vmFile = releaseFile('runtime', 'core/dartvm.exe');
const cli = releaseFile('cli', 'aliasagent.exe');
const worker = fs.realpathSync(workerArg);
assert(worker.startsWith(path.join(repo, 'build') + path.sep) && worker.endsWith('.dill') &&
  !samePath(worker, path.join(release, manifest.core)), 'Use a separately compiled test-only worker under build');
const avdData = path.join(avdRoot, avd + '.avd');
const avdIni = path.join(avdRoot, avd + '.ini');
for (const file of [emulator, adb, config, avdData, avdIni, path.join(fixture, 'workspace-web/index.html'),
  path.join(avdRoot, 'fixture_dns.py'), path.join(avdRoot, 'fixture-connect.cjs'), path.join(root, 'aliasagent.db'),
  path.join(root, 'mobile-access')]) {
  assert(samePath(fs.realpathSync(file), file), 'A required fixture path was redirected');
}
const avdLocations = fs.readFileSync(avdIni, 'utf8').split(/\r?\n/).filter(line => line.startsWith('path='));
assert(avdLocations.length === 1 && samePath(avdLocations[0].slice(5), avdData), 'Unexpected AVD data path');
const ca = fs.readFileSync(path.join(tlsDir, 'ca.crt'));
const cert = fs.readFileSync(path.join(tlsDir, 'fixture.crt'));
const authority = new X509Certificate(ca);
const leaf = new X509Certificate(cert);
assert(ca.equals(fs.readFileSync(path.join(root, 'mobile-fixture-ca.pem'))) && authority.ca &&
  leaf.subjectAltName === 'DNS:' + domain && leaf.verify(authority.publicKey) &&
  [authority, leaf].every(item => Date.parse(item.validFrom) <= Date.now() && Date.now() < Date.parse(item.validTo)),
  'Original fixture CA, exact server SAN or validity does not match');
assert(!fs.existsSync(output), 'Choose a new report name');
if (mode === '--preflight') {
  console.log('Original fixture paths, public TLS chain and packaged component hashes match.');
  process.exit(0);
}

function check(exe, args, input) {
  const result = spawnSync(exe, args, { env: ownedEnv, cwd: repo, windowsHide: true,
    input, encoding: 'utf8', timeout: 12000, maxBuffer: 1024 * 1024 });
  if (result.status !== 0) throw new Error('Fixture command failed: ' + path.basename(exe));
  return result.stdout.trim();
}
const adbCommand = (...args) => check(adb, ['-H', '127.0.0.1', '-P', '5037', '-s', serial, ...args]);
function call(...args) {
  return JSON.parse(check(cli, ['--profile', 'test', '--port', String(corePort), '--config', config, ...args]));
}
function spawnOwned(exe, args, options = {}) {
  const child = spawn(exe, args, { env: ownedEnv, cwd: repo, windowsHide: true, stdio: 'ignore', ...options });
  child.on('error', () => {});
  return child;
}
const running = child => child?.pid && child.exitCode === null && child.signalCode === null;
async function until(checkCondition, timeoutMs, description) {
  const end = Date.now() + timeoutMs;
  console.log('Checking:', description);
  while (Date.now() < end) {
    if (await Promise.resolve().then(checkCondition).catch(() => false)) return;
    await delay(500);
  }
  throw new Error(description);
}
function connected(port) {
  return new Promise(resolve => {
    const socket = net.connect(port, '127.0.0.1');
    socket.setTimeout(500, () => socket.destroy());
    socket.once('connect', () => { resolve(true); socket.destroy(); });
    socket.once('error', () => resolve(false));
    socket.once('close', () => resolve(false));
  });
}
function canBind(port) {
  return new Promise(resolve => {
    const socket = net.createServer();
    socket.once('error', () => resolve(false));
    socket.listen({ port, host: '127.0.0.1', exclusive: true }, () => socket.close(() => resolve(true)));
  });
}
function checkDnsFree() {
  return new Promise((resolve, reject) => {
    const socket = dgram.createSocket('udp4');
    socket.once('error', () => { socket.close(); reject(new Error('Fixture DNS address is already in use')); });
    socket.bind({ port: 53, address: '127.0.0.2', exclusive: true }, () => socket.close(resolve));
  });
}

// The product does its own nonce verification. The relay accepts only the
// original TLS SNI and the newly published loopback port of this test run.
const started = Date.now();
const sockets = new Set();
let mobileUpgrade = false;
function firstLine(stream, observe) {
  const bytes = [];
  function consume(chunk) {
    for (const byte of chunk) {
      if (byte === 10 || bytes.length === 160) {
        stream.off('data', consume);
        if (byte === 10) observe(Buffer.from(bytes).toString('ascii').trimEnd());
        return;
      }
      bytes.push(byte);
    }
  }
  stream.on('data', consume);
}
function secureRelay(client) {
  if (client.servername !== domain) { client.destroy(); return; }
  let port;
  try {
    if (fs.statSync(portMarker).mtimeMs < started) { client.destroy(); return; }
    port = Number(fs.readFileSync(portMarker, 'utf8').trim());
  } catch { client.destroy(); return; }
  if (!Number.isInteger(port) || port < 1024 || port > 65535 || localPorts.includes(port)) {
    client.destroy();
    return;
  }
  const upstream = net.connect(port, '127.0.0.1');
  for (const [socket, other] of [[client, upstream], [upstream, client]]) {
    sockets.add(socket);
    socket.once('error', () => other.destroy());
    socket.once('close', () => { sockets.delete(socket); other.destroy(); });
  }
  let upgradeRequest = false;
  firstLine(client, line => { upgradeRequest = /^GET \/ws(?:\?\S*)? HTTP\/1\.1$/.test(line); });
  firstLine(upstream, line => {
    if (upgradeRequest && /^HTTP\/1\.1 101(?: |$)/.test(line)) mobileUpgrade = true;
  });
  client.pipe(upstream).pipe(client);
}

function trustProbe() {
  return new Promise(resolve => {
    const request = https.get({ hostname: '127.0.0.1', port: tlsPort, servername: domain, path: '/',
      headers: { Host: domain }, ca, timeout: 3000 }, response => {
      response.resume();
      resolve(response.statusCode === 303);
    });
    request.once('timeout', () => request.destroy());
    request.once('error', () => resolve(false));
  });
}

function processRow(pid) {
  assert(Number.isInteger(pid) && pid > 0);
  const result = check(ps, ['-NoProfile', '-NonInteractive', '-Command',
    `$p=Get-CimInstance Win32_Process -Filter 'ProcessId=${pid}'; if ($p) { $p | Select-Object ExecutablePath,ParentProcessId,CreationDate | ConvertTo-Json -Compress }`]);
  return result ? JSON.parse(result) : null;
}
function consoleOwner() {
  const output = check(path.join(process.env.SystemRoot, 'System32', 'netstat.exe'), ['-ano', '-p', 'TCP']);
  const row = output.split(/\r?\n/).find(line =>
    new RegExp(`^\\s*TCP\\s+127\\.0\\.0\\.1:${consolePort}\\s+0\\.0\\.0\\.0:0\\s+\\S+\\s+\\d+\\s*$`).test(line));
  return row ? Number(row.trim().split(/\s+/).at(-1)) : null;
}
function ownsEmulator(launcher) {
  const owner = consoleOwner();
  if (owner === launcher.pid) return true;
  if (owner === null) return false;
  const row = processRow(owner);
  return row?.ParentProcessId === launcher.pid && typeof row.ExecutablePath === 'string' &&
    row.ExecutablePath.toLowerCase().startsWith(path.dirname(emulator).toLowerCase() + path.sep);
}

let relay, host, dns, proxy, android, workerIdentity;
let checkpoint = 'local-preflight';
let hostLog = '';
let lastProbeError;
const readiness = {};
const failures = [];
try {
  assert(await connected(5037), 'Expected an existing local ADB server');
  assert(!(await connected(consolePort)), 'The target AVD console is already running');
  assert((await Promise.all(localPorts.map(canBind))).every(Boolean), 'A fixture TCP port is already in use');
  await checkDnsFree();
  relay = tls.createServer({ key: fs.readFileSync(path.join(tlsDir, 'fixture.key')), cert }, secureRelay);
  await new Promise((resolve, reject) => {
    relay.once('error', reject);
    relay.listen(tlsPort, '127.0.0.1', resolve);
  });
  checkpoint = 'restore-trusted-endpoint';
  host = spawnOwned(hostFile, ['--worker', vmFile, '--worker-arg=' + worker,
    '--profile', 'test', '--config', config, '--lock', path.join(root, 'core.lock'),
    '--port', String(corePort), '--web-root', path.join(fixture, 'workspace-web')],
  {stdio: ['ignore', 'ignore', 'pipe']});
  host.stderr.on('data', chunk => { hostLog = (hostLog + chunk).slice(-8192); });
  await until(async () => {
    try {
    const ping = call('call', 'core.ping', '--empty');
    assert(ping.launchId === launchId && ping.profile === 'test' && samePath(ping.dataRoot, root));
    readiness.coreIdentityMatched = true;
    const row = processRow(ping.pid);
    assert(row.ParentProcessId === host.pid && typeof row.CreationDate === 'string' &&
      samePath(row.ExecutablePath, vmFile));
    workerIdentity = { ...row, pid: ping.pid };
    const status = call('mobile', 'status');
    readiness.originMatched = status.origin === 'https://' + domain;
    readiness.deviceCount = Array.isArray(status.devices) ? status.devices.length : null;
    readiness.trustedProbe = Boolean(readiness.originMatched && readiness.deviceCount && await trustProbe());
    return readiness.trustedProbe;
    } catch (error) {
      lastProbeError = error.name;
      return false;
    }
  }, 35000, 'The isolated core did not recover its original trusted endpoint and devices');
  checkpoint = 'local-dns-and-connect-relay';
  dns = spawnOwned('python.exe', [path.join(avdRoot, 'fixture_dns.py')]);
  proxy = spawnOwned(process.execPath, [path.join(avdRoot, 'fixture-connect.cjs'), String(proxyPort), String(tlsPort)]);
  await until(async () => running(dns) && running(proxy) && await connected(proxyPort),
    5000, 'The isolated DNS or CONNECT relay did not start');
  checkpoint = 'owned-avd-identity-and-boot';
  android = spawnOwned(emulator, ['-avd', avd, '-port', String(consolePort), '-no-snapshot', '-no-audio',
    '-dns-server', '127.0.0.2', '-http-proxy', 'http://127.0.0.1:' + proxyPort,
    '-camera-back', 'none', '-gpu', 'host', '-feature', '-Vulkan'], { windowsHide: false });
  await until(() => ownsEmulator(android) && adbCommand('emu', 'avd', 'name').split('\n')[0].trim() === avd &&
    adbCommand('shell', 'getprop', 'sys.boot_completed') === '1', 150000, 'The owned 5558 did not finish booting');
  checkpoint = 'apk-and-paired-upgrade';
  const installed = adbCommand('shell', 'dumpsys', 'package', packageName);
  assert(/versionName=1\.0\.0\b/.test(installed) && /versionCode=1\b/.test(installed),
    'Expected the original Android acceptance APK');
  adbCommand('shell', 'am', 'start', '-a', 'android.intent.action.MAIN', '-c',
    'android.intent.category.LAUNCHER', '-n', packageName + '/com.aliasagent.mobile.MainActivity');
  await until(() => mobileUpgrade, 45000, 'The existing Android authorization did not produce a secure WebSocket upgrade');
  await delay(2500);
  checkpoint = 'cli-readback-and-screenshot';
  const readback = spawnOwned(process.execPath,
    [path.join(repo, 'web/e2e/android_paired_cli_readback.mjs'), cli, reportName, '--unattended'], { stdio: 'inherit' });
  const readbackExit = await new Promise((resolve, reject) => {
    readback.once('error', reject);
    readback.once('close', resolve);
  });
  assert.equal(readbackExit, 0, 'CLI write or Android screenshot collection failed');
  fs.writeFileSync(path.join(output, 'transport.json'), JSON.stringify({
    hostSha256: sha(hostFile), vmSha256: sha(vmFile), fixtureWorkerSha256: sha(worker), releaseVersion: manifest.version,
    existingAuthorizationUpgraded: true, tls: 'original fixture CA and exact SAN', fixtureWorker: true,
    visualReview: 'pending',
  }, null, 2) + '\n', { flag: 'wx' });
} catch (error) {
  const report = path.join(output, 'failure.json');
  fs.mkdirSync(output, {recursive: true});
  fs.writeFileSync(report, JSON.stringify({checkpoint, root, category: error.name, lastProbeError,
    hostPid: host?.pid, workerPid: workerIdentity?.pid, emulatorPid: android?.pid,
    hostExitCode: host?.exitCode, readiness,
    bindLogged: hostLog.includes('[rust-core] loopback bound'),
    readyLogged: hostLog.includes('[rust-core] worker ready'),
  }, null, 2));
  console.error(`Android acceptance failed at ${checkpoint}; ${report}`);
  process.exitCode = 1;
} finally {
  if (android?.pid) {
    try {
      if (ownsEmulator(android) && adbCommand('emu', 'avd', 'name').split('\n')[0].trim() === avd) {
        adbCommand('emu', 'kill');
        await until(async () => !await connected(consolePort), 20000, 'Owned 5558 did not exit');
      } else if (running(android)) android.kill();
    } catch { failures.push('Verify only the just-started Android fixture has exited'); }
  }
  if (running(host)) {
    try {
      const ping = call('call', 'core.ping', '--empty');
      assert.equal(ping.launchId, launchId);
      assert.equal(call('call', 'core.shutdown', '--empty').ok, true);
      await until(() => !running(host), 15000, 'Owned core did not exit');
      assert.equal(host.exitCode, 0, 'Owned core failed normal shutdown');
    } catch {
      failures.push('Owned core did not confirm normal shutdown');
      if (running(host)) {
        try {
          check(path.join(process.env.SystemRoot, 'System32', 'taskkill.exe'),
            ['/PID', String(host.pid), '/T', '/F']);
          await until(() => !running(host), 5000, 'Forced stop did not release the owned host');
        } catch { failures.push('The just-started host needs cleanup verification'); }
      }
    }
  }
  if (workerIdentity) {
    try {
      const row = processRow(workerIdentity.pid);
      if (row?.CreationDate === workerIdentity.CreationDate && row.ParentProcessId === host.pid &&
          samePath(row.ExecutablePath, vmFile)) {
        failures.push('The owned worker survived host exit and required cleanup');
        process.kill(workerIdentity.pid);
        await until(() => processRow(workerIdentity.pid)?.CreationDate !== workerIdentity.CreationDate,
          5000, 'Owned worker cleanup not confirmed');
      }
    } catch { failures.push('Could not confirm worker cleanup'); }
  }
  for (const child of [proxy, dns]) if (running(child)) child.kill();
  for (const socket of sockets) socket.destroy();
  if (relay?.listening) await new Promise(resolve => relay.close(resolve));
  if (host || android) {
    try {
      await until(async () => !running(proxy) && !running(dns) && !running(android) &&
        (await Promise.all(localPorts.map(canBind))).every(Boolean), 6000, 'Owned fixture ports were not released');
      await checkDnsFree();
    } catch { failures.push('Could not confirm fixture process and port release'); }
  }
  if (fs.existsSync(path.join(output, 'result.json'))) {
    fs.writeFileSync(path.join(output, 'cleanup.json'), JSON.stringify({
      confirmed: failures.length === 0, failures,
    }, null, 2) + '\n', { flag: 'wx' });
  }
  if (failures.length) throw new Error(failures.join('. '));
}
