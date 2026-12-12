import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import tls from 'node:tls';
import { setTimeout as sleep } from 'node:timers/promises';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import WebSocket from 'ws';
import { sendFixtureChat } from './provider_catalog_chat.mjs';
import { createFaultController, createFaultRelay, createSendFaults } from './paired_mobile_fault_relay.mjs';
import { startShellPairedFixture } from './shell_paired_fixture.mjs';
import {
  findDart, insertMessageRow, insertSessionRow, log, openTempDb, REPO_ROOT,
  Rpc, startRealCore, waitFor,
} from './real_core.mjs';

const wizardArg = process.argv.find((arg) => arg.startsWith('--wizard-fixture='));
const faultArg = process.argv.find((arg) => arg.startsWith('--fault-fixture='));
const wizard = Boolean(wizardArg);
const androidSendFaults = process.argv.includes('--android-send-faults');
const shellLiveness = process.argv.includes('--shell-liveness');
const groupRecovery = process.argv.includes('--group-recovery') || shellLiveness;
const httpIdleProbe = process.argv.includes('--http-idle-probe');
const groupAppendGui = process.argv.includes('--group-append-gui');
assert.ok(!groupAppendGui || faultArg && !groupRecovery,
  'Group append GUI fixture requires a dedicated fault fixture port');
const desktopCloseProbe = process.argv.includes('--desktop-close-probe');
assert.ok(!desktopCloseProbe || faultArg && !androidSendFaults,
  'Desktop close probe requires its own fault fixture port');
assert.ok(!androidSendFaults || faultArg, 'Android send faults require a dedicated fault fixture port');
const faults = faultArg ? createFaultController() : null;
assert.ok(!(wizard && faults), 'Choose either the wizard or the fault fixture');
const gui = wizard || faults || process.argv.includes('--gui-fixture');
const guiPort = wizardArg || faultArg ? Number((wizardArg ?? faultArg).split('=')[1]) : 19443;
assert.ok(Number.isInteger(guiPort) && guiPort > 1024 && guiPort <= 65535, 'Invalid isolated wizard TLS port');
const targets = process.argv.slice(2).filter((arg) => arg !== '--gui-fixture' && arg !== wizardArg && arg !== faultArg && arg !== '--android-send-faults' && arg !== '--desktop-close-probe' && arg !== '--group-recovery' && arg !== '--group-append-gui' && arg !== '--http-idle-probe' && arg !== '--shell-liveness');
assert.ok(targets.length === 0 || targets.length === 3,
  'Usage: node web/e2e/paired_mobile_transport.mjs [--gui-fixture|--wizard-fixture=<tls-port>|--fault-fixture=<tls-port>] [--android-send-faults|--desktop-close-probe|--group-recovery|--group-append-gui|--http-idle-probe] [<host.exe> <dartvm.exe> <fixture-worker.dill>]');
const rust = targets.length === 3;
const shellPort = Number(process.env.ALIASAGENT_1D_SHELL_PORT ?? 55265);
assert.ok(!shellLiveness || (rust && !gui && process.env.ALIASAGENT_1D_FIXTURE_SHELL &&
  process.env.ALIASAGENT_1D_RELEASE_CLI && Number.isInteger(shellPort) && shellPort > 1024 && shellPort <= 65535),
  '--shell-liveness requires host/VM/fixture worker plus ALIASAGENT_1D_FIXTURE_SHELL and ALIASAGENT_1D_RELEASE_CLI');
assert.ok(!httpIdleProbe || (rust && !gui && !groupRecovery),
  '--http-idle-probe requires the Rust candidate and runs independently of GUI and group recovery');
const [host, vm, worker] = targets.map((file) => fs.realpathSync.native(file));
const dart = shellLiveness ? undefined : findDart();
const fixture = 'test/fixtures/mobile_transport_worker.dart';
const emulatorHost = 'aliasagent-fixture.cpolar.cn';
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-paired-transport-'));
const imageBytes = fs.readFileSync(path.join(REPO_ROOT, 'assets/brand/alias-agent-icon-256.png'));
const imageHash = createHash('sha256').update(imageBytes).digest('hex');
const reviewReads = new Map();
const groupReview = {
  filename: 'qa-group-review.txt',
  expectedText: 'QA_GROUP_REVIEW_REAL_READ',
  onRead(tag) {
    reviewReads.set(tag, (reviewReads.get(tag) ?? 0) + 1);
    console.log(`Group review tool requests for ${tag}: ${reviewReads.get(tag)}`);
  },
};
const imageId = `img_${randomUUID()}`;
const imageSession = 'mobile-fixture-image';
const responseText = '已完成配对移动传输核验';
const memberName = '值班成员';
const providerGate = Promise.withResolvers();
const sockets = new Set();
let core, front, gateway, qrServer, publicOrigin, ca, memberCalls = 0, realHealthChecks = 0;
let mobileNetworkPaused = false;
let desktopRelay, mobileRelay, mobileRelayPort, closeProbe;
let closeProbeRun = 0;

function lookupLoopback(_, options, callback) {
  if (options.all) callback(null, [{ address: '127.0.0.1', family: 4 }]);
  else callback(null, '127.0.0.1', 4);
}

function pairedPort() {
  const file = core && path.join(core.configDir, 'mobile-fixture-port');
  return file && fs.existsSync(file) ? Number(fs.readFileSync(file, 'utf8')) : 0;
}

function listen(server, port = 0) {
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve(server.address().port));
  });
}

function certificates() {
  if (gui) {
    const supplied = process.env.ALIASAGENT_ANDROID_FIXTURE_TLS;
    assert.ok(supplied && path.isAbsolute(supplied), 'GUI fixture requires a pre-provisioned Android fixture TLS directory');
    return {
      cert: fs.readFileSync(path.join(supplied, 'fixture.crt')),
      key: fs.readFileSync(path.join(supplied, 'fixture.key')),
      ca: fs.readFileSync(path.join(supplied, 'ca.crt')),
    };
  }
  const tool = process.env.OPENSSL_EXE || 'C:/Program Files/Git/usr/bin/openssl.exe';
  const keyPath = path.join(scratch, 'test.key');
  const crtPath = path.join(scratch, 'test.crt');
  execFileSync(tool, ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
    '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1',
    '-keyout', keyPath, '-out', crtPath], { stdio: 'ignore', windowsHide: true });
  const cert = fs.readFileSync(crtPath);
  return { cert, key: fs.readFileSync(keyPath), ca: cert };
}

