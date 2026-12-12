import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import https from 'node:https';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import tls from 'node:tls';
import WebSocket from 'ws';
import { log, Rpc, startRealCore, waitFor } from './real_core.mjs';

const argv = process.argv.slice(2);
const releaseRollback = argv[0] === '--previous-source-rollback';
if (releaseRollback) argv.shift();
assert.equal(argv.length, releaseRollback ? 5 : 3,
  'Usage: node web/e2e/paired_mobile_persistence.mjs [--previous-source-rollback] <host.exe> <dartvm.exe> <fixture-worker.dill> [previous-vm.exe previous-source-fixture.dill]');
const [host, vm, worker] = argv.map((file) => fs.realpathSync.native(file));
const [previousVm, previousWorker] = argv.slice(3).map((file) => fs.realpathSync.native(file));
const temporaryParent = fs.realpathSync.native(os.tmpdir());
const scratch = fs.mkdtempSync(path.join(temporaryParent, 'aliasagent-mobile-persistence-'));
const tempPrefix = 'aliasagent-mobile-persistence-core-';
const coreCommand = { executable: host, args: ['--worker', vm, `--worker-arg=${worker}`] };
const sockets = new Set();
let core, savedRoot, front, origin, cert;
let healthChecks = 0;

async function startTls() {
  execFileSync(process.env.OPENSSL_EXE || 'C:/Program Files/Git/usr/bin/openssl.exe', [
    'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=127.0.0.1',
    '-addext', 'subjectAltName=IP:127.0.0.1', '-keyout', 'test.key', '-out', 'test.crt',
  ], { cwd: scratch, stdio: 'ignore', windowsHide: true });
  cert = fs.readFileSync(path.join(scratch, 'test.crt'));
  front = tls.createServer({ cert, key: fs.readFileSync(path.join(scratch, 'test.key')) }, (client) => {
    const portFile = core && path.join(core.configDir, 'mobile-fixture-port');
    const port = portFile && fs.existsSync(portFile) ? Number(fs.readFileSync(portFile, 'utf8')) : 0;
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      client.destroy();
      return;
    }
    const upstream = net.connect(port, '127.0.0.1');
    let prelude = '';
    const observe = (buffer) => {
      prelude += buffer.subarray(0, 1024).toString('ascii');
      if (!prelude.includes('\r\n') && prelude.length < 1024) return;
      client.off('data', observe);
      if (prelude.startsWith('GET /mobile-health HTTP/')) healthChecks++;
    };
    client.on('data', observe);
    for (const [socket, peer] of [[client, upstream], [upstream, client]]) {
      sockets.add(socket);
      socket.on('error', () => peer.destroy());
      socket.once('close', () => { sockets.delete(socket); peer.destroy(); });
    }
    client.pipe(upstream).pipe(client);
  });
  await new Promise((resolve, reject) => {
    front.once('error', reject);
    front.listen(0, '127.0.0.1', resolve);
  });
  const tlsPort = front.address().port;
  origin = `https://127.0.0.1:${tlsPort}`;
  return tlsPort;
}

async function localControl(action) {
  const result = await fetch(new URL('/mobile-control/' + action, core.url), {
    method: 'POST', headers: { Origin: core.url, 'Content-Type': 'application/json' },
    body: '{}', signal: AbortSignal.timeout(5000),
  });
  assert.equal(result.status, 200, `Desktop mobile control ${action}`);
  return result.json();
}

function post(pathname, body, cookie) {
  return new Promise((resolve, reject) => {
    const req = https.request(new URL(pathname, origin), {
      ca: cert, method: 'POST', agent: false, headers: { Origin: origin, ...(cookie && { Cookie: cookie }) },
    }, (res) => {
      res.on('error', () => reject(new Error('TLS fixture response interrupted')));
      res.on('end', () => resolve({ status: res.statusCode, cookies: res.headers['set-cookie'] ?? [] }));
      res.resume();
    });
    req.on('error', () => reject(new Error('TLS fixture request failed')));
    req.setTimeout(5000, () => req.destroy());
    req.end(body);
  });
}

function extractCookie(response, name) {
  const matches = response.cookies.filter((value) => value.startsWith(name + '='));
  assert.equal(matches.length, 1, `Expected one ${name} cookie`);
  return matches[0].split(';', 1)[0];
}

async function pair() {
  const invitation = new URL((await localControl('pair')).url);
  assert.ok(invitation.origin === origin && invitation.pathname === '/pair' && invitation.hash.length > 1);
  const grant = await post('/pair/exchange', invitation.hash.slice(1));
  assert.equal(grant.status, 204);
  return { session: extractCookie(grant, '__Host-aa_session'), device: extractCookie(grant, '__Host-aa_device') };
}

async function renew(device) {
  const grant = await post('/pair/renew', '', device);
  assert.equal(grant.status, 204);
  assert.equal(grant.cookies.length, 1);
  return extractCookie(grant, '__Host-aa_session');
}

