import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash, randomUUID, X509Certificate } from 'node:crypto';
import dgram from 'node:dgram';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import net from 'node:net';
import path from 'node:path';
import tls from 'node:tls';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { gatewayAcceptance } from './edit_heartbeat_stage2_gateway.mjs';
import { observeProxy, proxyCounters } from './android_fixture_connect.mjs';
import { RouteEvidence, observeRequest, tlsFailure, failureClass } from './android_route_diagnostics.mjs';
import { networkState, collectRuntime } from './android_runtime_diagnostics.mjs';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const execFileAsync = promisify(execFile);
const packageName = 'com.aliasagent.mobile.acceptance';
const proxyScript = fileURLToPath(new URL('./android_fixture_connect.mjs', import.meta.url));
const dnsScript = fileURLToPath(new URL('./android_fixture_dns.py', import.meta.url));
const [releaseArg, reportName, workerArg, ...modes] = process.argv.slice(2);
if (releaseArg === '--android-stage-report') {
  assert(reportName === undefined, 'Pass a diagnostic JSON object on stdin');
  const { windows, windowDetails, gfxinfo, pid, proxyEvents = [], dnsEvents = [], bootAnimation, userUnlocked, expectedPid = pid } =
    JSON.parse(fs.readFileSync(0, 'utf8'));
  const proxy = proxyCounters();
  const route = new RouteEvidence();
  route.launch();
  for (const line of proxyEvents) { observeProxy(proxy, line); route.proxy(line); }
  for (const line of dnsEvents) route.dns(line);
  const observed = inspectWindowDump(windows, pid, windowDetails);
  const state = { ...observed, apkPid: pid, bootAnimation, userUnlocked };
  console.log(JSON.stringify({
    ...observed, graphics: inspectGraphics(gfxinfo, pid), proxy, route: route.stats,
    privateWindowBlock: captureGate(state, expectedPid, true),
    acceptanceWindowBlock: captureGate(state, expectedPid, false),
  }, null, 2));
  process.exit(0);
}
if (releaseArg === '--android-window-report') {
  assert(reportName === undefined, 'Pass a read-only dumpsys window capture on stdin');
  const { windowFocus, activityFrame } = inspectWindowDump(fs.readFileSync(0, 'utf8'));
  console.log(JSON.stringify({ windowFocus, activityFrame }, null, 2));
  process.exit(0);
}
assert(/^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(reportName ?? ''), 'Expected an isolated report name');
const source = { evidenceSource: 'isolated-android-fixture', productAcceptance: false };
console.error(JSON.stringify(source));
const output = path.join(repo, 'build', '1d-transport-discovery', reportName);
if (releaseArg === '--checkpoint') {
  assert(workerArg === undefined, 'node web/e2e/android_paired_acceptance.mjs --checkpoint <report-name>');
  const summary = {};
  for (const name of ['failure', 'cleanup', 'transport', 'result']) {
    const file = path.join(output, name + '.json');
    if (!fs.existsSync(file)) continue;
    const data = JSON.parse(fs.readFileSync(file, 'utf8'));
    const allowed = ['checkpoint', 'category', 'lastProbeError', 'hostExitCode', 'readiness',
      'bindLogged', 'readyLogged', 'confirmed', 'existingAuthorizationUpgraded', 'visualReview',
      'releaseVersion', 'stage2', 'beforeSha256', 'afterSha256', 'screenshotScope', 'transcriptVisual',
      'foregroundDiagnostics', 'relayStats', 'androidState', 'failureClass', 'stage5', 'tlsCheck'];
    summary[name] = Object.fromEntries(allowed.filter(key => key in data).map(key => [key, data[key]]));
    if (data.readiness) {
      summary[name].readiness = Object.fromEntries(Object.entries(data.readiness).filter(([key, value]) =>
        ['coreIdentityMatched', 'processOwnerMatched', 'desktopStatusRead', 'originMatched', 'deviceCount',
          'fixturePortPublished', 'trustedProbe', 'fixtureTlsFailed', 'fixtureTlsVerified', 'probeStatus']
          .includes(key) && (typeof value === 'boolean' || Number.isInteger(value))));
      if (['certificate-rejected', 'certificate-name', 'certificate-validity', 'timeout', 'reset', 'other']
        .includes(data.readiness.probeFailure)) summary[name].readiness.probeFailure = data.readiness.probeFailure;
      if (['stale', 'invalid', 'changed-during-read', 'missing', 'read-failed', 'published']
        .includes(data.readiness.fixturePortState)) {
        summary[name].readiness.fixturePortState = data.readiness.fixturePortState;
      }
    }
  }
  assert(Object.keys(summary).length > 0, 'No checkpoints found for this run');
  console.log(JSON.stringify({ ...summary, ...source }, null, 2));
  process.exit(0);
}
assert(releaseArg && workerArg && new Set(modes).size === modes.length &&
  modes.every(mode => ['--usage-readback', '--preflight', '--stage2', '--stage3', '--stage4', '--stage5', '--android-diagnostics', '--network-ready'].includes(mode)
    || mode === '--review-live' || mode === '--review-readback' || mode === '--editor-readback' || mode === '--editor-apk' || mode === '--with-single' || mode === '--adb-readback' || /^--resume-fold=stage5-[a-z0-9-]+$/.test(mode)
    || /^--group-receipts=[a-z0-9-]+$/.test(mode)),
  'node web/e2e/android_paired_acceptance.mjs <release-directory> <report-name> <fixture-worker> [--stage2 | --stage3 | --stage4 | --stage5] [--preflight] [--android-diagnostics] [--network-ready]');
const requireNetwork = modes.includes('--network-ready');
const stage5 = modes.includes('--stage5');
const resumeFold = modes.find(mode => mode.startsWith('--resume-fold='))?.split('=')[1];
assert(!resumeFold || (stage5 && resumeFold !== reportName));
const stage4 = modes.includes('--stage4');
const combineSingle = modes.includes('--with-single');
assert(!combineSingle || stage4);
const stage3 = modes.includes('--stage3');
assert(modes.filter(mode => mode.startsWith('--stage')).length <= 1, 'Select one acceptance stage');
const stage2 = modes.includes('--stage2') || stage3 || stage4 || stage5;
const diagnosticsOnly = modes.includes('--android-diagnostics');
// Restore an isolated copy of CLI results, with the original paired QA device.
// Only CLI navigation is allowed in this mode. Never send new model requests.
const receipts = modes.find(mode => mode.startsWith('--group-receipts='))?.split('=')[1];
const usageReadback = modes.includes('--usage-readback');
const editorReadback = modes.includes('--editor-readback');
// Read a separate ledger so a follow-up review never overwrites earlier evidence.
assert(process.env.ALIASAGENT_FIXTURE_ONLY === '1', 'Historical paired fixture only. Not dev product acceptance.');
const reviewLive = modes.includes('--review-live');
const reviewReadback = reviewLive || modes.includes('--review-readback');
if (reviewReadback) assert(usageReadback && receipts === 'calibration' && !editorReadback);
const editorApk = (reviewReadback || modes.includes('--editor-apk')) ? path.join(repo,'android/app/build/outputs/apk/acceptance/app-acceptance.apk') : null;
if (editorApk) assert((editorReadback || reviewReadback) && fs.existsSync(editorApk), 'Build the isolated editor APK first');
if (editorReadback) assert(receipts && !usageReadback, 'Editor readback needs its own isolated receipt set');
if (usageReadback) assert(receipts, 'Usage readback requires an isolated receipt directory');
if (receipts) assert(stage2 && requireNetwork && modes.every(mode =>
  ['--review-live', '--review-readback', '--usage-readback', '--editor-readback', '--editor-apk', '--preflight', '--stage2', '--network-ready', '--group-receipts=' + receipts].includes(mode)));
const adbReadback = modes.includes('--adb-readback');
assert(!adbReadback || (stage2 && requireNetwork && !diagnosticsOnly && !resumeFold && !combineSingle));
assert(!diagnosticsOnly || stage2, 'Android diagnostics require --stage2');
const fixture = path.join(repo, 'build', 'cli-gui-proof-b7566878');
const avdRoot = path.join(repo, 'build', 'mobile-transport-avd-546fa393');
const emulator = path.join(repo, 'build', 'rust-android-emulator-37.3.10', 'emulator', 'emulator.exe');
const adb = path.join(process.env.LOCALAPPDATA, 'Android', 'Sdk', 'platform-tools', 'adb.exe');
const ps = path.join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
const root = receipts
  ? path.join(process.env.TEMP, 'aliasagent-' + receipts, usageReadback ? 'aliasagent-test-usage' : 'aliasagent-test-work')
  : path.join(process.env.TEMP, 'aliasagent-advanced-preview-n6Bk4l', 'data');