async function startTls() {
  const material = certificates();
  ca = material.ca;
  front = tls.createServer({ cert: material.cert, key: material.key }, (client) => {
    const port = mobileRelayPort ?? pairedPort();
    if (mobileNetworkPaused || !Number.isInteger(port) || port < 1 || port > 65535) {
      client.destroy();
      return;
    }
    sockets.add(client);
    const upstream = net.connect(port, '127.0.0.1');
    sockets.add(upstream);
    let prelude = '';
    const observe = (buffer) => {
      prelude += buffer.subarray(0, 1024).toString('ascii');
      if (!prelude.includes('\r\n') && prelude.length < 1024) return;
      client.off('data', observe);
      if (prelude.startsWith('GET /mobile-health HTTP/')) realHealthChecks++;
    };
    client.on('data', observe);
    for (const [current, other] of [[client, upstream], [upstream, client]]) {
      current.on('error', () => other.destroy());
      current.once('close', () => { sockets.delete(current); other.destroy(); });
    }
    client.pipe(upstream).pipe(client);
  });
  const tlsPort = await listen(front, gui ? guiPort : 0);
  publicOrigin = gui ? `https://${emulatorHost}` : `https://127.0.0.1:${tlsPort}`;
  return tlsPort;
}

function assignedMembers({ system, messages }) {
  const prompt = Array.isArray(system) ? system.map(({ text }) => text).join('\n') : system ?? '';
  const roster = prompt.match(/^本群成员：([^\n]+?)。你是「([^\n]+?)」。$/m);
  const names = roster?.[1].split('、') ?? [];
  if (!names.includes(memberName) || roster[2] === memberName) return [];
  const textBlocks = (message) => typeof message.content === 'string' ? [message.content] :
    (message.content ?? []).filter(({ type }) => type === 'text').map(({ text }) => text);
  // Another member's public delivery is projected as a user message with an
  // attribution prefix. Find the latest actual user turn so an earlier reply
  // does not prevent this group from handling the next request.
  const userTurn = messages.findLastIndex((message) => message.role === 'user' &&
    textBlocks(message).some((text) => !names.some((name) => text.startsWith(`${name} 说：`))));
  const delivered = messages.slice(userTurn + 1).some((message) => textBlocks(message)
    .includes(`${memberName} 说：${responseText}`));
  return userTurn < 0 || delivered ? [] : [memberName];
}

async function startProvider() {
  gateway = http.createServer(async (request, response) => {
    if (request.method !== 'POST' || request.url !== '/v1/messages') {
      response.writeHead(404).end();
      return;
    }
    if (groupRecovery) {
      await sendFixtureChat(request, response, 'e2e-model', { groupReview });
      return;
    }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks));
    if (groupAppendGui) {
      const system = typeof body.system === 'string' ? body.system :
        (body.system ?? []).map(({ text }) => text).join('\n');
      const count = token => system.split(token).length - 1;
      const position = ['QA_G12_ROLE', 'QA_G12_FRAGMENT', 'QA_G12_NOTICE', 'QA_G12_PRIVATE']
        .map(token => system.indexOf(token));
      log('G12 outgoing system', {
        old: count('QA_G12_APPEND_OLD'),
        revised: count('QA_G12_APPEND_NEW'),
        role: count('QA_G12_ROLE'),
        fragment: count('QA_G12_FRAGMENT'),
        announcement: count('QA_G12_NOTICE'),
        privateNotes: count('QA_G12_PRIVATE'),
        materialOrder: position.every((value, index) => value >= 0 &&
          (index === 0 || value > position[index - 1])),
      });
    }
    const tools = new Set(body.tools?.map(({ name }) => name));
    let tool;
    if (tools.has('group_route')) {
      tool = { name: 'group_route', input: { pass: true, message: '', members: assignedMembers(body) } };
    } else if (tools.has('group_react')) {
      memberCalls++;
      if (!gui) await providerGate.promise;
      tool = { name: 'group_react', input: { pass: false, message: responseText } };
    }
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    const event = (type, value) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...value })}\n\n`);
    event('message_start', { message: { id: 'fixture-reply', role: 'assistant', model: 'e2e-model',
      type: 'message', content: [], usage: { input_tokens: 10, output_tokens: 0 } } });
    event('content_block_start', { index: 0, content_block: tool
      ? { type: 'tool_use', id: 'fixture-' + tool.name, name: tool.name, input: {} }
      : { type: 'text', text: '' } });
    event('content_block_delta', { index: 0, delta: tool
      ? { type: 'input_json_delta', partial_json: JSON.stringify(tool.input) }
      : { type: 'text_delta', text: responseText } });
    event('content_block_stop', { index: 0 });
    event('message_delta', { delta: { stop_reason: tool ? 'tool_use' : 'end_turn' }, usage: { output_tokens: 5 } });
    event('message_stop', {});
    response.end();
  });
  return `http://127.0.0.1:${await listen(gateway)}`;
}

function request(origin, route, { method = 'GET', headers, body } = {}) {
  return new Promise((resolve, reject) => {
    const address = new URL(route, origin);
    const client = address.protocol === 'https:' ? https : http;
    const checkServerIdentity = (_, certificate) => tls.checkServerIdentity(address.hostname, certificate);
    const localTls = gui && address.origin === publicOrigin
      ? { port: guiPort, lookup: lookupLoopback, headers: { Host: address.host, ...headers } }
      : {};
    const req = client.request(address, { method, headers, ca, agent: false, checkServerIdentity, ...localTls }, async (response) => {
      try {
        const chunks = [];
        for await (const chunk of response) chunks.push(chunk);
        resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) });
      } catch {
        reject(new Error(`Interrupted fixture HTTP response: ${route}`));
      }
    });
    req.once('error', () => reject(new Error(`Fixture HTTP request failed: ${route}`)));
    req.setTimeout(10000, () => req.destroy());
    req.end(body);
  });
}

const parse = (result) => JSON.parse(result.body.toString('utf8'));
const post = (origin, route, body, headers = {}) => request(origin, route, { method: 'POST', body, headers });
const localControl = (action, body = {}) => post(core.url, `/mobile-control/${action}`, JSON.stringify(body),
  { Origin: core.url, 'Content-Type': 'application/json' });