function mobileSocket(cookie) {
  const ws = new WebSocket(origin.replace(/^https:/, 'wss:') + '/ws', {
    ca: cert, origin, headers: { Cookie: cookie }, handshakeTimeout: 5000,
  });
  return new Promise((resolve, reject) => {
    ws.once('open', () => resolve(new Rpc(ws)));
    ws.once('error', () => reject(new Error('Paired WS handshake failed')));
    ws.once('unexpected-response', (_, res) => {
      res.resume();
      ws.terminate();
      reject(Object.assign(new Error('Paired WS upgrade refused'), { status: res.statusCode }));
    });
  });
}

function advanceClock(minutes) {
  const file = path.join(core.configDir, 'mobile-fixture-clock-offset-ms');
  const pending = file + '.pending';
  fs.writeFileSync(pending, String(minutes * 60000));
  fs.renameSync(pending, file);
}

async function waitForOrigin(label) {
  await waitFor(async () => {
    const status = await localControl('status');
    return status.enabled && status.origin === origin && status.state === '公网入口已就绪';
  }, label, 12000);
}

let expired, unaffected, resumed;
let rollbackStep;
function prepareConfig(tlsPort) {
  return (configPath) => {
    const root = path.dirname(configPath);
    fs.writeFileSync(path.join(root, 'mobile-fixture.json'), JSON.stringify({ origin, tlsPort }));
    fs.writeFileSync(path.join(root, 'mobile-fixture-ca.pem'), cert);
  };
}

async function checkSourceRollback(tlsPort) {
  const previous = { executable: previousVm, args: [previousWorker] };
  const phases = [['previous', previous], ['candidate', coreCommand], ['rollback', previous]];
  const hashes = Object.fromEntries(Object.entries({host, vm, worker, previousVm, previousWorker})
    .map(([key, file]) => [key, createHash('sha256').update(fs.readFileSync(file)).digest('hex')]));
  const rows = [];
  let device, lastSession, sessionId, deviceIds, lastLaunch;
  const title = 'Synthetic same-root mobile rollback';
  for (const [phase, command] of phases) {
    rollbackStep = phase + '.start';
    const beforeHealth = healthChecks;
    core = await startRealCore({tempPrefix, coreCommand: command, restartRoot: savedRoot,
      prepareConfig: prepareConfig(tlsPort)});
    assert.notEqual(core.launchId, lastLaunch);
    lastLaunch = core.launchId;
    if (phase === 'previous') {
      await localControl('enable');
    } else {
      assert.equal(core.tempRoot, savedRoot);
    }
    rollbackStep = phase + '.health';
    await waitForOrigin(`${phase} health attestation`);
    assert(healthChecks > beforeHealth, 'Missing health request for this process');
    const desktop = await Rpc.connect(core.wsUrl);
    let workerPid;
    try {
      workerPid = (await desktop.request('core.ping')).pid;
      assert(Number.isSafeInteger(workerPid) && workerPid > 0);
      assert.equal(workerPid === core.child.pid, phase !== 'candidate');
      if (phase === 'previous') {
        sessionId = (await desktop.request('session.create', {title, agentType: 'general'})).session.id;
      }
    } finally {
      desktop.close();
    }
    rollbackStep = phase + '.credentials';
    if (phase === 'previous') {
      ({device, session: lastSession} = await pair());
      deviceIds = (await localControl('status')).devices.map(({id}) => id);
      assert.equal(deviceIds.length, 1);
    } else {
      assert.deepEqual((await localControl('status')).devices.map(({id}) => id), deviceIds);
      await assert.rejects(mobileSocket(lastSession), (error) => error.status === 401);
      const renewed = await renew(device);
      assert(renewed !== lastSession, 'Previous session was reused');
      lastSession = renewed;
    }
    rollbackStep = phase + '.mobile-read';
    const mobile = await mobileSocket(lastSession);
    try {
      const result = await mobile.request('session.list');
      assert.equal(result.sessions.find(({id}) => id === sessionId)?.title, title);
    } finally {
      mobile.close();
    }
    const persisted = fs.readFileSync(path.join(core.configDir, 'mobile-access', 'devices.json'), 'utf8');
    for (const cookie of [device, lastSession]) {
      assert(!persisted.includes(cookie.split('=', 2)[1]), 'Device store contains a raw credential');
    }
    savedRoot = core.tempRoot;
    rollbackStep = phase + '.shutdown';
    await core.stop({keepData: phase !== 'rollback'});
    assert.equal(core.child.exitCode, 0);
    assert.throws(() => process.kill(workerPid, 0), {code: 'ESRCH'});
    rows.push({phase, healthVerified: true, sameDevice: true, desktopSessionRead: true,
      ...(phase === 'previous' ? {issued: 204} : {previousSessionDenied: 401, renewed: 204}),
      cleanExit: true});
    core = null;
    if (phase === 'rollback') savedRoot = null;
  }
  log('source-fixture paired rollback', {scope: 'previous source + candidate transport, test-only TLS fixture',
    hashes, rows});
}