const tlsDir = path.join(process.env.TEMP, 'aliasagent-mobile-test-tls-a9aefdc3f4cb4bc1b0e3e536c0173d1d');
const domain = 'aliasagent-fixture.cpolar.cn';
const avd = 'rustmobile';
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
const release = fs.realpathSync(releaseArg);
const programRoot = reviewReadback ? path.join(repo, 'build', 'resolve-archive-review', 'paired-program') : receipts ? path.join(repo, 'build', receipts + (editorApk ? '-ime' : editorReadback ? '-editor' : '') + '-paired-program') : release;
const receiptFile = reviewReadback ? path.join(programRoot, '..', 'review-receipts.json') : path.join(root, '..', editorReadback ? 'editor-receipts.json' : 'receipts.json');
const ownedEnv = {
  ALIASAGENT_PROGRAM_ROOT: programRoot,
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
    !/key|token|secret|credential|password|codex_home|^git_config_|^aliasagent_/i.test(key))),
  ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: root, ALIASAGENT_LAUNCH_ID: launchId,
  ANDROID_AVD_HOME: avdRoot,
};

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
const worker = fs.realpathSync(workerArg);
assert(worker.startsWith(path.join(repo, 'build') + path.sep) && worker.endsWith('.exe') &&
  !samePath(worker, path.join(release, manifest.worker)) && !samePath(worker, hostFile) &&
  !worker.toLowerCase().startsWith(release.toLowerCase() + path.sep),
  'Use a separately compiled test-only worker under build');
assert.equal(manifest.nativeRust, true);
releaseFile('worker', 'core/aliasagent-worker.exe');
const cli = releaseFile('cli', 'aliasagent.exe');
if (reviewReadback) {
  const {stdout} = await promisify(execFile)(cli,['methods'],{windowsHide:true});
  const catalog = JSON.parse(stdout);
  for (const method of ['context.retention.list','workspace.show','workspace.inspect'])
    assert(catalog.includes(method), 'Missing review CLI method: '+method);
}
const editorViews = new Set(['templateEditor', 'groupCreate', 'groupInvite', 'groupComposer']);
const webRoot = path.join(programRoot, 'web', 'dist');
if (receipts) {
  assert.equal(fs.readFileSync(path.join(root, '.aliasagent-test-rust-root'), 'utf8').trim(),
    'aliasagent-shell-rust-test-root-v1');
  assert(samePath(fs.realpathSync(webRoot), webRoot));
  assert(fs.existsSync(path.join(webRoot, 'index.html')));
  const rows = JSON.parse(fs.readFileSync(receiptFile, 'utf8'));
  if (rows.some(row => editorViews.has(row.view))) {
    const catalog = JSON.parse(await check(cli, ['methods']));
    assert(catalog.includes('workspace.inspect'), 'Editor readback requires a package with workspace.inspect');
  }
}
{
  const index = path.join(release, 'web', 'dist', 'index.html');
  assert(samePath(fs.realpathSync(index), index) && manifest.files.some(item =>
    item.path === 'web/dist/index.html' && item.sha256.toLowerCase() === sha(index)),
    'Android fixture requires the candidate packaged Web root');
}
const avdData = path.join(avdRoot, avd + '.avd');
const avdIni = path.join(avdRoot, avd + '.ini');
for (const file of [emulator, adb, config, avdData, avdIni, path.join(webRoot, 'index.html'),
  dnsScript, proxyScript, path.join(root, 'aliasagent.db'),
  path.join(root, 'mobile-access')]) {
  assert(samePath(fs.realpathSync(file), file), 'A required fixture path was redirected');
}
const avdLocations = fs.readFileSync(avdIni, 'utf8').split(/\r?\n/).filter(line => line.startsWith('path='));
assert(avdLocations.length === 1 && samePath(avdLocations[0].slice(5), avdData), 'Unexpected AVD data path');
assert(!fs.existsSync(output), 'Choose a new report name');
let ca, cert;
const tlsCheck = {};
try {
  ca = fs.readFileSync(path.join(tlsDir, 'ca.crt'));
  cert = fs.readFileSync(path.join(tlsDir, 'fixture.crt'));
  const authority = new X509Certificate(ca);
  const leaf = new X509Certificate(cert);
  const validity = item => Date.parse(item.validFrom) > Date.now() ? 'not-yet-valid'
    : Date.now() < Date.parse(item.validTo) ? 'valid' : 'expired';
  Object.assign(tlsCheck, {
    caValidity: validity(authority), leafValidity: validity(leaf), authority: authority.ca,
    exactSan: leaf.subjectAltName === 'DNS:' + domain, signature: leaf.verify(authority.publicKey),
    sameTrustRoot: ca.equals(fs.readFileSync(path.join(root, 'mobile-fixture-ca.pem'))),
  });
  assert(Object.values(tlsCheck).every(value => value === true || value === 'valid'));
} catch (error) {
  const failure = { checkpoint: 'fixture-certificate', failureClass: 'fixture-certificate-invalid-or-unreadable',
    category: error.name, tlsCheck, stage5 };
  if (!modes.includes('--preflight')) {
    fs.mkdirSync(output, { recursive: true });
    fs.writeFileSync(path.join(output, 'failure.json'), JSON.stringify({ ...failure, ...source }, null, 2), { flag: 'wx' });
  }
  throw new Error(JSON.stringify(failure));
}
if (reviewLive) {
  // The worker resolves its provider DLL next to the selected web root.
  // Include the matching package runtime even when Web is built separately.
  const native = path.join(programRoot, 'native');
  assert(samePath(fs.realpathSync(programRoot), programRoot));
  fs.mkdirSync(native, {recursive:true});
  assert(samePath(fs.realpathSync(native), native));
  for (const name of ['sidecar.dll','libcurl.dll','zlib1.dll','msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll']) {
    const entry = manifest.files.find(item => item.path === 'native/' + name);
    const source = path.join(release, 'native', name);
    const dest = path.join(native, name);
    assert(entry && samePath(fs.realpathSync(source), source) && sha(source) === entry.sha256.toLowerCase(),
      'Unverified packaged runtime: ' + name);
    if (!fs.existsSync(dest)) fs.copyFileSync(source, dest, fs.constants.COPYFILE_EXCL);
    assert(samePath(fs.realpathSync(dest), dest) && sha(dest) === sha(source), 'Stale paired runtime: ' + name);
  }
}
if (modes.includes('--preflight')) {
  console.log('Original fixture paths, public TLS chain and packaged component hashes match.');
  process.exit(0);
}