async function exposeWizardPairing() {
  assert.equal((await localControl('enable')).status, 200);
  await waitFor(async () => parse(await localControl('status')).origin === publicOrigin, 'wizard verified TLS origin');
  const [{ createElement }, { renderToStaticMarkup }, { QRCodeSVG }] = await Promise.all([
    import('react'), import('react-dom/server'), import('qrcode.react'),
  ]);
  qrServer = http.createServer(async (req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('Referrer-Policy', 'no-referrer');
    if (req.method !== 'GET' || req.url !== '/') {
      res.writeHead(404).end();
      return;
    }
    try {
      const invite = await localControl('pair');
      if (invite.status !== 200) throw new Error('Pairing unavailable');
      const url = new URL(parse(invite).url);
      if (url.origin !== publicOrigin || url.pathname !== '/pair') throw new Error('Pairing origin mismatch');
      const svg = renderToStaticMarkup(createElement(QRCodeSVG, { value: url.href, size: 320, marginSize: 4 }));
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' })
        .end('<!doctype html><meta charset="utf-8"><title>隔离首启配对码</title><h1>仅供测试手机扫码</h1>' + svg);
    } catch {
      res.writeHead(503).end('暂不能发出隔离配对码。');
    }
  });
  return `http://127.0.0.1:${await listen(qrServer)}`;
}

function cookies(response, expectedNames) {
  const set = response.headers['set-cookie'] ?? [];
  assert.equal(set.length, expectedNames.length);
  const output = {};
  for (const entry of set) {
    const [first, ...rest] = entry.split(';');
    const name = first.slice(0, first.indexOf('='));
    assert.ok(expectedNames.includes(name), 'Unexpected cookie name');
    const attributes = rest.map((part) => part.trim().toLowerCase());
    for (const attribute of ['path=/', 'secure', 'httponly', 'samesite=strict']) {
      assert.ok(attributes.includes(attribute), 'Missing secure cookie property');
    }
    output[name] = first;
  }
  assert.equal(Object.keys(output).length, expectedNames.length);
  return output;
}

async function pairedDevice(userAgent) {
  const invite = shellLiveness ? await core.cli(['mobile', 'pair']) : await (async () => {
    const invitation = await localControl('pair');
    assert.equal(invitation.status, 200);
    return parse(invitation);
  })();
  let url;
  try { url = new URL(invite.url); } catch { throw new Error('Invalid pairing URL'); }
  assert.ok(url.origin === publicOrigin && url.pathname === '/pair' && url.hash.length > 1, 'Invalid pairing URL');
  const challenge = url.hash.slice(1);
  const invalid = await post(publicOrigin, '/pair/exchange', challenge, { Origin: 'https://wrong.invalid' });
  assert.equal(invalid.status, 403);
  const pair = await post(publicOrigin, '/pair/exchange', challenge, {
    Origin: publicOrigin, ...(userAgent ? { 'User-Agent': userAgent } : {}),
  });
  assert.equal(pair.status, 204);
  const grant = cookies(pair, ['__Host-aa_session', '__Host-aa_device']);
  const replay = await post(publicOrigin, '/pair/exchange', challenge, { Origin: publicOrigin });
  assert.equal(replay.status, 401);
  return { session: grant['__Host-aa_session'], device: grant['__Host-aa_device'] };
}

async function mobileConnection(cookie, origin = publicOrigin) {
  const address = new URL('/ws', publicOrigin.replace(/^https:/, 'wss:'));
  const headers = cookie ? { Cookie: cookie } : {};
  if (gui) {
    headers.Host = address.host;
    address.port = guiPort;
  }
  const sock = new WebSocket(address, {
    ca, origin, headers, lookup: gui ? lookupLoopback : undefined, handshakeTimeout: 5000,
  });
  await new Promise((resolve, reject) => {
    sock.once('open', resolve);
    sock.once('error', () => reject(new Error('Mobile WebSocket handshake failed')));
    sock.once('unexpected-response', (_, response) => {
      const error = new Error('Mobile WebSocket upgrade refused');
      error.status = response.statusCode;
      response.resume();
      reject(error);
    });
  });
  return new Rpc(sock);
}

async function startDesktopCloseProbe() {
  if (closeProbe?.socket.readyState === WebSocket.OPEN) {
    console.log('已有独立测试 WebSocket；先完成当前撤销或关闭试验。');
    return;
  }
  const { session } = await pairedDevice('Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120');
  const probe = await mobileConnection(session);
  closeProbe = probe;
  const run = ++closeProbeRun;
  const closed = new Promise(resolve => probe.socket.once('close', resolve));
  await probe.request('core.ping');
  console.log(`Windows close probe ${run}: paired=true; wsOpened=true; ping=true`);
  void closed.then(code => {
    console.log(`Windows close probe ${run}: closeCode=${code}`);
  });
}

function rpcErrorCode(rpc, method, params) {
  const id = 'paired-denial-probe';
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      rpc.socket.off('message', receive);
      reject(new Error('Remote RPC denial response timed out'));
    }, 5000);
    function receive(raw) {
      const response = JSON.parse(raw);
      if (response.id !== id) return;
      clearTimeout(timer);
      rpc.socket.off('message', receive);
      resolve(response.error?.code);
    }
    rpc.socket.on('message', receive);
    rpc.socket.send(JSON.stringify({ jsonrpc: '2.0', id, method, params }));
  });
}

async function seedImage() {
  const scope = createHash('sha1')
    .update(Buffer.from('6ba7b8119dad11d180b400c04fd430c8', 'hex')).update(JSON.stringify([imageSession, null])).digest();
  scope[6] = (scope[6] & 15) | 80;
  scope[8] = (scope[8] & 63) | 128;
  const folder = path.join(core.configDir, 'generated-images', scope.subarray(0, 16).toString('hex')
    .replace(/^(........)(....)(....)(....)(............)$/, '$1-$2-$3-$4-$5'));
  fs.mkdirSync(folder, { recursive: true });
  fs.writeFileSync(path.join(folder, imageId), imageBytes);
  const db = await openTempDb(core.dbPath);
  try {
    insertSessionRow(db, { id: imageSession, title: '移动配对图片验收' });
    insertMessageRow(db, { id: 'fixture-image', sessionId: imageSession, seq: 1,
      role: 'assistant', content: '打开图片查看 AliasAgent 图标' });
    db.prepare('UPDATE messages SET attachments=? WHERE id=?')
      .run(JSON.stringify([{ id: imageId }]), 'fixture-image');
  } finally {
    db.close();
  }
}