async function checkSessionExpiry(tlsPort) {
  core = await startRealCore({ tempPrefix, coreCommand, prepareConfig: prepareConfig(tlsPort) });
  await localControl('enable');
  await waitForOrigin('initial TLS health verification');
  const deviceA = await pair();
  const deviceB = await pair();
  const oldRoot = core.configDir;
  const firstLaunch = core.launchId;
  const desktopRpc = await Rpc.connect(core.wsUrl);
  let firstWorker;
  try {
    firstWorker = (await desktopRpc.request('core.ping')).pid;
    assert.ok(Number.isSafeInteger(firstWorker) && firstWorker > 0 && firstWorker !== core.child.pid);
  } finally {
    desktopRpc.close();
  }
  const firstHealth = healthChecks;
  const priorDevices = (await localControl('status')).devices.map(({ id }) => id).sort();
  assert.equal(priorDevices.length, 2);
  const persisted = fs.readFileSync(path.join(oldRoot, 'mobile-access', 'devices.json'), 'utf8');
  for (const { device, session } of [deviceA, deviceB]) {
    for (const cookie of [device, session]) {
      assert.ok(!persisted.includes(cookie.slice(cookie.indexOf('=') + 1)), 'Persistence leaked a raw device credential');
    }
  }

  savedRoot = core.tempRoot;
  await core.stop({ keepData: true });
  assert.equal(core.child.exitCode, 0, 'The entire Rust host must exit normally');
  assert.throws(() => process.kill(firstWorker, 0), { code: 'ESRCH' }, 'The old Dart worker must exit');
  assert.ok(!fs.existsSync(path.join(oldRoot, 'mobile-fixture-port')));
  core = await startRealCore({ tempPrefix, coreCommand, restartRoot: savedRoot });
  assert.ok(core.launchId !== firstLaunch);
  assert.equal(core.configDir, oldRoot);
  await waitForOrigin('same-root mobile TLS health verification after restart');
  assert.ok(healthChecks > firstHealth, 'No fresh health challenge after restart');
  assert.deepEqual((await localControl('status')).devices.map(({ id }) => id).sort(), priorDevices);
  for (const { session } of [deviceA, deviceB]) {
    await assert.rejects(mobileSocket(session), (error) => error.status === 401);
  }

  const initialSession = await renew(deviceA.device);
  assert.ok(initialSession !== deviceA.session, 'Renewal reused the pre-restart session');
  expired = await mobileSocket(initialSession);
  const firstDevice = await expired.request('core.ping');
  assert.ok(firstDevice.ok);
  advanceClock(15);
  unaffected = await mobileSocket(await renew(deviceB.device));
  const secondDevice = await unaffected.request('core.ping');
  assert.ok(secondDevice.ok && secondDevice.dataRoot !== firstDevice.dataRoot);

  let closeCode;
  expired.socket.once('close', (code) => { closeCode = code; });
  advanceClock(31);
  await waitFor(() => closeCode !== undefined, 'first device session expiry', 9000);
  assert.equal(closeCode, 4001);
  assert.equal((await unaffected.request('core.ping')).dataRoot, secondDevice.dataRoot);
  await assert.rejects(mobileSocket(initialSession), (error) => error.status === 401);
  resumed = await mobileSocket(await renew(deviceA.device));
  assert.equal((await resumed.request('core.ping')).dataRoot, firstDevice.dataRoot);
  log('mobile persistence and session expiry', {
    sameDataRoot: true, oldProcessesExited: true, restartHealthChecks: healthChecks - firstHealth, beforeRestartDevices: priorDevices.length,
    desktopRestored: true, previousSessionDenied: 401, persistentDeviceRenewed: true,
    expiredCloseCode: closeCode, otherDeviceUnaffected: true, expiredDeviceReconnected: true,
    credentialFileContainsRawSecrets: false,
  });
}

try {
  const tlsPort = await startTls();
  if (releaseRollback) {
    await checkSourceRollback(tlsPort);
  } else {
    await checkSessionExpiry(tlsPort);
  }
} catch (error) {
  if (releaseRollback) {
    console.error('Source-fixture paired rollback failed:', rollbackStep ?? 'tls-setup', error.name);
  } else {
    console.error(String(error.message).replace(/__Host-aa_[\w-]+=[\w-]+/g, '[redacted credential]'));
  }
  process.exitCode = 1;
} finally {
  expired?.close();
  unaffected?.close();
  resumed?.close();
  if (core) await core.stop();
  for (const socket of sockets) socket.destroy();
  front?.close();
  assert.equal(path.dirname(fs.realpathSync.native(scratch)), temporaryParent);
  fs.rmSync(scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