async function check(exe, args) {
  const result = await execFileAsync(exe, args, { env: ownedEnv, cwd: repo, windowsHide: true,
    encoding: 'utf8', timeout: 12000, maxBuffer: 1024 * 1024 });
  return result.stdout.trim();
}
const adbCommand = (...args) => check(adb, ['-H', '127.0.0.1', '-P', '5037', '-s', serial, ...args]);
async function call(...args) {
  return JSON.parse(await check(cli, ['--profile', 'test', '--port', String(corePort), '--config', config, ...args]));
}
function spawnOwned(exe, args, options = {}) {
  const child = spawn(exe, args, { env: ownedEnv, cwd: repo, windowsHide: true, stdio: 'ignore', ...options });
  child.on('error', () => {});
  return child;
}
const running = child => child?.pid && child.exitCode === null && child.signalCode === null;
async function until(checkCondition, timeoutMs, description, requiredProcess) {
  const end = Date.now() + timeoutMs;
  console.log('Checking:', description);
  while (Date.now() < end) {
    if (requiredProcess?.exitCode != null) {
      throw new Error('Fixture host exited before readiness');
    }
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
let started;
const sockets = new Set();
let mobileUpgrade = false;
const route = new RouteEvidence();
const relayStats = { route: route.stats, trustedTlsConnections: 0, rejectedSni: 0, tlsErrors: 0,
  marker: {}, upstreamConnected: 0, appHttp: {}, appWebSocket: {} };

async function readFixturePort() {
  if (started === undefined) return { state: 'missing' };
  let marker;
  try {
    marker = await fs.promises.open(portMarker, 'r');
    const before = await marker.stat();
    if (before.mtimeMs < started) return { state: 'stale' };
    if (before.size < 1 || before.size > 8) return { state: 'invalid' };
    const bytes = Buffer.alloc(before.size);
    const { bytesRead } = await marker.read(bytes, 0, bytes.length, 0);
    const after = await marker.stat();
    if (bytesRead !== before.size || before.mtimeMs !== after.mtimeMs || before.size !== after.size) {
      return { state: 'changed-during-read' };
    }
    const value = /^(\d{4,5})\r?\n$/.exec(bytes.toString('ascii'))?.[1];
    const port = Number(value ?? 0);
    if (port < 1024 || port > 65535 || localPorts.includes(port)) return { state: 'invalid' };
    return { state: 'published', port };
  } catch (error) {
    return { state: error.code === 'ENOENT' ? 'missing' : 'read-failed' };
  } finally {
    if (marker) await marker.close().catch(() => {});
  }
}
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
async function secureRelay(client) {
  const stream = route.tls(client.remotePort);
  client.on('error', () => {});
  if (client.servername !== domain) {
    stream.failed('sni-mismatch');
    relayStats.rejectedSni++;
    client.destroy();
    return;
  }
  relayStats.trustedTlsConnections++;
  const { state, port } = await readFixturePort();
  relayStats.marker[state] = (relayStats.marker[state] ?? 0) + 1;
  if (state !== 'published' || client.destroyed) {
    client.destroy();
    return;
  }
  const upstream = net.connect(port, '127.0.0.1');
  upstream.once('connect', () => { relayStats.upstreamConnected++; });
  for (const [socket, other] of [[client, upstream], [upstream, client]]) {
    sockets.add(socket);
    socket.once('error', () => other.destroy());
    socket.once('close', () => { sockets.delete(socket); other.destroy(); });
  }
  let upgradeRequest = false;
  let apkRequest = false;
  firstLine(client, line => { upgradeRequest = /^GET \/ws(?:\?\S*)? HTTP\/1\.1$/.test(line); });
  observeRequest(client, request => {
    stream.request(request);
    apkRequest = request.apk;
  });
  firstLine(upstream, line => {
    const status = /^HTTP\/1\.1 ([1-5]\d{2})(?: |$)/.exec(line)?.[1];
    if (!status) return;
    stream.response(status);
    const counts = upgradeRequest ? relayStats.appWebSocket : relayStats.appHttp;
    counts[status] = (counts[status] ?? 0) + 1;
    if (upgradeRequest && status === '101' && (!(stage5 || combineSingle) || apkRequest)) mobileUpgrade = true;
  });
  client.pipe(upstream).pipe(client);
}

function trustProbe() {
  return new Promise(resolve => {
    const request = https.get({ hostname: '127.0.0.1', port: tlsPort, servername: domain, path: '/',
      headers: { Host: domain }, ca, timeout: 3000 }, response => {
      readiness.probeStatus = response.statusCode;
      response.resume();
      resolve(response.statusCode === 303);
    });
    request.once('timeout', () => request.destroy());
    request.once('error', error => {
      readiness.probeFailure = tlsFailure(error);
      resolve(false);
    });
  });
}

async function processRow(pid) {
  assert(Number.isInteger(pid) && pid > 0);
  const result = await check(ps, ['-NoProfile', '-NonInteractive', '-Command',
    `$p=Get-CimInstance Win32_Process -Filter 'ProcessId=${pid}'; if ($p) { $p | Select-Object ExecutablePath,ParentProcessId,CreationDate | ConvertTo-Json -Compress }`]);
  return result ? JSON.parse(result) : null;
}
async function consoleOwner() {
  const output = await check(path.join(process.env.SystemRoot, 'System32', 'netstat.exe'), ['-ano', '-p', 'TCP']);
  const row = output.split(/\r?\n/).find(line =>
    new RegExp(`^\\s*TCP\\s+127\\.0\\.0\\.1:${consolePort}\\s+0\\.0\\.0\\.0:0\\s+\\S+\\s+\\d+\\s*$`).test(line));
  return row ? Number(row.trim().split(/\s+/).at(-1)) : null;
}
async function ownsEmulator(launcher) {
  const owner = await consoleOwner();
  if (owner === launcher.pid) return true;
  if (owner === null) return false;
  const row = await processRow(owner);
  return row?.ParentProcessId === launcher.pid && typeof row.ExecutablePath === 'string' &&
    row.ExecutablePath.toLowerCase().startsWith(path.dirname(emulator).toLowerCase() + path.sep);
}

let relay, host, dns, proxy, android, workerIdentity;
let checkpoint = 'local-preflight';
let hostLog = '';
let hostStartLog = '';
let lastProbeError;
const readiness = {};
const failures = [];
const gatewaySignal = 'host_execution=v1 gateway_model_started';
const signalLog = path.join(output, 'core-stage2-signals.log');
let apkLaunchAttempted = false;
let privateDiagnostics;
const foregroundDiagnostics = { onLaunch: 'not-attempted', beforeFailureCleanup: 'not-attempted' };
const androidState = { network: { required: requireNetwork, probes: 0 } };
let lastObservedApkPid;
let failedAt;

async function observeNetwork() {
  const network = androidState.network;
  const dump = await adbCommand('shell', 'dumpsys', 'connectivity').catch(() => null);
  const sample = { ...networkState(dump), elapsedMs: Date.now() - started };
  network.probes++;
  network.firstProbe ??= sample;
  network.lastProbe = sample;
  if (sample.ready) network.firstReady ??= sample;
  return sample.ready;
}

function readLabels(child, observe) {
  let tail = '';
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', chunk => {
    const lines = (tail + chunk).split('\n');
    tail = lines.pop().slice(-200);
    for (const line of lines) observe(line.trim());
  });
}