async function createAppendGroup(rpc) {
  const { scene } = await rpc.request('scene.create', { name: 'G12 · 合成提示词材料' });
  const store = async (kind, name, body) => (await rpc.request('prompt.save', {
    sceneId: scene.id, kind, name, body, summary: name,
  })).item;
  const role = await store('role', 'G12 固定角色', 'QA_G12_ROLE');
  const fragment = await store('fragment', 'G12 固定片段', 'QA_G12_FRAGMENT');
  const { group } = await rpc.request('group.create', {
    title: 'G12 · 实例追加与原始快照', commonNotes: 'QA_G12_NOTICE', reactionsEnabled: false,
  });
  await rpc.request('group.member.add', {
    groupId: group.id, name: 'G12 值班成员', templateName: 'general',
    promptComposition: {
      sceneId: scene.id, role: { id: role.id, revision: 1 },
      fragments: [{ id: fragment.id, revision: 1 }],
    },
    privateNotes: 'QA_G12_PRIVATE',
    overrides: { systemPromptAppend: 'QA_G12_APPEND_OLD' },
  });
}

async function createRecoveryGroup(rpc, title) {
  const workspace = path.join(core.configDir, 'workspace');
  fs.mkdirSync(workspace, { recursive: true });
  fs.writeFileSync(path.join(workspace, groupReview.filename), groupReview.expectedText + '\n');
  const call = shellLiveness ? core.call : rpc.request.bind(rpc);
  const { group } = await call('group.create', {
    title, workspace, reactionsEnabled: true, parallelEnabled: false,
  });
  const add = async (name, templateName = 'general') => (await call('group.member.add', {
    groupId: group.id, name, templateName,
  })).member;
  const owner = await add('隔离群主');
  const reviewer = await add('复核成员', 'qa-group-reviewer');
  const duty = await add('值班成员');
  await call('group.update', { groupId: group.id, ownerMemberId: owner.id });
  return { groupId: group.id, reviewer, duty };
}

async function verifyGroupRecovery() {
  const pc = await Rpc.connect(core.wsUrl);
  let mobile;
  try {
    if (!shellLiveness) {
      assert.equal((await localControl('enable')).status, 200);
      await waitFor(async () => parse(await localControl('status')).origin === publicOrigin,
        'group fixture HTTPS ready');
    }
    const device = await pairedDevice();
    mobile = await mobileConnection(device.session);
    for (const scenario of shellLiveness ? ['retry'] : ['retry', 'end']) {
      const tag = 'protocol-' + scenario;
      const text = `[qa-${scenario}:${tag}] 请群主派工，请复核成员读取并交付。`;
      const { groupId, reviewer, duty } = await createRecoveryGroup(pc, '隔离恢复 ' + scenario);
      const clientSendId = randomUUID();
      const send = { groupId, text, clientSendId };
      const receiptKey = { sessionId: groupId, clientSendId };
      const first = shellLiveness ? await core.call('group.send', send) : await mobile.request('group.send', send);
      let paused;
      await waitFor(async () => {
        const chain = await pc.request('group.chain', { groupId });
        paused = chain.steps.find(step => step.memberId === duty.id && step.canRetry && step.canEnd);
        return Boolean(paused);
      }, 'correction paused ' + scenario, 35000);
      const before = await mobile.request('send.status', receiptKey);
      const reviewerReads = () => pc.events.filter(event => event.groupId === groupId &&
        event.memberId === reviewer.id && event.type === 'tool.result' &&
        event.data?.toolName === 'read_file' && event.data.status === 'done');
      assert.equal(reviewerReads().length, 1, 'one actual successful read before recovery');
      assert.equal(reviewReads.get(tag), 1, 'one model read request before recovery');
      assert.equal(before.userSeq, first.receipt?.userSeq ?? first.triggerSeq);
      const disconnected = shellLiveness ? once(mobile.socket, 'close') : undefined;
      mobile.socket.terminate();
      if (disconnected) await disconnected;
      const correction = { groupId, stepId: paused.stepId, attemptId: paused.attemptId };
      if (shellLiveness) {
        await core.call('group.step.' + scenario, correction);
        await waitFor(async () => (await pc.request('group.chain', { groupId })).steps
          .some(step => step.memberId === duty.id && step.status === 'replied'),
        'group completed while protocol device was offline', 35000);
      }
      const renew = await post(publicOrigin, '/pair/renew', '', { Origin: publicOrigin, Cookie: device.device });
      assert.equal(renew.status, 204);
      mobile = await mobileConnection(cookies(renew, ['__Host-aa_session'])['__Host-aa_session']);
      if (!shellLiveness) {
        const replayed = await mobile.request('group.send', send);
        assert.equal(replayed.receipt?.clientSendId, clientSendId);
        assert.equal(replayed.receipt?.userSeq ?? replayed.triggerSeq, before.userSeq);
      }
      const reconnected = await mobile.request('send.status', receiptKey);
      assert.equal(reconnected.clientSendId, clientSendId);
      assert.equal(reconnected.userSeq, before.userSeq);
      if (!shellLiveness) await mobile.request('group.step.' + scenario, correction);
      await waitFor(async () => {
        const chain = await mobile.request('group.chain', { groupId });
        return scenario === 'retry'
          ? chain.steps.some(step => step.memberId === duty.id && step.status === 'replied')
          : chain.steps.some(step => step.memberId === duty.id && step.resolution === 'ended' && !step.canEnd);
      }, 'correction resolved ' + scenario, 35000);
      // Keep the stale-action replay in the dedicated historical protocol scenario.
      if (!shellLiveness) await mobile.request('group.step.' + scenario, correction);
      const { messages } = await mobile.request('message.query', { sessionId: groupId, pageSize: 30 });
      const latest = await mobile.request('send.status', receiptKey);
      assert.equal(latest.clientSendId, clientSendId);
      assert.equal(latest.userSeq, before.userSeq);
      if (shellLiveness) {
        const checked = await taskViaCli('wait', groupId, clientSendId);
        assert.equal(checked.clientSendId, clientSendId);
        assert.equal(checked.userSeq, latest.userSeq);
        assert.equal(checked.status, 'completed');
        assert.equal(checked.publicMessages.filter(row =>
          row.author === reviewer.id && row.content.startsWith('夹具交付成功')).length, 1);
      }
      assert.equal(messages.filter(row => row.role === 'user' && row.content === text).length, 1);
      const deliveries = id => messages.filter(row => row.author === id && row.content.startsWith('夹具交付成功')).length;
      assert.equal(deliveries(reviewer.id), 1);
      assert.equal(deliveries(duty.id), scenario === 'retry' ? 1 : 0);
      assert.equal(reviewerReads().length, 1);
      assert.equal(reviewReads.get(tag), 1);
      log('group recovery', { scenario, originalReceipt: true, userMessages: 1,
        reviewerReads: reviewerReads().length, reviewerDeliveries: deliveries(reviewer.id),
        dutyDeliveries: deliveries(duty.id) });
    }
  } finally {
    mobile?.close();
    pc.close();
  }
}

