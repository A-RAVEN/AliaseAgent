import assert from 'node:assert/strict';
import { fixtureHostname as hostname, temporaryCertificates } from './mobile_fixture_tls.mjs';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import https from 'node:https';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import tls from 'node:tls';
import WebSocket from 'ws';
import { log, nativeCommand, Rpc, startRealCore, waitFor } from './real_core.mjs';

const argv = process.argv.slice(2);
assert([2, 4].includes(argv.length),
  'Usage: node web/e2e/paired_mobile_persistence.mjs <host.exe> <fixture-worker.exe> [previous-host.exe previous-fixture-worker.exe]');
const [host, worker, previousHost = host, previousWorker = worker] = argv.map(file => fs.realpathSync.native(file));
const fixturePort = 19466;
const temporaryParent = fs.realpathSync.native(os.tmpdir());
const scratch = fs.mkdtempSync(path.join(temporaryParent, 'aliasagent-mobile-persistence-'));
const tempPrefix = 'aliasagent-mobile-persistence-core-';
const coreCommand = nativeCommand(host, worker);
const sockets = new Set();
let core, savedRoot, front, origin, cert;
let healthChecks = 0;

async function startTls() {
  const material = temporaryCertificates(scratch);
  cert = material.ca;
  front = tls.createServer({ cert: material.cert, key: material.key }, (client) => {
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
    front.listen(fixturePort, '127.0.0.1', resolve);
  });
  const tlsPort = front.address().port;
  origin = 'https://' + hostname;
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
    const req = https.request({host: '127.0.0.1', port: fixturePort, path: pathname, servername: hostname,
      ca: cert, method: 'POST', agent: false, headers: { Host: hostname, Origin: origin, ...(cookie && { Cookie: cookie }) },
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
  const ws = new WebSocket('wss://127.0.0.1:' + fixturePort + '/ws', {
    ca: cert, servername: hostname, origin, headers: { Host: hostname, Cookie: cookie }, handshakeTimeout: 5000,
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

async function waitForOrigin(label) {
  await waitFor(async () => {
    const status = await localControl('status');
    return status.enabled && status.origin === origin && status.state === '公网入口已就绪';
  }, label, 12000);
}

let rollbackStep;
function prepareConfig(tlsPort) {
  return (configPath) => {
    const root = path.dirname(configPath);
    fs.writeFileSync(path.join(root, 'mobile-fixture.json'), JSON.stringify({ origin, tlsPort }));
    fs.writeFileSync(path.join(root, 'mobile-fixture-ca.pem'), cert);
  };
}

async function checkSourceRollback(tlsPort) {
  const previous = nativeCommand(previousHost, previousWorker);
  const distinct = previousHost !== host || previousWorker !== worker;
  const phases = [['previous', previous], ['candidate', coreCommand]];
  if (distinct) phases.push(['rollback', previous]);
  const hashes = Object.fromEntries(Object.entries({host, worker, previousHost, previousWorker})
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
      assert.notEqual(workerPid, core.child.pid);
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
    const last = phase === phases.at(-1)[0];
    await core.stop({keepData: !last});
    assert.equal(core.child.exitCode, 0);
    assert.throws(() => process.kill(workerPid, 0), {code: 'ESRCH'});
    rows.push({phase, healthVerified: true, sameDevice: true, desktopSessionRead: true,
      ...(phase === 'previous' ? {issued: 204} : {previousSessionDenied: 401, renewed: 204}),
      cleanExit: true});
    core = null;
    if (last) savedRoot = null;
  }
  log(distinct ? 'source-fixture paired rollback' : 'paired restart', {scope: 'Rust hosts with isolated native TLS workers',
    hashes, rows});
}

// Expiry uses the native auth unit test's controlled clock. This probe
// covers the real credential store and expiry of sessions across restarts.
try {
  await checkSourceRollback(await startTls());
} catch (error) {
  console.error('Native fixture credential persistence failed:', rollbackStep ?? 'tls-setup', error.name);
  process.exitCode = 1;
} finally {
  if (core) await core.stop();
  for (const socket of sockets) socket.destroy();
  front?.close();
  assert.equal(path.dirname(fs.realpathSync.native(scratch)), temporaryParent);
  fs.rmSync(scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