function inspectWindowDump(windows, pid, windowDetails) {
  if (!windows && !windowDetails) return { windowFocus: 'unavailable', activityFrame: 'unknown' };
  const focusLine = dump => dump?.split('\n').find(line => /mCurrentFocus=/.test(line));
  const summaryFocus = focusLine(windows);
  const detailFocus = focusLine(windowDetails);
  const id = line => /mCurrentFocus=Window\{(\S+)/.exec(line ?? '')?.[1];
  const focusConflict = Boolean(detailFocus && summaryFocus && id(detailFocus) !== id(summaryFocus));
  const focus = focusConflict ? null : summaryFocus ?? detailFocus;
  const mainComponent = line => line.split(/\s+/).some(token => token.startsWith(packageName + '/') &&
    /\/(?:com\.aliasagent\.mobile\.|\.)?MainActivity(?:\}|$)/.test(token));
  const windowFocus = !focus || /mCurrentFocus=null/.test(focus) ? 'unavailable'
    : focus.includes(packageName) && /Splash Screen|Starting/.test(focus) ? 'acceptance-starting-window'
    : mainComponent(focus) ? 'acceptance-apk'
    : 'system-or-other';
  const focusId = id(focus);
  const split = dump => (dump ?? '').split(/^\s*Window #\d+ Window\{/m).slice(1);
  const detailed = split(windowDetails);
  const blocks = detailed.length ? detailed : split(windows);
  const windowsForPackage = blocks.filter(block => block.split('\n')[0].includes(packageName));
  const starting = windowsForPackage.filter(block =>
    /Splash Screen|Starting/.test(block.split('\n')[0]) || /\bty=APPLICATION_STARTING\b/.test(block));
  const main = windowsForPackage.filter(block =>
    !starting.includes(block) && mainComponent(block.split('\n')[0]));
  const focused = main.find(block => focusId && block.startsWith(focusId + ' '));
  const details = block => {
    const field = re => re.exec(block)?.[1] ?? 'unknown';
    const owner = /\bmSession=Session\{\S+\s+(\d+):/.exec(block)?.[1];
    const ownerPid = !owner || !pid ? 'unknown' : Number(owner) === pid ? 'matched' : 'different';
    const hasSurface = field(/\bmHasSurface=(true|false)\b/);
    const shown = field(/(?:Surface:\s+shown|mSurfaceShown)=(true|false)\b/);
    const onScreen = field(/\bisOnScreen=(true|false)\b/);
    const view = field(/\bmViewVisibility=(0x0|0x4|0x8)\b/);
    const destroying = field(/\bmDestroying=(true|false)\b/);
    const draw = field(/\b(?:mDrawState|drawState)=(NO_SURFACE|DRAW_PENDING|COMMIT_DRAW_PENDING|READY_TO_SHOW|HAS_DRAWN)\b/);
    const surface = destroying === 'true' || shown === 'false' ? 'hidden'
      : shown === 'true' ? 'visible'
      : hasSurface === 'false' ? 'absent'
      : hasSurface === 'true' && (view === '0x0' || onScreen === 'true') ? 'visible' : 'unknown';
    return { ownerPid, draw, surface, hasSurface, shown, onScreen, view, destroying };
  };
  const startingVisible = starting.some(block => details(block).surface === 'visible');
  const selected = focused ?? (!focusConflict && !focusId && main.length === 1 ? main[0] : null);
  const window = selected ? details(selected) : null;
  const mainDrawn = window?.surface === 'visible' && window.draw === 'HAS_DRAWN' && window.ownerPid !== 'different';
  return {
    windowFocus, focusConflict, drawSource: detailed.length ? 'window-windows' : 'window-summary',
    mainWindows: main.length, focusedMain: !!focused, window, startingVisible,
    activityFrame: startingVisible ? (mainDrawn ? 'starting-window-over-drawn-activity' : 'starting-window-visible')
      : mainDrawn ? 'activity-window-drawn'
      : !window || window.draw === 'unknown' || window.ownerPid === 'different' ? 'unknown'
      : window.draw === 'HAS_DRAWN' ? 'activity-surface-unconfirmed' : 'activity-window-not-drawn',
  };
}

function inspectGraphics(dump, pid) {
  if (!dump || !Number.isSafeInteger(pid) || pid < 1) return { state: 'unavailable' };
  const sections = dump.split(/^\s*\*\* Graphics info for pid /m).slice(1);
  const owned = sections.find(section => section.startsWith(pid + ' [' + packageName + ']'));
  if (!owned) return { state: 'ownership-unconfirmed' };
  const frames = /^\s*Total frames rendered:\s*(\d+)\b/m.exec(owned)?.[1];
  return frames === undefined ? { state: 'count-unavailable' } : { state: 'read', frames: Number(frames) };
}

async function inspectAndroidWindow() {
  const query = (...args) => adbCommand('shell', ...args).catch(() => null);
  const [boot, user, windows, windowDetails, pids] = await Promise.all([
    query('getprop', 'init.svc.bootanim'),
    query('am', 'get-current-user'),
    query('dumpsys', 'window'),
    query('dumpsys', 'window', 'windows'),
    query('pidof', packageName),
  ]);
  const users = /^\d+$/.test(user ?? '') ? await query('dumpsys', 'user') : null;
  const userSection = users?.split(/^\s*UserInfo\{/m).find(section => section.startsWith(user + ':'));
  const unlockState = /\b(RUNNING_UNLOCKED|RUNNING_LOCKED|RUNNING_UNLOCKING)\b/.exec(userSection ?? '')?.[1];
  const pid = /^\d+$/.test(pids ?? '') ? Number(pids) : null;
  if (pid) lastObservedApkPid = pid;
  const state = {
    apkPid: pid, elapsedMs: Date.now() - started,
    bootAnimation: ['running', 'stopped', 'restarting'].includes(boot) ? boot : 'unknown',
    userUnlocked: unlockState === 'RUNNING_UNLOCKED' ? 'unlocked'
      : unlockState === 'RUNNING_LOCKED' ? 'locked' : unlockState === 'RUNNING_UNLOCKING' ? 'unlocking' : 'unknown',
    ...inspectWindowDump(windows, pid, windowDetails),
    apkProcess: pid ? 'running' : pids === null ? 'query-failed-or-not-running' : 'not-running',
  };
  return { state, pid };
}

async function inspectAndroidGraphics(pid) {
  if (!pid) return { state: 'apk-pid-unavailable' };
  const dump = await adbCommand('shell', 'dumpsys', 'gfxinfo', packageName).catch(() => null);
  return inspectGraphics(dump, pid);
}

async function inspectAndroidLogs(pid) {
  if (!pid) return { state: 'apk-pid-unavailable' };
  try {
    const [rows, events] = await Promise.all([
      adbCommand('shell', 'logcat', '-d', '-t', '250', '--pid=' + pid, '-v', 'brief'),
      adbCommand('shell', 'logcat', '-b', 'events', '-d', '-t', '300', '-v', 'brief').catch(() => null),
    ]);
    const appEvents = events?.split('\n').filter(line => {
      const args = line.slice(line.indexOf('[') + 1).split(',');
      return args[1]?.trim() === String(pid) && args[2]?.trim() === packageName;
    }) ?? [];
    const systemReport = appEvents.some(line => /\bam_anr\b/.test(line)) ? 'anr'
      : appEvents.some(line => /\bam_crash\b/.test(line)) || /AndroidRuntime.*FATAL EXCEPTION/.test(rows)
        ? 'crash' : events === null ? 'unknown' : 'none-observed';
    let stack = 'not-applicable';
    if (systemReport === 'anr' || systemReport === 'crash') {
      try {
        const trace = systemReport === 'anr'
          ? await adbCommand('shell', 'dumpsys', 'activity', 'lastanr')
          : await adbCommand('shell', 'logcat', '-b', 'crash', '-d', '-t', '200', '--pid=' + pid, '-v', 'brief');
        const owned = systemReport === 'crash' ||
          (trace.includes(packageName) && new RegExp('\\b(?:pid[ =:]+' + pid + '|PID[ =:]+' + pid + ')\\b').test(trace));
        const frames = owned ? trace.match(/\bat\s+[\w.$]+\((?:[\w.$]+:\d+|Native Method|Unknown Source)\)/g) : null;
        if (frames?.length) {
          const file = privateDiagnosticFile(systemReport + '-java-frames.txt');
          fs.writeFileSync(file, frames.slice(0, 80).join('\n') + '\n', { flag: 'wx', mode: 0o600 });
          stack = 'filtered-java-frames-saved';
        } else {
          stack = owned ? 'java-frames-unavailable' : 'process-ownership-unconfirmed';
        }
      } catch { stack = 'not-readable'; }
    }
    return { state: 'read', systemReport, stack,
      webView: /\bWebViewFactory\b.*\bLoading\b/.test(rows) ? 'provider-load-observed'
        : /\b(?:chromium|cr_WebView)\b/.test(rows) ? 'chromium-log-observed' : 'unknown',
      exceptionTypes: [...new Set(rows.match(/\b(?:[\w$]+\.)+[\w$]*(?:Exception|Error)\b/g) ?? [])].slice(0, 15),
      networkErrors: [...new Set(rows.match(/\bnet::ERR_[A-Z0-9_]+\b/g) ?? [])].slice(0, 15) };
  } catch { return { state: 'query-failed' }; }
}

async function foregroundState() {
  try {
    if (!await ownsEmulator(android) || (await adbCommand('emu', 'avd', 'name')).split('\n')[0].trim() !== avd) {
      return 'avd-not-owned';
    }
    const activities = await adbCommand('shell', 'dumpsys', 'activity', 'activities');
    return activities.split('\n').some(line =>
      /mResumedActivity|topResumedActivity/.test(line) && line.includes(packageName + '/'))
      ? 'acceptance-apk' : 'apk-not-foreground';
  } catch { return 'foreground-query-failed'; }
}

// The diagnostic exception applies only to the private failure image. Check
// foreground ownership on both sides of screencap, including the same APK PID.
function captureGate(state, expectedPid, privateFailure) {
  if (!Number.isSafeInteger(expectedPid) || expectedPid < 1 || state.apkPid !== expectedPid) {
    return 'apk-pid-not-confirmed';
  }
  if (state.windowFocus !== 'acceptance-apk' || !state.focusedMain ||
      state.window?.ownerPid === 'different') return 'apk-not-focused';
  if (state.bootAnimation !== 'stopped') return 'boot-animation-not-stopped';
  if (state.userUnlocked !== 'unlocked') return 'user-not-confirmed-unlocked';
  if (state.startingVisible) return 'starting-window-visible';
  if (!privateFailure && state.activityFrame !== 'activity-window-drawn') return 'activity-first-frame-not-confirmed';
  return null;
}

async function captureForeground(file, failurePid = null) {
  const privateFailure = failurePid !== null;
  const before = await foregroundState();
  if (before !== 'acceptance-apk') return before;
  const { state: initial, pid } = await inspectAndroidWindow();
  const blocked = captureGate(initial, failurePid ?? pid, privateFailure);
  if (blocked) return blocked;
  let png;
  try {
    ({ stdout: png } = await execFileAsync(adb,
      ['-H', '127.0.0.1', '-P', '5037', '-s', serial, 'exec-out', 'screencap', '-p'],
      { env: ownedEnv, cwd: repo, windowsHide: true, encoding: 'buffer', timeout: 15000,
        maxBuffer: 16 * 1024 * 1024 }));
  } catch { return 'screencap-command-failed'; }
  if (png.subarray(0, 8).toString('hex') !== '89504e470d0a1a0a') return 'invalid-png';
  const foreground = await foregroundState();
  if (foreground !== 'acceptance-apk') return foreground;
  const { state } = await inspectAndroidWindow();
  const changed = captureGate(state, pid, privateFailure);
  if (changed) return changed;
  try {
    const destination = privateFailure ? privateDiagnosticFile('before-failure-cleanup.png') : file();
    fs.writeFileSync(destination, png, { flag: 'wx', mode: 0o600 });
    return privateFailure ? 'private-diagnostic-captured' : 'captured';
  } catch { return 'screenshot-write-failed'; }
}

function privateScreenshot(name) {
  return () => privateDiagnosticFile(name + '.png');
}

function privateDiagnosticFile(name) {
  privateDiagnostics ??= fs.mkdtempSync(path.join(process.env.TEMP, 'aliasagent-android-' + reportName + '-'));
  return path.join(privateDiagnostics, name);
}

async function groupReadback() {
  checkpoint = 'stage3-paired-group';
  const {call: rpc} = gatewayAcceptance(cli, release);
  const core = {url: 'http://127.0.0.1:' + corePort, configPath: config, configDir: root,
    launchId, child: host, logPath: signalLog};
  const ping = await rpc(core, 'core.ping');
  assert(ping.launchId === launchId && ping.profile === 'test' && samePath(ping.dataRoot, root));
  const title = '群调度验收 ' + randomUUID().slice(0, 8);
  const {group} = await rpc(core, 'group.create', {title, owner:{name:'群主',templateName:'general'}, parallelEnabled: true});
  const add = async name => (await rpc(core, 'group.member.add',
    {groupId: group.id, name, templateName: 'general'})).member.id;
  const ownerMemberId = group.ownerMemberId;
  const reviewer = await add('复核成员');
  const listed = await rpc(core, 'session.list');
  assert(listed.sessions.some(row => row.id === group.id && row.title === title));
  fs.writeFileSync(path.join(output, 'stage3-group.json'), JSON.stringify({ ...source,
    groupId: group.id, ownerMemberId, reviewer, title, launchId, root,
  }, null, 2), {flag:'wx'});
  checkpoint = 'stage3-paired-group-screenshot';
  await delay(2500);
  assert.equal(await captureForeground(() => path.join(output, 'android-group-list.png')), 'captured');
}

async function stage2Readback() {
  checkpoint = 'stage2-same-root-gateway-setup';
  const saved = JSON.parse(fs.readFileSync(config, 'utf8'));
  const providerName = 'e2e-provider';
  assert(Object.keys(saved.providers).length === 1 && Object.hasOwn(saved.providers, providerName),
    'Expected the isolated fixture provider');
  const baseUrl = saved.providers[providerName].base_url;
  const previous = URL.parse(baseUrl);
  assert(previous?.protocol === 'http:' && previous.hostname === '127.0.0.1' &&
    !previous.username && !previous.password && !previous.search && !previous.hash,
  'Expected the original local fixture provider');
  const general = saved.agent_types.general;
  assert(general.provider === providerName && typeof general.model === 'string' &&
    Array.isArray(general.tools) && general.input_modalities?.includes('image'),
  'Expected the fixture vision template');
  const acceptance = gatewayAcceptance(cli, release);
  const core = { url: 'http://127.0.0.1:' + corePort, configPath: config, configDir: root,
    launchId, child: host, logPath: signalLog };
  const ping = await acceptance.call(core, 'core.ping');
  assert(ping.launchId === launchId && ping.profile === 'test' && samePath(ping.dataRoot, root));
  fs.writeFileSync(signalLog, hostLog.includes(gatewaySignal) ? gatewaySignal + '\n' : '', { flag: 'wx' });
  const gateway = http.createServer(async (req, res) => {
    if (req.method !== 'POST' || req.url !== '/v1/messages') {
      res.writeHead(404).end();
      return;
    }
    try {
      const chunks = [];
      let bytes = 0;
      for await (const chunk of req) {
        bytes += chunk.length;
        assert(bytes <= 4 * 1024 * 1024);
        chunks.push(chunk);
      }
      if (!acceptance.handle(JSON.parse(Buffer.concat(chunks).toString('utf8')), req, res)) {
        res.writeHead(400).end();
      }
    } catch { res.destroy(); }
  });
  let restoreProvider = false;
  let restoreTemplate = false;
  const setProvider = base_url => acceptance.call(core, 'config.save', {
    providers: { [providerName]: { base_url } },
  });
  const setTemplate = changes => acceptance.call(core, 'template.patch', { name: 'general', changes });
  try {
    await new Promise((resolve, reject) => {
      gateway.once('error', reject);
      gateway.listen(0, '127.0.0.1', resolve);
    });
    restoreProvider = true;
    await setProvider('http://127.0.0.1:' + gateway.address().port);
    restoreTemplate = true;
    await setTemplate({ tools: ['read_file'] });
    const workspace = fs.mkdtempSync(path.join(output, 'workspace-'));
    checkpoint = 'stage2-cli-tool-and-image';
    const proof = await acceptance.executeGateway(core, workspace);
    const title = combineSingle ? '图文核对 ' + proof.original.sessionId.slice(0,8) : 'Stage 2 Android ' + reportName;
    checkpoint = 'stage2-cli-session-title';
    await acceptance.call(core, 'session.rename', { sessionId: proof.original.sessionId, title });
    const listed = await acceptance.call(core, 'session.list');
    assert(listed.sessions.some(row => row.id === proof.original.sessionId && row.title === title),
      'New stage 2 session title was not read back on the same core');
    const attachment = await acceptance.call(core, 'attachment.read', { path: proof.path });
    const attachmentSha256 = createHash('sha256').update(Buffer.from(attachment.base64, 'base64')).digest('hex');
    assert.equal(attachmentSha256, sha(path.join(repo, 'assets', 'brand', 'alias-agent-icon-256.png')),
      'The persisted attachment bytes differ from the synthetic upload');
    const result = { ...proof.original, ...source, title, attachmentSha256, tool: 'read_file', metering: proof.metering,
      screenshotScope: 'session-list', transcriptVisual: 'pending-no-cli-phone-navigation',
      visualReview: 'pending' };
    fs.writeFileSync(path.join(output, 'stage2-cli.json'), JSON.stringify(result, null, 2) + '\n', { flag: 'wx' });
    if (combineSingle) return result;
    checkpoint = 'stage2-android-session-list-screenshot';
    await delay(3500);
    assert.equal(await foregroundState(), 'acceptance-apk');
    const screenshot = path.join(output, 'android-stage2-session-list.png');
    assert.equal(await captureForeground(() => screenshot), 'captured');
    result.afterSha256 = sha(screenshot);
    fs.writeFileSync(path.join(output, 'result.json'), JSON.stringify(result, null, 2) + '\n', { flag: 'wx' });
  } finally {
    try {
      if (restoreTemplate) {
        try { await setTemplate({ tools: general.tools }); }
        catch { failures.push('The isolated general template tools need restoration'); }
      }
    } finally {
      try {
        if (restoreProvider) {
          try { await setProvider(baseUrl); }
          catch { failures.push('The isolated fixture provider address needs restoration'); }
        }
      } finally {
        if (gateway.listening) {
          gateway.closeAllConnections();
          await new Promise(resolve => gateway.close(resolve));
        }
      }
    }
  }
}
try {
  readiness.adbServer = await connected(5037);
  assert(readiness.adbServer, 'Expected an existing local ADB server');
  assert(!(await connected(consolePort)), 'The target AVD console is already running');
  assert((await Promise.all(localPorts.map(canBind))).every(Boolean), 'A fixture TCP port is already in use');
  await checkDnsFree();
  relay = tls.createServer({ key: fs.readFileSync(path.join(tlsDir, 'fixture.key')), cert }, secureRelay);
  relay.on('tlsClientError', (error, socket) => {
    relayStats.tlsErrors++;
    route.tls(socket.remotePort).failed(tlsFailure(error));
  });
  await new Promise((resolve, reject) => {
    relay.once('error', reject);
    relay.listen(tlsPort, '127.0.0.1', resolve);
  });
  checkpoint = 'restore-trusted-endpoint';
  started = Date.now();
  host = spawnOwned(hostFile, ['--worker', worker, '--worker-arg=--native-worker',
    '--profile', 'test', '--config', config, '--lock', path.join(root, 'core.lock'),
    '--port', String(corePort), '--web-root', webRoot],
  {stdio: ['ignore', 'ignore', 'pipe']});
  host.stderr.on('data', chunk => {
    hostLog = (hostLog + chunk).slice(-8192);
    if (hostStartLog.length < 8192) hostStartLog = (hostStartLog + chunk).slice(0, 8192);
    if (hostLog.includes('[fixture] TLS request failed')) readiness.fixtureTlsFailed = true;
    if (hostLog.includes('[fixture] trusted TLS and challenge verified')) readiness.fixtureTlsVerified = true;
    if (stage2 && hostLog.includes(gatewaySignal) && fs.existsSync(signalLog) && fs.statSync(signalLog).size === 0) {
      fs.writeFileSync(signalLog, gatewaySignal + '\n');
    }
  });
  await until(async () => {
    try {
      if (!workerIdentity) {
        const ping = await call('call', 'core.ping', '--empty');
        assert(ping.launchId === launchId && ping.profile === 'test' && samePath(ping.dataRoot, root));
        readiness.coreIdentityMatched = true;
        const row = await processRow(ping.pid);
        assert(row.ParentProcessId === host.pid && typeof row.CreationDate === 'string' &&
          samePath(row.ExecutablePath, worker));
        workerIdentity = { ...row, pid: ping.pid };
        readiness.processOwnerMatched = true;
      }
      if (!running(host)) return false;
      const status = await call('mobile', 'status');
      readiness.desktopStatusRead = true;
      readiness.originMatched = status.origin === 'https://' + domain;
      readiness.deviceCount = Array.isArray(status.devices) ? status.devices.length : null;
      readiness.fixturePortState = (await readFixturePort()).state;
      readiness.fixturePortPublished = readiness.fixturePortState === 'published';
      readiness.trustedProbe = Boolean(readiness.originMatched && readiness.deviceCount &&
        readiness.fixturePortPublished && await trustProbe());
      return readiness.trustedProbe;
    } catch (error) {
      lastProbeError = error.name;
      return false;
    }
  }, 35000, 'The isolated core did not recover its original trusted endpoint and devices', host);
  checkpoint = 'local-dns-and-connect-relay';
  dns = spawnOwned('python.exe', [dnsScript], { stdio: ['ignore', 'pipe', 'ignore'] });
  readLabels(dns, line => route.dns(line));
  proxy = spawnOwned(process.execPath, [proxyScript, String(proxyPort), String(tlsPort)],
    { stdio: ['ignore', 'pipe', 'ignore'] });
  relayStats.proxy = proxyCounters();
  relayStats.fixtureConnects = 0;
  readLabels(proxy, line => {
    observeProxy(relayStats.proxy, line);
    route.proxy(line);
    relayStats.fixtureConnects = relayStats.proxy.upstreamConnected;
  });
  // A readiness connection would contaminate the emulator's TCP counters.
  await until(async () => running(dns) && running(proxy) && relayStats.proxy.listening === 1 &&
    route.stats.before.dns.listening === 1,
    5000, 'The isolated DNS or CONNECT relay did not start');
  checkpoint = 'owned-avd-identity-and-boot';
  android = spawnOwned(emulator, ['-avd', avd, '-port', String(consolePort), '-no-snapshot', '-no-audio',
    ...(editorApk ? ['-read-only'] : []),
    '-dns-server', '127.0.0.2', '-http-proxy', 'http://127.0.0.1:' + proxyPort,
    '-camera-back', 'none', '-gpu', 'host', '-feature', '-Vulkan'], { windowsHide: false });
  await until(async () => await ownsEmulator(android) &&
    (await adbCommand('emu', 'avd', 'name')).split('\n')[0].trim() === avd &&
    await adbCommand('shell', 'getprop', 'sys.boot_completed') === '1', 150000, 'The owned 5558 did not finish booting');
  checkpoint = 'apk-and-paired-upgrade';
  const installed = await adbCommand('shell', 'dumpsys', 'package', packageName);
  assert(/versionName=1\.0\.0\b/.test(installed) && /versionCode=1\b/.test(installed),
    'Expected the original Android acceptance APK');
  if (editorApk) {
    checkpoint = 'ephemeral-editor-apk';
    const metadata = JSON.parse(fs.readFileSync(path.join(path.dirname(editorApk),'output-metadata.json'),'utf8'));
    assert.equal(metadata.applicationId, packageName);
    const build = metadata.elements.find(item => item.outputFile === path.basename(editorApk));
    assert(build && build.versionCode > 1);
    const install = await adbCommand('install','-r',editorApk);
    assert(install.includes('Success'), 'Isolated APK upgrade failed');
    const updated = await adbCommand('shell','dumpsys','package',packageName);
    assert(updated.includes('versionName=' + build.versionName) && updated.includes('versionCode=' + build.versionCode + ' '));
    androidState.editorApk = {version:build.versionName, sha256:sha(editorApk), readOnly:true};
  }
  if (requireNetwork) {
    checkpoint = 'avd-default-network-and-dns';
    await until(observeNetwork, 30000, 'Default network and assigned DNS unavailable', android);
    checkpoint = 'apk-and-paired-upgrade';
  }
  relayStats.proxyBeforeLaunch = { ...relayStats.proxy };
  route.launch();
  apkLaunchAttempted = true;
  androidState.launchAtMs = Date.now();
  await adbCommand('shell', 'am', 'start', '-a', 'android.intent.action.MAIN', '-c',
    'android.intent.category.LAUNCHER', '-n', packageName + '/com.aliasagent.mobile.MainActivity');
  androidState.launchReturnedAtMs = Date.now();
  let sawForeground = false;
  await until(async () => {
    if (!androidState.network.firstReady) await observeNetwork();
    if (!sawForeground) {
      const foreground = await foregroundState();
      const { state, pid } = await inspectAndroidWindow();
      if (pid && !androidState.firstProcess) {
        androidState.firstProcess = { ...state, graphics: await inspectAndroidGraphics(pid) };
      }
      androidState.afterLaunch = state;
      if (foreground === 'acceptance-apk' && state.windowFocus === 'acceptance-apk' &&
          state.bootAnimation === 'stopped' && state.userUnlocked === 'unlocked' &&
          state.apkProcess === 'running' && state.activityFrame === 'activity-window-drawn') {
        sawForeground = true;
        foregroundDiagnostics.onLaunch = await captureForeground(privateScreenshot('on-launch'));
      } else {
        foregroundDiagnostics.onLaunch = foreground !== 'acceptance-apk' ? foreground
          : state.windowFocus !== 'acceptance-apk' ? 'apk-not-focused'
          : state.bootAnimation !== 'stopped' ? 'boot-animation-not-stopped'
          : state.userUnlocked !== 'unlocked' ? 'user-not-confirmed-unlocked'
          : state.apkProcess !== 'running' ? 'apk-pid-not-confirmed' : 'activity-first-frame-not-confirmed';
      }
    }
    return sawForeground && mobileUpgrade;
  }, 45000, 'The APK did not reach foreground and establish the existing authorized WebSocket');
  await delay(2500);
  const saveTransport = () => {
    fs.mkdirSync(output, { recursive: true });
    fs.writeFileSync(path.join(output, 'transport.json'), JSON.stringify({ ...source,
      hostSha256: sha(hostFile), stage5, cliSha256: sha(cli),
      fixtureWorkerSha256: sha(worker), releaseVersion: manifest.version,
      existingAuthorizationUpgraded: true, tls: 'original fixture CA and exact SAN', tlsCheck,
      fixtureWorker: true, stage2, relayStats, androidState,
      visualReview: 'pending',
    }, null, 2) + '\n', { flag: 'wx' });
  };
  if (stage2) {
    saveTransport();
    if (reviewLive) {
      // Keep the original pairing, supervision and foreground capture gates.
      // Only the local AliasAgent CLI may drive the product during this window.
      checkpoint = 'paired-live-cli';
      fs.writeFileSync(path.join(output, 'live.json'), JSON.stringify({ ...source,
        host:host.pid, worker:workerIdentity.pid, emulator:android.pid, apk:androidState.firstProcess.apkPid,
        indexSha256:sha(path.join(webRoot,'index.html')), cliSha256:sha(cli), port:corePort,
      }), {flag:'wx'});
      const deadline = Date.now() + 15 * 60_000;
      const capture = path.join(output,'capture');
      while (!fs.existsSync(path.join(output,'finish'))) {
        assert(Date.now() < deadline && host.exitCode === null && android.exitCode === null, 'Live CLI window closed');
        if (fs.existsSync(capture)) {
          const label = fs.readFileSync(capture,'utf8').trim();
          assert(/^[a-z0-9-]{1,42}$/.test(label));
          const file = path.join(output,'android-' + label + '.png');
          assert(!fs.existsSync(file));
          assert.equal(await captureForeground(() => file), 'captured');
          fs.appendFileSync(path.join(output,'captures.jsonl'),JSON.stringify({ ...source, label,at:Date.now(),sha256:sha(file)})+'\n');
          fs.unlinkSync(capture);
        }
        await delay(250);
      }
    } else if (receipts) {
      checkpoint = 'paired-group-receipts';
      const rpc = gatewayAcceptance(cli, release).call;
      const core = {url: 'http://127.0.0.1:' + corePort, configPath: config, configDir: root};
      const rows = JSON.parse(fs.readFileSync(receiptFile, 'utf8'));
      const missedEditors = [];
      assert(Array.isArray(rows) && rows.length);
      for (const {label, groupId, clientSendId, userSeq, status, stopReason, view, sourceRef, parentGroupId, memberId, usage, templateName, templateVersion, versions, roster, focus, verifyInvitationExpiry} of rows) {
        assert(/^[a-z0-9-]+$/.test(label));
        checkpoint = 'paired-group-' + label;
        if (editorReadback && view === 'mobileAccess') {
          if (verifyInvitationExpiry === true) {
            // Only in an isolated test fixture. Keep invitation URLs out of both the log and screenshots.
            const mobile = async action => call('mobile', action, '--empty');
            const status = await mobile('status');
            assert.equal(status.phase, 'ready');
            assert.equal(status.origin, 'https://aliasagent-fixture.cpolar.cn');
            assert.equal(status.invitationExpiresAt, null);
            const first = await mobile('pair');
            assert(new URL(first.url).origin === status.origin);
            assert(first.expiresAt > Date.now() && first.expiresAt <= Date.now() + 121000);
            const proof = path.join(output, 'mobile-checks.jsonl');
            const read = async () => {
              const {phase, origin, diagnostics, devices, invitationExpiresAt} = await mobile('status');
              assert.equal(origin, status.origin);
              assert.equal(phase, 'ready');
              const row = {at:Date.now(), launchId, phase, devices:devices.length, invitationExpiresAt,
                epoch:diagnostics.epoch, pingCount:diagnostics.mobilePingCount,
                lastMobilePingAt:diagnostics.lastMobilePingAt, renewalAt:diagnostics.lastRenewalAt};
              fs.appendFileSync(proof, JSON.stringify({ ...row, ...source }) + '\n');
              return row;
            };
            const initial = await read();
            assert.equal(initial.invitationExpiresAt, first.expiresAt);
            while (Date.now() < first.expiresAt) {
              await delay(Math.min(5000, first.expiresAt - Date.now() + 100));
              await read();
            }
            const expired = await read();
            assert.equal(expired.invitationExpiresAt, null);
            assert(expired.pingCount > initial.pingCount);
            const replacement = await mobile('pair');
            assert(replacement.url !== first.url && replacement.expiresAt > first.expiresAt);
            assert.equal((await read()).invitationExpiresAt, replacement.expiresAt);
          }
          const show = {target:'mobileAccess'};
          const result = await rpc(core, 'workspace.show', show);
          assert.equal(result.requested, true);
          await delay(1500);
          const file = path.join(output, 'android-' + label + '.png');
          assert.equal(await captureForeground(() => file), 'captured');
          fs.appendFileSync(path.join(output, 'groups.jsonl'), JSON.stringify({ ...source,
            label, root, launchId, port:corePort, host:host.pid, worker:workerIdentity.pid,
            emulator:android.pid, apk:androidState.firstProcess.apkPid, webRoot,
            indexSha256:sha(path.join(webRoot,'index.html')), show, result, imageSha256:sha(file),
          }) + '\n');
          continue;
        }
        if (editorViews.has(view)) {
          const editor = {target:view};
          if (view !== 'groupCreate') editor.id = view === 'templateEditor' ? templateName : groupId;
          const show = {...editor, focus};
          const result = await rpc(core, 'workspace.show', show);
          assert.equal(result.requested, true);
          let state;
          const deadline = Date.now() + 6000;
          for (;;) {
            state = await rpc(core, 'workspace.inspect', editor);
            if (state.matched && (!focus || state.focused === focus)) break;
            if (Date.now() >= deadline) break;
            await delay(250);
          }
          // Focus can precede the keyboard and resulting visual viewport resize.
          await delay(600);
          state = await rpc(core, 'workspace.inspect', editor);
          if (!state.matched || (focus && state.focused !== focus)) missedEditors.push(label);
          const ime = await adbCommand('shell','dumpsys','input_method');
          const inputShown = /\bmInputShown=(true|false)\b/.exec(ime)?.[1] ?? 'unknown';
          const keyboard = Object.fromEntries([...ime.matchAll(/\b(mShowRequested|mShowExplicitlyRequested|mInputStarted|mShowImeWithHardKeyboard|mImeWindowVis)=(true|false|0x[0-9a-f]+)\b/gi)]
            .map(([,key,value]) => [key,value]));
          const file = path.join(output, 'android-' + label + '.png');
          assert.equal(await captureForeground(() => file), 'captured');
          fs.appendFileSync(path.join(output, 'groups.jsonl'), JSON.stringify({ ...source,
            label, root, launchId, port:corePort, host:host.pid, worker:workerIdentity.pid,
            emulator:android.pid, apk:androidState.firstProcess.apkPid, webRoot,
            indexSha256:sha(path.join(webRoot,'index.html')), show, result, state, inputShown, keyboard, imageSha256:sha(file),
          }) + '\n');
          continue;
        }
        if (reviewReadback && view === 'source') {
          checkpoint = 'paired-source-list';
          const library = await rpc(core, 'context.retention.list', {sessionId:groupId,memberId});
          assert.equal(library.items.length,0);
          assert(library.sources.some(s => s.sourceRef === sourceRef));
          checkpoint = 'paired-source-navigation';
          const show = {target:'group',id:groupId,memberId,sourceRef};
          const result = await rpc(core,'workspace.show',show);
          assert.equal(result.requested,true);
          checkpoint = 'paired-source-capture';
          await delay(2300);
          const file = path.join(output, 'android-' + label + '.png');
          assert.equal(await captureForeground(() => file), 'captured');
          fs.appendFileSync(path.join(output,'groups.jsonl'), JSON.stringify({ ...source,
            label,root,launchId,port:corePort,host:host.pid,worker:workerIdentity.pid,
            emulator:android.pid,apk:androidState.firstProcess.apkPid,webRoot,
            indexSha256:sha(path.join(webRoot,'index.html')),show,result,retained:library.items.length,
            imageSha256:sha(file),
          })+'\n');
          continue;
        }
        if (view === 'compactionTemplate') {
          const {compactionPreview} = await rpc(core, 'template.list', {compactionPreview:{name:templateName}});
          assert.equal(compactionPreview.version, templateVersion);
          const show = {target:'compactionTemplate', id:templateName};
          const result = await rpc(core, 'workspace.show', show);
          assert.equal(result.requested, true);
          await delay(2000);
          const file = path.join(output, 'android-' + label + '.png');
          assert.equal(await captureForeground(() => file), 'captured');
          fs.appendFileSync(path.join(output, 'groups.jsonl'), JSON.stringify({ ...source,
            label, root, launchId, port:corePort, host:host.pid, worker:workerIdentity.pid,
            emulator:android.pid, apk:androidState.firstProcess.apkPid, webRoot,
            indexSha256:sha(path.join(webRoot,'index.html')), templateVersion, show, result, imageSha256:sha(file),
          }) + '\n');
          continue;
        }
        if (view === 'sessionList') {
          // The paired app starts on the list. Read the same core before any navigation.
          assert.equal(rows[0].view, 'sessionList');
          assert.equal(label, rows[0].label);
          const {sessions} = await rpc(core, 'session.list', {});
          assert(parentGroupId && sessions.some(s => s.id === parentGroupId));
          assert.equal(sessions.find(s => s.id === groupId)?.parentGroupId, parentGroupId);
          await delay(2000);
          const file = path.join(output, 'android-' + label + '.png');
          assert.equal(await captureForeground(() => file), 'captured');
          fs.writeFileSync(path.join(output, 'groups.jsonl'), JSON.stringify({ ...source,
            label, root, launchId, port:corePort, host:host.pid, worker:workerIdentity.pid,
            emulator:android.pid, apk:androidState.firstProcess.apkPid, webRoot,
            indexSha256:sha(path.join(webRoot,'index.html')), method:'session.list',
            groupId, parentGroupId, imageSha256:sha(file),
          }) + '\n', {flag:'wx'});
          continue;
        }
        if (view === 'roster') {
          // Newly created groups have no task receipt. Match the desktop CLI roster
          // before navigating, without sending a message to trigger a model.
          const {groups} = await rpc(core, 'group.list', {});
          const group = groups.find(g => g.id === groupId);
          assert(group && roster && roster.memberIds.length > 0);
          const actual = {title:group.title, owner:group.ownerMemberId,
            memberIds:group.members.filter(m => m.removedAt == null).map(m => m.id).sort()};
          // Negative invitations must not be hidden by the active-only roster filter.
          if (Object.hasOwn(roster, 'removedMemberIds')) {
            actual.removedMemberIds = group.members.filter(m => m.removedAt != null).map(m => m.id).sort();
          }
          assert.deepEqual(actual, roster);
        } else {
          const task = await rpc(core, 'group.task.get', {groupId, clientSendId});
          assert.deepEqual([task.groupId, task.clientSendId, task.userSeq, task.status, task.stopReason],
            [groupId, clientSendId, userSeq, status, stopReason]);
        }
        const show = {target:'group', id:groupId};
        if (usageReadback) {
          assert(memberId && usage?.attemptId);
          const {snapshot, lastUsage, recentCompactions} = await rpc(core, 'group.view', {groupId, memberId});
          assert.equal(snapshot, null);
          for (const [key, expected] of Object.entries(usage)) assert.equal(lastUsage[key], expected, key);
          if (versions) assert.deepEqual(recentCompactions.map(c => c.version), versions);
          show.memberId = memberId;
        }
        const result = await rpc(core, 'workspace.show', show);
        assert.equal(result.requested, true);
        await delay(2000);
        const file = path.join(output, 'android-' + label + '.png');
        assert.equal(await captureForeground(() => file), 'captured');
        fs.appendFileSync(path.join(output, 'groups.jsonl'), JSON.stringify({ ...source,
          label, root, launchId, port:corePort, host:host.pid, worker:workerIdentity.pid,
          emulator:android.pid, apk:androidState.firstProcess.apkPid, webRoot, indexSha256:sha(path.join(webRoot,'index.html')),
          groupId, clientSendId, userSeq, status, stopReason, show, result, usage, versions, roster, imageSha256:sha(file),
        }) + '\n');
      }
      assert.deepEqual(missedEditors, [], 'Editor or focus not observed, see groups.jsonl and screenshots');
    } else if (adbReadback) {
      checkpoint = 'paired-history-readback';
      const { readback } = await import('./android_history_readback.mjs');
      await readback({ cli, config, corePort, root, output, ownedEnv, adbCommand, captureForeground,
        foregroundState, inspectAndroidWindow, captureGate, manifest: sha(path.join(release,'release-manifest.json')),
        checkPriorGroup: !stage5, processes: { host: host.pid, worker: workerIdentity.pid, emulator: android.pid } });
    } else if (stage5 && !diagnosticsOnly) {
      checkpoint = 'stage5-paired-cli';
      await import('./stage5_paired.mjs').then(m => m.paired({ cli, release, root, corePort, output, ownedEnv, resumeFold }));
      checkpoint = 'stage5-android-session-list';
      await delay(2500);
      assert.equal(await captureForeground(() => path.join(output, 'android-group-list.png')), 'captured');
    } else if (stage4 && !diagnosticsOnly) {
      const single = combineSingle ? await stage2Readback() : null;
      checkpoint = 'stage4-paired-compaction';
      const { pairedFold } = await import('./stage4_paired_fold.mjs');
      const core = {url:'http://127.0.0.1:'+corePort,configPath:config,configDir:root,launchId,child:host,logPath:signalLog};
      const observe = event => fs.appendFileSync(path.join(output,'model-observations.jsonl'),JSON.stringify({ ...event, ...source })+'\n');
      const proof = await pairedFold(core, gatewayAcceptance(cli, release).call, { observe });
      assert(hostLog.includes('host_execution=v1 compaction_published'));
      const turn = proof.sends.at(-1);
      proof.turns = { A: { clientSendId:turn.clientSendId, triggerSeq:turn.userSeq } };
      proof.build = { manifestSha256:sha(path.join(release,'release-manifest.json')) };
      if (single) proof.single = single;
      fs.writeFileSync(path.join(output,'stage4-group.json'), JSON.stringify({ ...proof, ...source },null,2)+'\n',{flag:'wx'});
      checkpoint = 'stage4-android-session-list';
      await delay(2500);
      assert.equal(await captureForeground(() => path.join(output,'android-group-list.png')), 'captured');
    } else if (!diagnosticsOnly) await (stage3 ? groupReadback() : stage2Readback());
  } else {
    checkpoint = 'cli-readback-and-screenshot';
    const readback = spawnOwned(process.execPath,
      [path.join(repo, 'web/e2e/android_paired_cli_readback.mjs'), cli, reportName, '--unattended'],
      { stdio: 'inherit', env: { ...ownedEnv, ALIASAGENT_FIXTURE_ONLY: '1' } });
    const readbackExit = await new Promise((resolve, reject) => {
      readback.once('error', reject);
      readback.once('close', resolve);
    });
    assert.equal(readbackExit, 0, 'CLI write or Android screenshot collection failed');
    saveTransport();
  }
} catch (error) {
  const report = path.join(output, 'failure.json');
  fs.mkdirSync(output, {recursive: true});
  // Keep the process diagnostic private. Never publish raw request or device
  // data in the shareable report. The temporary directory survives cleanup.
  fs.writeFileSync(privateDiagnosticFile('failure-stack.log'), String(error.stack ?? error), {flag:'wx', mode:0o600});
  if (hostLog) {
    fs.writeFileSync(privateDiagnosticFile('host-stderr.log'), hostLog, {flag:'wx', mode:0o600});
    if (hostStartLog !== hostLog) {
      fs.writeFileSync(privateDiagnosticFile('host-start.log'), hostStartLog, {flag:'wx', mode:0o600});
    }
  }
  failedAt = failureClass(checkpoint, relayStats, androidState.afterLaunch, mobileUpgrade, readiness);
  fs.writeFileSync(report, JSON.stringify({...source, checkpoint, root, stage2, stage5, category: error.name, lastProbeError,
    assertion: /^Management CLI failed: [a-zA-Z.]+/.exec(error.message)?.[0],
    frame: error.stack?.split('\n').map(s=>s.match(/android_paired_acceptance[.]mjs:\d+:\d+/)?.[0]).find(Boolean),
    failureClass: failedAt, tlsCheck,
    privateHostLog: Boolean(hostLog),
    hostPid: host?.pid, workerPid: workerIdentity?.pid, emulatorPid: android?.pid,
    hostExitCode: host?.exitCode, readiness, relayStats, androidState,
    bindLogged: hostLog.includes('[rust-core] loopback bound'),
    readyLogged: hostLog.includes('[rust-core] worker ready'),
  }, null, 2));
  console.error(`Android acceptance failed at ${checkpoint}; ${report}`);
  process.exitCode = 1;
} finally {
  if (android?.pid) {
    try {
      if (apkLaunchAttempted) {
        const { state, pid } = await inspectAndroidWindow();
        androidState.beforeCleanup = { ...state, graphics: await inspectAndroidGraphics(pid) };
        androidState.apkLogs = await inspectAndroidLogs(pid ?? lastObservedApkPid);
        await observeNetwork();
        androidState.runtime = await collectRuntime({
          read: (...args) => adbCommand('shell', ...args),
          pid: androidState.firstProcess?.apkPid ?? lastObservedApkPid,
          launchAtMs: androidState.launchAtMs, packageName,
          save: (name, text) => fs.writeFileSync(privateDiagnosticFile(name), text, { flag: 'wx', mode: 0o600 }),
        }).catch(() => ({ state: 'collection-failed' }));
      }
      if (process.exitCode === 1 && apkLaunchAttempted) {
        const pid = androidState.beforeCleanup.apkPid;
        foregroundDiagnostics.beforeFailureCleanup = pid
          ? await captureForeground(null, pid) : 'apk-pid-not-confirmed';
      }
      if (await ownsEmulator(android) && (await adbCommand('emu', 'avd', 'name')).split('\n')[0].trim() === avd) {
        const consolePid = await consoleOwner();
        const process = consolePid && await processRow(consolePid);
        androidState.emulator = { launcher:android.pid, consolePid, parent:process?.ParentProcessId };
        await adbCommand('emu', 'kill');
        await until(async () => !await connected(consolePort), 20000, 'Owned 5558 did not exit');
        if (process) await until(async () =>
          (await processRow(consolePid))?.CreationDate !== process.CreationDate, 20000, 'Owned emulator still running');
        // QEMU can leave short-lived emulator.exe helpers behind the console.
        // Wait for this SDK image to drain without signalling other processes.
        await until(async () => {
          const paths = await check(ps, ['-NoProfile', '-NonInteractive', '-Command',
            `(Get-CimInstance Win32_Process -Filter "Name='emulator.exe'").ExecutablePath`]);
          return !paths.split(/\r?\n/).some(file => file && samePath(file, emulator));
        }, 45000, 'Emulator helpers still active');
        androidState.emulator.exited = true;
      } else if (running(android)) android.kill();
    } catch { failures.push('Verify only the just-started Android fixture has exited'); }
  }
  if (running(host)) {
    try {
      const ping = await call('call', 'core.ping', '--empty');
      assert.equal(ping.launchId, launchId);
      assert.equal((await call('call', 'core.shutdown', '--empty')).ok, true);
      await until(() => !running(host), 15000, 'Owned core did not exit');
      assert.equal(host.exitCode, 0, 'Owned core failed normal shutdown');
    } catch {
      failures.push('Owned core did not confirm normal shutdown');
      if (running(host)) {
        try {
          await check(path.join(process.env.SystemRoot, 'System32', 'taskkill.exe'),
            ['/PID', String(host.pid), '/T', '/F']);
          await until(() => !running(host), 5000, 'Forced stop did not release the owned host');
        } catch { failures.push('The just-started host needs cleanup verification'); }
      }
    }
  }
  if (workerIdentity) {
    try {
      const row = await processRow(workerIdentity.pid);
      if (row?.CreationDate === workerIdentity.CreationDate && row.ParentProcessId === host.pid &&
          samePath(row.ExecutablePath, worker)) {
        failures.push('The owned worker survived host exit and required cleanup');
        process.kill(workerIdentity.pid);
        await until(async () => (await processRow(workerIdentity.pid))?.CreationDate !== workerIdentity.CreationDate,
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
  if (fs.existsSync(path.join(output, 'result.json')) || (stage2 && (host || android))) {
    fs.writeFileSync(path.join(output, 'cleanup.json'), JSON.stringify({ ...source,
      confirmed: failures.length === 0, failures, foregroundDiagnostics, androidState, relayStats, failureClass: failedAt,
    }, null, 2) + '\n', { flag: 'wx' });
  }
  if (failures.length) throw new Error(failures.join('. '));
}