const execFileAsync = promisify(execFile);

async function taskViaCli(command, groupId, clientSendId) {
  if (shellLiveness) {
    const args = ['task', command, '--group', groupId, '--send-id', clientSendId];
    if (command === 'wait') args.push('--timeout', '30');
    return core.cli(args, undefined, 45000);
  }
  const args = ['--profile', 'test', '--port', new URL(core.url).port,
    'task', command, '--group', groupId, '--send-id', clientSendId];
  if (command === 'wait') args.push('--timeout', '30');
  const { stdout: raw } = await execFileAsync(dart, ['run', 'bin/alias_agent.dart', ...args], {
    cwd: REPO_ROOT, encoding: 'utf8', windowsHide: true, timeout: 50000,
    env: { ...process.env, ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: core.configDir },
  });
  // dart run may report native build-hook progress on stdout before the CLI's
  // single JSON receipt. The CLI value always ends the output.
  const receiptStart = raw.indexOf('{');
  assert.ok(receiptStart >= 0, 'Management CLI did not return a task receipt');
  return JSON.parse(raw.slice(receiptStart));
}

function checkListenerOwnership(ping) {
  const stat = execFileSync('netstat.exe', ['-ano', '-p', 'tcp'], { encoding: 'utf8', windowsHide: true });
  const rows = stat.split(/\r?\n/).map((line) => line.trim().split(/\s+/))
    .filter(([protocol, , foreign]) => protocol === 'TCP' && foreign?.endsWith(':0'));
  const local = new URL(core.url).host;
  const mobile = '127.0.0.1:' + Number(fs.readFileSync(path.join(core.configDir, 'mobile-fixture-port'), 'utf8'));
  assert.notEqual(mobile, local);
  const ownerOf = (address) => rows.filter(([, localAddress]) => localAddress === address).map((row) => Number(row.at(-1)));
  const owner = rust ? core.child.pid : ping.pid;
  assert.deepEqual(ownerOf(local), [owner]);
  assert.deepEqual(ownerOf(mobile), [owner]);
  if (rust) assert.ok(!rows.some((row) => Number(row.at(-1)) === ping.pid), 'Dart worker owns a TCP listener');
  log('listener ownership', { local: true, paired: true, owner: rust ? 'Rust' : 'Dart' });
}

async function verify() {
  const pc = await Rpc.connect(core.wsUrl);
  let deviceRpc, secondRpc;
  try {
    const localPing = await pc.request('core.ping');
    assert.equal((await request(core.url, '/mobile-control/status')).status, 403);
    assert.equal((await localControl('enable')).status, 200);
    await waitFor(async () => parse(await localControl('status')).origin === publicOrigin, 'verified mobile HTTPS origin');
    assert.ok(realHealthChecks >= 1, 'Health verification did not traverse the real TLS proxy');
    checkListenerOwnership(localPing);
    const anonymous = await request(publicOrigin, '/');
    assert.equal(anonymous.status, 303);
    assert.equal(anonymous.headers.location, '/pair');
    await assert.rejects(mobileConnection(null), (error) => [401, 403].includes(error.status));
    const unknownPath = '/not-a-mobile-route';
    const wrongHost = await request(publicOrigin, unknownPath, { headers: { Host: 'wrong.invalid' } });
    const unpairedUnknown = await request(publicOrigin, unknownPath);
    const a = await pairedDevice();
    const b = await pairedDevice();
    const pairedUnknown = await request(publicOrigin, unknownPath, { headers: { Cookie: a.session } });
    const unknownStatuses = [wrongHost.status, unpairedUnknown.status, pairedUnknown.status];
    assert.deepEqual(unknownStatuses, [403, 401, 404]);
    await assert.rejects(mobileConnection(a.session, 'https://wrong.invalid'),
      (error) => error.status === 403);
    deviceRpc = await mobileConnection(a.session);
    secondRpc = await mobileConnection(b.session);
    const index = await request(publicOrigin, '/', { headers: { Cookie: a.session } });
    assert.equal(index.status, 200);
    assert.ok(index.body.includes('name="aliasagent-mobile-access" content="paired"'));
    const indexHead = await request(publicOrigin, '/', { method: 'HEAD', headers: { Cookie: a.session } });
    assert.equal(indexHead.status, index.status);
    assert.equal(indexHead.body.length, 0);
    assert.equal(Number(index.headers['content-length']), index.body.length);
    assert.equal(indexHead.headers['content-length'], index.headers['content-length']);
    log('mobile HTTP compatibility', { unknownStatuses, pairedIndexBytes: index.body.length,
      pairedHeadBodyBytes: indexHead.body.length });
    const imageRoute = '/generated-image?' + new URLSearchParams({ sessionId: imageSession, attachmentId: imageId });
    assert.equal((await request(publicOrigin, imageRoute)).status, 401);
    const remoteImage = await request(publicOrigin, imageRoute, { headers: { Cookie: a.session } });
    assert.equal(remoteImage.status, 200);
    assert.equal(createHash('sha256').update(remoteImage.body).digest('hex'), imageHash);
    assert.equal(remoteImage.headers['content-type'], 'image/png');

    const group = (await pc.request('group.create', { title: '隔离移动回执验收', reactionsEnabled: true })).group;
    const add = async (name) => (await pc.request('group.member.add', { groupId: group.id, name, templateName: 'general' })).member;
    const owner = await add('配对验收群主');
    const member = await add(memberName);
    const settings = await pc.request('group.update', { groupId: group.id, ownerMemberId: owner.id });
    assert.equal(settings.group.ownerMemberId, owner.id);
    const clientSendId = randomUUID();
    const payload = { groupId: group.id, clientSendId, text: '请群主安排核对本次配对测试' };
    const first = await deviceRpc.request('group.send', payload);
    await waitFor(() => memberCalls === 1, 'owner-selected member reached controlled provider');
    deviceRpc.socket.terminate();
    const renew = await post(publicOrigin, '/pair/renew', '', { Origin: publicOrigin, Cookie: a.device });
    assert.equal(renew.status, 204);
    const renewed = cookies(renew, ['__Host-aa_session'])['__Host-aa_session'];
    deviceRpc = await mobileConnection(renewed);
    const repeated = await deviceRpc.request('group.send', payload);
    const receiptKey = { sessionId: group.id, clientSendId };
    const inFlight = await deviceRpc.request('send.status', receiptKey);
    assert.equal(inFlight.clientSendId, clientSendId);
    assert.equal(repeated.receipt?.userSeq ?? repeated.triggerSeq, first.receipt?.userSeq ?? first.triggerSeq);
    assert.equal(inFlight.userSeq, first.receipt?.userSeq ?? first.triggerSeq);
    const remoteTaskRpcCode = await rpcErrorCode(deviceRpc, 'group.task.get', { groupId: group.id, clientSendId });
    assert.equal(remoteTaskRpcCode, -32601);
    providerGate.resolve();
    await waitFor(async () => {
      const status = (await deviceRpc.request('send.status', receiptKey)).status;
      if (!['accepted', 'queued', 'running', 'completed'].includes(status)) {
        throw new Error(`Paired receipt ended as ${status} after ${memberCalls} member calls`);
      }
      return status === 'completed';
    }, 'paired retained send receipt', 30000, 250);
    const persisted = await deviceRpc.request('send.status', receiptKey);
    const fromCli = await taskViaCli('wait', group.id, clientSendId);
    const cached = await taskViaCli('status', group.id, clientSendId);
    const chain = await deviceRpc.request('group.chain', { groupId: group.id });
    const history = await deviceRpc.request('message.query', { sessionId: group.id, pageSize: 20 });
    assert.equal(fromCli.userSeq, persisted.userSeq);
    assert.equal(cached.userSeq, persisted.userSeq);
    assert.equal(fromCli.status, 'completed');
    assert.ok(fromCli.routingDecisions.some(({ ownerMemberId, selectedMemberIds, fallback }) =>
      ownerMemberId === owner.id && selectedMemberIds.includes(member.id) && !fallback));
    const matchedDeliveries = ({ content, author }) => content === responseText && author === member.id;
    const cliDeliveries = fromCli.publicMessages.filter(matchedDeliveries);
    const mobileDeliveries = history.messages.filter(matchedDeliveries);
    assert.equal(cliDeliveries.length, 1);
    assert.equal(mobileDeliveries.length, 1);
    assert.equal(cliDeliveries[0].seq, mobileDeliveries[0].seq);
    assert.equal(history.messages.filter(({ role, content }) => role === 'user' && content === payload.text).length, 1);
    assert.ok(chain.steps.some(({ triggerSeq, memberId }) => triggerSeq === persisted.userSeq && memberId === member.id));
    assert.equal(memberCalls, 1);

    const unrelated = (await pc.request('group.create', { title: '隔离名单反例', reactionsEnabled: true })).group;
    const addUnrelated = async (name) => (await pc.request('group.member.add', {
      groupId: unrelated.id, name, templateName: 'general',
    })).member;
    const unrelatedOwner = await addUnrelated('另一群主');
    await addUnrelated('值班成员代班');
    await pc.request('group.update', { groupId: unrelated.id, ownerMemberId: unrelatedOwner.id });
    const unrelatedSendId = randomUUID();
    await deviceRpc.request('group.send', {
      groupId: unrelated.id, clientSendId: unrelatedSendId, text: '请确认值班成员是否在本群名单',
    });
    await waitFor(async () => (await deviceRpc.request('send.status', {
      sessionId: unrelated.id, clientSendId: unrelatedSendId,
    })).status === 'completed', 'unrelated group route stopped');
    const unrelatedTask = await taskViaCli('status', unrelated.id, unrelatedSendId);
    assert.ok(unrelatedTask.routingDecisions.some(({ ownerMemberId, selectedMemberIds, fallback }) =>
      ownerMemberId === unrelatedOwner.id && selectedMemberIds.length === 0 && !fallback));
    assert.equal(memberCalls, 1);

    const known = parse(await localControl('status')).devices;
    assert.equal(known.length, 2);
    const revoked = new Promise((resolve) => deviceRpc.socket.once('close', resolve));
    assert.equal((await localControl('revoke', { id: known[0].id })).status, 200);
    assert.equal(await Promise.race([revoked, new Promise((resolve) => setTimeout(resolve, 8000))]), 4003);
    assert.equal((await post(publicOrigin, '/pair/renew', '', { Origin: publicOrigin, Cookie: a.device })).status, 401);
    assert.equal((await secondRpc.request('core.ping')).ok, true);
    const disabled = await post(publicOrigin, '/mobile-control/disable', '{}',
      { Origin: publicOrigin, Cookie: b.session, 'Content-Type': 'application/json' });
    assert.equal(disabled.status, 202);
    await waitFor(async () => !parse(await localControl('status')).enabled &&
      !fs.existsSync(path.join(core.configDir, 'mobile-fixture-port')), 'mobile listener stops after acknowledgement');
    assert.equal((await pc.request('core.ping')).ok, true);
    log('mobile transport', { verifiedTlsHealthChecks: realHealthChecks, devicesPaired: 2,
      pairExchange: 204, pairedImageSha256: imageHash, ownerDispatched: true, memberDeliveries: 1, receiptResumed: true,
      absentExactMemberDidNotDispatch: true,
      remoteTaskRpcCode, localCliCrossCheck: true, revokedSocketClose: 4003,
      revokedRenewDenied: 401, secondDeviceUnaffected: true, disableAck: 202 });
  } finally {
    providerGate.resolve();
    deviceRpc?.close();
    secondRpc?.close();
    pc.close();
  }
}

async function verifyHttpIdle() {
  if (!shellLiveness) assert.equal((await localControl('enable')).status, 200);
  await waitFor(async () => (shellLiveness ? await core.cli(['mobile', 'status']) :
    parse(await localControl('status'))).origin === publicOrigin, 'verified mobile HTTPS origin');
  assert.ok(realHealthChecks >= 1);
  const { session } = await pairedDevice();
  const mobileRpc = await mobileConnection(session);
  const clients = [];

  const within = (operation, ms, message) => Promise.race([
    operation, sleep(ms, undefined, { ref: false }).then(() => { throw new Error(message); }),
  ]);
  const ping = async () => assert.equal((await within(mobileRpc.request('core.ping'), 5000, 'Mobile WS ping timed out')).ok, true);
  const { hostname, host: authority, port } = new URL(publicOrigin);
  async function connectHttp() {
    const socket = tls.connect({ host: hostname, port: Number(port), ca });
    clients.push(socket);
    await within(once(socket, 'secureConnect'), 5000, 'HTTP TLS handshake timed out');
    return socket;
  }
  const elapsedOnClose = (socket, started) => once(socket, 'close')
    .then(() => Math.round(performance.now() - started));

  const controller = new AbortController();
  const signal = controller.signal;
  try {
    await ping();
    const first = await connectHttp();
    const firstClosed = elapsedOnClose(first, performance.now());
    first.resume();

    const keepalive = await connectHttp();
    const keepaliveStart = await within(new Promise((resolve) => {
      let response = '';
      function read(chunk) {
        response += chunk.toString('latin1');
        const boundary = response.indexOf('\r\n\r\n');
        if (boundary < 0) return;
        const headers = response.slice(0, boundary);
        const contentLength = headers.match(/^content-length:\s*(\d+)$/im);
        if (!contentLength || response.length < boundary + 4 + Number(contentLength[1])) return;
        keepalive.off('data', read);
        resolve({ headers, completedAt: performance.now() });
      }
      keepalive.on('data', read);
      keepalive.write(`GET /pair HTTP/1.1\r\nHost: ${authority}\r\nConnection: keep-alive\r\n\r\n`);
    }), 5000, 'Keepalive GET did not finish');
    assert.match(keepaliveStart.headers, /^HTTP\/1\.1 200 /);
    assert.doesNotMatch(keepaliveStart.headers, /^connection:\s*close$/im);
    const keepaliveClosed = elapsedOnClose(keepalive, keepaliveStart.completedAt);

    let pingsWhileWaiting = 0;
    let editInProgress = false;
    let pingsDelayedDuringEdit = 0;
    const pingLoop = (async () => {
      while (!signal.aborted) {
        await sleep(10000, undefined, { ref: false, signal });
        if (!signal.aborted) {
          const duringEdit = editInProgress;
          try {
            await ping();
            pingsWhileWaiting++;
          } catch (error) {
            if (!(shellLiveness && (duringEdit || editInProgress) &&
                mobileRpc.socket.readyState === WebSocket.OPEN)) throw error;
            pingsDelayedDuringEdit++;
          }
        }
      }
    })();
    const started = performance.now();
    const closed = within(Promise.all([firstClosed, keepaliveClosed]), 135000, 'HTTP idle connections did not close');
    const measurements = shellLiveness ? Promise.all([closed, (async () => {
      await verifyGroupRecovery();
      signal.throwIfAborted();
      editInProgress = true;
      try { await verifyLargeEditWhilePaired(session); }
      finally { editInProgress = false; }
      await sleep(Math.max(0, 181000 - (performance.now() - started)), undefined, { signal });
    })()]).then(([times]) => times) : closed;
    const [firstRequestIdleClosedMs, keepaliveIdleClosedMs] = await Promise.race([measurements, pingLoop]);
    for (const elapsed of [firstRequestIdleClosedMs, keepaliveIdleClosedMs]) {
      assert.ok(elapsed >= 119000 && elapsed <= 135000, `Unexpected HTTP idle duration ${elapsed}ms`);
    }
    await ping();
    assert.ok(pingsWhileWaiting >= 10 && mobileRpc.socket.readyState === WebSocket.OPEN);
    const fresh = await request(publicOrigin, '/pair');
    assert.equal(fresh.status, 200);
    log('mobile HTTP idle', { configuredSeconds: 120, firstRequestIdleClosedMs, keepaliveIdleClosedMs,
      pingsWhileWaiting, samePairedWebSocketStillOpen: true, newHttpsStatus: fresh.status,
      observationMs: Math.round(performance.now() - started),
      ...(shellLiveness && { pingsDelayedDuringEdit }) });
  } finally {
    controller.abort();
    for (const socket of clients) socket.destroy();
    mobileRpc.close();
  }
}

async function verifyLargeEditWhilePaired(sessionCookie) {
  const pc = await Rpc.connect(core.wsUrl);
  let fresh;
  const workspace = path.join(core.configDir, 'workspace');
  const file = path.join(workspace, 'qa-preview-large-edit.txt');
  fs.writeFileSync(file, 'QA_EDIT_BEFORE\n'.repeat(24000));
  try {
    const { session } = await core.call('session.create', { workspace, title: '1D 受控大编辑' });
    const turn = core.call('agent.send', { sessionId: session.id, text: '[qa-preview:large-edit]' }, 65000);
    turn.catch(() => {});
    const started = performance.now();
    await waitFor(() => pc.events.some(event => event.sessionId === session.id &&
      event.type === 'tool.call' && event.data?.toolName === 'edit_file'),
    'large edit tool event', 20000, 50);
    const handshakeStart = performance.now();
    let handshakeMs, businessMs, handshakeAnswered = false, businessAnswered = false;
    try {
      fresh = await Rpc.connect(core.wsUrl, 5000);
      handshakeMs = Math.round(performance.now() - handshakeStart);
      handshakeAnswered = true;
      const pingStart = performance.now();
      try { businessAnswered = (await fresh.request('core.ping', {}, 5000)).ok === true; }
      finally { businessMs = Math.round(performance.now() - pingStart); }
    } catch {
      handshakeMs ??= Math.round(performance.now() - handshakeStart);
    }
    assert.equal((await turn).status, 'completed');
    assert.ok(fs.readFileSync(file, 'utf8') === 'QA_EDIT_AFTER\n'.repeat(24000), 'Edit output did not match');
    assert.equal((await pc.request('core.ping')).ok, true);
    const recovered = await mobileConnection(sessionCookie);
    try { assert.equal((await recovered.request('core.ping')).ok, true); }
    finally { recovered.close(); }
    const shellLog = path.join(core.configDir, 'logs', 'desktop-shell.log');
    const diagnostics = fs.existsSync(shellLog) ? fs.readFileSync(shellLog, 'utf8') : '';
    log('shell fixture large edit', {
      handshakeMs, businessMs, handshakeAnswered, businessAnswered, localRecovery: true,
      newPairedSocketAfterRecovery: true, shellRecoveryLogged: diagnostics.includes('本地核心连接已恢复'),
      elapsedMs: Math.round(performance.now() - started), shellPhase: 'fixture protocol',
    });
  } finally {
    fresh?.close();
    pc.close();
  }
}

try {
  if (faults) {
    mobileRelay = createFaultRelay({ surface: 'mobile', upstreamPort: pairedPort, controller: faults,
      ...(androidSendFaults ? createSendFaults() : {}) });
    mobileRelayPort = await listen(mobileRelay.server);
  }
  const tlsPort = await startTls();
  const providerBaseUrl = await startProvider();
  if (wizard) {
    const shimDir = path.join(scratch, 'bin');
    fs.mkdirSync(shimDir);
    const shim = fileURLToPath(new URL('./wizard_local_codex_fixture.mjs', import.meta.url));
    fs.writeFileSync(path.join(shimDir, 'codex.cmd'), `@echo off\r\n"${process.execPath}" "${shim}" %*\r\n`);
    process.env.PATH = shimDir + path.delimiter + process.env.PATH;
  }
  const fixtureOptions = {
    tempPrefix: 'aliasagent-paired-mobile-',
    coreCommand: rust ? { executable: host, args: ['--worker', vm, `--worker-arg=${worker}`] }
      : { executable: dart, args: ['run', fixture] },
    providerBaseUrl,
    prepareConfig(configPath) {
      const root = path.dirname(configPath);
      fs.writeFileSync(path.join(root, 'mobile-fixture.json'), JSON.stringify({ origin: publicOrigin, tlsPort }));
      fs.writeFileSync(path.join(root, 'mobile-fixture-ca.pem'), ca);
      if (wizard) fs.unlinkSync(configPath);
      if (!shellLiveness && (androidSendFaults || groupRecovery)) {
        const config = JSON.parse(fs.readFileSync(configPath));
        const general = config.agent_types.general;
        if (androidSendFaults) general.input_modalities = ['text', 'image'];
        if (groupRecovery) config.agent_types['qa-group-reviewer'] = { ...general, tools: ['read_file'] };
        fs.writeFileSync(configPath, JSON.stringify(config));
      }
    },
  };
  core = shellLiveness ? await startShellPairedFixture({
    ...fixtureOptions, scratch, host, vm, worker, port: shellPort,
    shell: fs.realpathSync.native(process.env.ALIASAGENT_1D_FIXTURE_SHELL),
    releaseCli: fs.realpathSync.native(process.env.ALIASAGENT_1D_RELEASE_CLI),
  }) : await startRealCore(fixtureOptions);
  if (!wizard && !shellLiveness) await seedImage();
  if (gui && (groupRecovery || groupAppendGui)) {
    const local = await Rpc.connect(core.wsUrl);
    try {
      if (groupRecovery) await createRecoveryGroup(local, '群组验收 · 重试与结束');
      if (groupAppendGui) await createAppendGroup(local);
    } finally {
      local.close();
    }
  }
  if (gui) {
    let desktopUrl = core.url;
    if (faults) {
      desktopRelay = createFaultRelay({ surface: 'pc', upstreamPort: () => Number(new URL(core.url).port), controller: faults });
      desktopUrl = `http://127.0.0.1:${await listen(desktopRelay.server)}`;
    }
    console.log(`桌面验收入口 ${desktopUrl}；TLS 夹具 TCP 端口 ${tlsPort}。`);
    if (wizard) {
      const local = await Rpc.connect(core.wsUrl);
      try {
        assert.equal((await local.request('config.get')).missing, true, 'Wizard must start without a config');
        const discovery = await local.request('template.list', { includeLocalCodex: true });
        assert.ok(discovery.localCodex, 'The isolated local Codex fixture must be discoverable');
      } finally {
        local.close();
      }
      console.log(`隔离二维码入口 ${await exposeWizardPairing()}，只用测试 Android 活动入口扫码。二维码不可进入证据。`);
    } else if (faults) {
      console.log(`隔离二维码入口 ${await exposeWizardPairing()}；只用测试 Android 扫码，二维码不可进入证据。`);
      console.log('输入 fault pc S05 或 fault mobile S05 等指令，只令对应端的下一次指定 RPC 失败。');
      if (desktopCloseProbe) console.log('输入 watch-windows 配对独立 Windows 传输探针并记录 WS 关闭码，不记录邀请码或凭据。');
      if (androidSendFaults) console.log('Android 单聊 S20 标记：[qa-send:busy]、[qa-send:before]、[qa-send:reply]。');
    } else {
      console.log('在桌面的移动访问中开启并点击生成二维码，用已准备好的 Android 原生入口扫码。二维码不可进入证据。回车结束夹具。');
    }
    console.log('输入 offline 暂停手机连接，输入 online 恢复。桌面和配对授权继续保留。');
    const controls = createInterface({ input: process.stdin });
    try {
      for await (const line of controls) {
        const command = line.trim();
        if (!command) break;
        if (command === 'offline') {
          mobileNetworkPaused = true;
          for (const socket of sockets) socket.destroy();
          console.log('手机 TLS 转发已暂停。');
        } else if (command === 'online') {
          mobileNetworkPaused = false;
          console.log('手机 TLS 转发已恢复。');
        } else if (desktopCloseProbe && command === 'watch-windows') {
          try {
            await startDesktopCloseProbe();
          } catch {
            console.log('配对探针未就绪；先在本机产品移动访问开启测试隧道。');
          }
        } else if (faults && command.startsWith('fault ')) {
          const [, surface, scenario] = command.split(/\s+/);
          if (faults.arm(surface, scenario)) console.log(`已等候 ${surface} ${scenario} 的一次性请求。`);
          else console.log('故障指令支持 pc 或 mobile，编号 A03、S05、S24、S28、G21、G32。');
        } else {
          console.log('可用指令为 offline、online，或直接按 Enter 退出。');
        }
      }
    } finally {
      controls.close();
    }
  } else if (shellLiveness) {
    const provider = 'qa-liveness';
    await core.call('config.save', { providers: { [provider]: {
      base_url: providerBaseUrl, api_key: 'qa-liveness-synthetic',
    } } });
    for (const [name, tools] of [['general', ['read_file', 'edit_file']], ['qa-group-reviewer', ['read_file']]]) {
      await core.call('template.save', { name, provider, model: 'e2e-model', tools, maxContextTokens: 100000 });
    }
    await core.cli(['mobile', 'enable'], {}, 35000);
    await verifyHttpIdle();
  } else if (httpIdleProbe) {
    await verifyHttpIdle();
  } else {
    await (groupRecovery ? verifyGroupRecovery() : verify());
  }
} catch (error) {
  // Do not print exception causes or remote payloads that could include an invitation or cookie.
  console.error(String(error.message).replace(/\/pair#[\w-]+/g, '/pair#[redacted]'));
  process.exitCode = 1;
} finally {
  providerGate.resolve();
  try {
    if (core) await core.stop();
  } finally {
    for (const socket of sockets) socket.destroy();
    front?.close();
    desktopRelay?.close();
    mobileRelay?.close();
    qrServer?.close();
    gateway?.closeAllConnections();
    gateway?.close();
    fs.rmSync(scratch, { force: true, recursive: true, maxRetries: 5 });
  }
}
