import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32 } from 'node:zlib';
import { DIST, REPO_ROOT, insertMemberRow, insertMessageRow, insertSessionRow,
  log, openTempDb, readText, Rpc, nativeCommand, startRealCore, waitFor } from './real_core.mjs';

const guiFixture = process.argv.slice(2).includes('--gui-fixture');
const argv = process.argv.slice(2).filter((arg) => arg !== '--gui-fixture');
assert.ok(argv.length === 0 || argv.length === 2,
  'Usage: node web/e2e/local_core_resource_compatibility.mjs [<host.exe> <worker.exe>]');
const [host, worker] = argv.map((file) => fs.realpathSync.native(file));
const fixture = fileURLToPath(new URL('./local_core_resource_compatibility_codex.mjs', import.meta.url));
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-resource-http-'));
const webRoot = path.join(scratch, 'web', 'dist');
const marker = 'resource fixture is readable';
const imageSession = 'resource-image-group';
const imageMember = 'resource-image-owner';
const otherMember = 'resource-image-other';
const publicSeq = 2;
const imageId = `img_${randomUUID()}`;
const maxImageBytes = 32 * 1024 * 1024;
const imageHeaders = {
  'content-type': 'image/png',
  'content-length': String(maxImageBytes),
  'cache-control': 'private, no-store',
  'cross-origin-resource-policy': 'same-origin',
  'x-content-type-options': 'nosniff',
};

const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');
const redact = (message) => String(message).replace(/(\/mcp\/)[^/\s"'?,]+/g, '$1[redacted]')
  .split(token ?? '\u0000').join('[redacted]');
const route = new URL('http://127.0.0.1/generated-image');
route.search = new URLSearchParams({ sessionId: imageSession, attachmentId: imageId });
let core, rpc, token, sse;

function prepareConfig(configPath) {
  const folder = path.dirname(configPath);
  const workspace = path.join(folder, 'review-workspace');
  fs.mkdirSync(workspace);
  fs.writeFileSync(path.join(workspace, 'resource-check.txt'), marker);
  const command = path.join(folder, 'resource-codex.cmd');
  fs.writeFileSync(command, `@echo off\r\n"${process.execPath}" "${fixture}" "${folder}" %*\r\n`);
  const config = JSON.parse(fs.readFileSync(configPath, 'utf8'));
  config.providers['e2e-provider'] = { kind: 'codex', command, startup_timeout_ms: 20000,
    shutdown_timeout_ms: 1000 };
  config.agent_types.general.model = 'gpt-6.2-sol';
  // This disposable provider only runs the fixed fixture read and delay.
  config.agent_types.general.tools = ['read_file', 'run_command'];
  fs.writeFileSync(configPath, JSON.stringify(config));
}

function imageBytes() {
  const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aOc8AAAAASUVORK5CYII=', 'base64');
  if (guiFixture) return fs.readFileSync(new URL('../../assets/brand/alias-agent-icon-256.png', import.meta.url));
  // A valid PNG ancillary tEXt chunk lets us reach the exact byte budget
  // without depending on a browser, external generator, or random compression.
  const payloadSize = maxImageBytes - pixel.length - 12;
  const chunk = Buffer.alloc(payloadSize + 12, 0x61);
  chunk.writeUInt32BE(payloadSize, 0);
  chunk.write('tEXtComment\0', 4);
  chunk.writeUInt32BE(crc32(chunk.subarray(4, -4)), chunk.length - 4);
  return Buffer.concat([pixel.subarray(0, -12), chunk, pixel.subarray(-12)]);
}

async function seedImage() {
  const owner = createHash('sha1').update(Buffer.from('6ba7b8119dad11d180b400c04fd430c8', 'hex'))
    .update(JSON.stringify([imageSession, imageMember])).digest();
  owner[6] = (owner[6] & 15) | 80;
  owner[8] = (owner[8] & 63) | 128;
  const dir = path.join(core.configDir, 'generated-images', owner.subarray(0, 16).toString('hex')
    .replace(/^(........)(....)(....)(....)(............)$/, '$1-$2-$3-$4-$5'));
  fs.mkdirSync(dir, { recursive: true });
  const bytes = imageBytes();
  fs.writeFileSync(path.join(dir, imageId), bytes);
  const db = await openTempDb(core.dbPath);
  try {
    insertSessionRow(db, { id: imageSession, title: '本机图片资源验收', kind: 'group' });
    insertMemberRow(db, { id: imageMember, groupId: imageSession, name: '图片发布者' });
    insertMemberRow(db, { id: otherMember, groupId: imageSession, name: '旁观成员' });
    insertMessageRow(db, { id: 'resource-private-image', sessionId: imageSession, seq: 1, role: 'assistant',
      author: imageMember, visibility: 'private-to-author', content: '' });
    insertMessageRow(db, { id: 'resource-public-image', sessionId: imageSession, seq: publicSeq,
      role: 'assistant', author: imageMember, content: guiFixture ? '打开图片查看 AliasAgent 图标' : '' });
    db.prepare('UPDATE messages SET attachments = ? WHERE session_id = ?')
      .run(JSON.stringify([{ id: imageId }]), imageSession);
  } finally {
    db.close();
  }
  return { sha256: digest(bytes), bytes };
}

function endpoint(target) {
  return new URL(target, core.url);
}

function request(target, options = {}) {
  return new Promise((resolve, reject) => {
    const remote = endpoint(target);
    // Use the supplied request-target for encoded path checks; URL normalization
    // would otherwise rewrite it before it reaches the listener.
    const req = http.request({ hostname: remote.hostname, port: remote.port, agent: false,
      path: typeof target === 'string' && target.startsWith('/') ? target : remote.pathname + remote.search,
      method: options.method ?? 'GET', headers: options.headers }, resolve);
    req.setTimeout(options.timeout ?? 10000, () => req.destroy(new Error('HTTP response timeout')));
    req.once('error', () => reject(new Error('HTTP request failed')));
    req.end(options.body);
  });
}

async function buffered(target, options) {
  const response = await request(target, options);
  const chunks = [];
  for await (const chunk of response) chunks.push(chunk);
  return { status: response.statusCode, headers: response.headers, bytes: Buffer.concat(chunks) };
}

function image(scope) {
  const url = new URL(route);
  for (const [key, value] of Object.entries(scope)) url.searchParams.set(key, value);
  return url.pathname + url.search;
}

async function staticChecks() {
  const index = fs.readFileSync(path.join(webRoot, 'index.html'));
  for (const [url, bytes, media] of [
    ['/', index, 'text/html'], ['/workspace/history', index, 'text/html'],
    ['/resources/caf%C3%A9%20file.mjs', Buffer.from('export const ok = true;\n'), 'text/javascript'],
  ]) {
    const get = await buffered(url);
    const head = await buffered(url, { method: 'HEAD' });
    assert.equal(get.status, 200);
    assert.ok(get.bytes.equals(bytes), 'Static resource bytes differ');
    assert.equal(get.headers['content-type'].split(';')[0], media);
    assert.equal(get.headers['cache-control'], 'no-store');
    assert.equal(head.status, get.status);
    assert.equal(head.headers['content-type'], get.headers['content-type']);
    assert.equal(head.bytes.length, 0);
  }
  assert.equal((await buffered('/missing.js')).status, 404);
  assert.equal((await buffered('/', { method: 'POST' })).status, 405);
  {
    for (const url of ['/resources/%2e%2e%2foutside.txt', '/outside-link/sentinel.txt']) {
      const denied = await buffered(url);
      assert.equal(denied.status, 403);
      assert.ok(!denied.bytes.includes('outside token-free sentinel'));
    }
    assert.equal((await buffered('/mobile-control/unknown')).status, 404);
  }
  fs.renameSync(webRoot, webRoot + '-removed');
  try {
    assert.equal((await buffered('/')).status, 503);
  } finally {
    fs.renameSync(webRoot + '-removed', webRoot);
  }
  log('static', { get: 200, head: 200, fallback: 200, absent: 404, unsupported: 405, missingRoot: 503, outsideChecked: true });
}

async function imageChecks(expectedHash) {
  for (const scope of [{ memberId: imageMember }, { publicSeq }]) {
    const response = await buffered(image(scope));
    assert.equal(response.status, 200);
    for (const [key, expected] of Object.entries(imageHeaders)) assert.equal(response.headers[key], expected, key);
    assert.equal(response.bytes.length, maxImageBytes);
    assert.equal(digest(response.bytes), expectedHash);
  }
  for (const scope of [{ memberId: otherMember }, { publicSeq: 1 }, { publicSeq: 'not-a-seq' },
    { memberId: imageMember, publicSeq }, {}]) {
    assert.equal((await buffered(image(scope))).status, 404);
  }
  const valid = image({ memberId: imageMember });
  for (const options of [{ method: 'HEAD' }, { method: 'POST' }, { headers: { Host: 'example.test' } },
    { headers: { 'Sec-Fetch-Site': 'cross-site' } }]) {
    assert.equal((await buffered(valid, options)).status, 403);
  }
  log('image', { bytes: maxImageBytes, sha256: expectedHash, public: 200, owner: 200, wrongScope: 404, deniedRequest: 403 });
}

async function attachmentChecks({ bytes, sha256 }) {
  const uploaded = await rpc.request('attachment.upload', {
    filename: 'resource-boundary.png', base64: bytes.toString('base64'),
  }, 30000);
  assert.equal(uploaded.bytes, maxImageBytes);
  assert.equal(uploaded.mediaType, 'image/png');
  const read = await rpc.request('attachment.read', { path: uploaded.path }, 30000);
  assert.equal(read.bytes, maxImageBytes);
  assert.equal(read.mediaType, 'image/png');
  assert.equal(digest(Buffer.from(read.base64, 'base64')), sha256);
  log('WS attachment', { bytes: uploaded.bytes, sha256, roundTrip: true });
}

async function pingAndShortHttp(mcpEndpoint, mcpRequest) {
  const checkPing = async (peer) => assert.equal(
    (await peer.request('core.ping', {}, 3000)).launchId, core.launchId);
  const fresh = async () => {
    const connected = await Rpc.connect(core.wsUrl, 3000);
    try {
      await checkPing(connected);
    } finally {
      connected.close();
    }
  };
  const probes = [
    ['existing WS ping', checkPing(rpc)],
    ['new WS handshake/ping', fresh()],
    ['short static HTTP', buffered('/', { timeout: 3000 }).then(({ status }) => assert.equal(status, 200))],
  ];
  if (mcpEndpoint) {
    probes.push(['short dynamic MCP', buffered(mcpEndpoint, { ...mcpRequest, timeout: 3000 }).then((response) => {
      assert.equal(response.status, 200);
      assert.deepEqual(JSON.parse(response.bytes), { jsonrpc: '2.0', id: 19, result: {} });
    })]);
  }
  const results = await Promise.allSettled(probes.map(([, pending]) => pending));
  if (results.some(({ status }) => status === 'rejected')) {
    throw new Error(results.map((result, index) => `${probes[index][0]}: ${result.status === 'fulfilled'
      ? 'ok' : redact(result.reason.message)}`).join(' | '));
  }
}

async function slowImage() {
  const response = await request(image({ publicSeq }), { timeout: 12000 });
  response.on('error', () => {});
  assert.equal(response.statusCode, 200);
  assert.equal(response.headers['content-length'], String(maxImageBytes));
  response.pause();
  return response;
}

async function sseHeartbeat(response) {
  let line = '';
  for await (const chunk of response) {
    line += chunk;
    if (line.includes(': ping\n\n')) {
      // The reader is returning after one heartbeat, so this phase cancels
      // its subscription. The following request must independently authorize.
      return;
    }
    assert.ok(line.length < 1024, 'Unexpected SSE output');
  }
  assert.fail('SSE closed before heartbeat');
}

async function mcpChecks() {
  const group = (await rpc.request('group.create', {
    title: 'MCP resource probe', workspace: path.join(core.configDir, 'review-workspace'),
    reactionsEnabled: true, maxRounds: 1,
  })).group;
  const member = (await rpc.request('group.member.add', {
    groupId: group.id, name: 'Resource Reviewer', templateName: 'general',
    overrides: { toolsSubset: ['read_file', 'run_command'] },
  })).member;
  const clientSendId = randomUUID();
  await rpc.request('group.send', { groupId: group.id, clientSendId, text: '@Resource Reviewer Read the provided fixture and report.' });
  const signal = (name) => path.join(core.configDir, 'resource-mcp-' + name);
  await waitFor(async () => {
    if (fs.existsSync(signal('started')) || fs.existsSync(signal('failed'))) return true;
    const status = await rpc.request('group.task.get', { groupId: group.id, clientSendId });
    if (['completed', 'failed', 'cancelled', 'interrupted', 'superseded'].includes(status.status)) {
      log('MCP startup terminal', { status: status.status, stopReason: status.stopReason,
        steps: status.steps?.map(({ status, source, error }) => ({ status, source,
          error: error == null ? null : redact(error) })) });
      throw new Error('MCP review ended before reaching the fixture handshake');
    }
    return false;
  }, 'controlled MCP setup', 30000, 300);
  assert.ok(!fs.existsSync(signal('failed')), 'Controlled App Server failed MCP setup');
  const issued = new URL(readText(signal('url.txt')));
  assert.ok(issued.origin === core.url && /^\/mcp\/[^/]+$/.test(issued.pathname), 'Unexpected issued endpoint');
  token = issued.pathname.split('/').at(-1);
  log('MCP fixture', JSON.parse(readText(signal('started'))));

  const rpcPost = { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 19, method: 'ping' }) };
  const unknown = '/mcp/' + randomUUID();
  for (const method of ['HEAD', 'DELETE']) assert.equal((await buffered(issued, { method })).status, 405);
  const parsedBad = await buffered(issued, { ...rpcPost, body: 'not JSON' });
  assert.equal(parsedBad.status, 200);
  assert.equal(JSON.parse(parsedBad.bytes).error.code, -32700);
  const unknownPost = await buffered(unknown, rpcPost);
  assert.equal(unknownPost.status, 200);
  assert.equal(JSON.parse(unknownPost.bytes).error.code, -32001);
  assert.equal((await buffered(unknown)).status, 401);
  {
    const malformed = await buffered(issued.pathname + '/missing.js');
    assert.equal(malformed.status, 404);
    assert.ok(!malformed.bytes.includes(token), 'MCP residual path disclosed token');
  }
  for (const response of [parsedBad, unknownPost]) assert.ok(!response.bytes.includes(token), 'MCP reflected token');

  const heartbeatStarted = performance.now();
  sse = await request(issued, { timeout: 22000 });
  assert.equal(sse.statusCode, 200);
  log('SSE authorized', { type: sse.headers['content-type'] });
  assert.match(sse.headers['content-type'], /^text\/event-stream/);
  assert.equal(sse.headers['cache-control'], 'no-cache');
  const heartbeat = sseHeartbeat(sse).then(() => Math.round(performance.now() - heartbeatStarted));
  heartbeat.catch(() => {});
  const slow = await slowImage();
  log('slow image response ready', { status: slow.statusCode });
  const startedTool = performance.now();
  const delayed = buffered(issued, { ...rpcPost, timeout: 30000,
    body: JSON.stringify({ jsonrpc: '2.0', id: 21, method: 'tools/call', params: {
      name: 'run_command', arguments: { command: 'Start-Sleep -Seconds 17; Write-Output resource-delay-complete' },
    } }),
  });
  delayed.catch(() => {});
  try {
    await pingAndShortHttp(issued, rpcPost);
    const completed = await delayed;
    const elapsedMs = Math.round(performance.now() - startedTool);
    assert.equal(completed.status, 200);
    const outcome = JSON.parse(completed.bytes);
    assert.equal(outcome.id, 21);
    assert.equal(outcome.result?.isError, false);
    assert.ok(outcome.result.content.some(({ text }) => text?.includes('resource-delay-complete')));
    assert.ok(elapsedMs >= 16500, 'Controlled tool did not run past the 15-second slow consumer timeout');
    log('long MCP tool', { elapsedMs, status: completed.status, concurrentPing: true });
    const heartbeatMs = await heartbeat.catch((error) => { throw new Error('SSE heartbeat did not arrive', { cause: error }); });
    log('concurrent SSE/HTTP/WS', { elapsedMs: heartbeatMs, heartbeat: true,
      pausedImage: true, mcpPing: 200, otherHttpAndWsResponsive: true });
  } finally {
    slow.destroy();
    sse.destroy();
  }
  await pingAndShortHttp();
  log('SSE reconnect requested', {});
  sse = await request(issued, { timeout: 22000 });
  assert.equal(sse.statusCode, 200, 'SSE must reconnect while token remains valid');
  fs.writeFileSync(signal('release'), '');
  let receipt;
  await waitFor(async () => {
    assert.ok(!fs.existsSync(signal('failed')), 'Controlled App Server failed submission');
    receipt = await rpc.request('group.task.get', { groupId: group.id, clientSendId });
    return receipt.status === 'completed';
  }, 'MCP submission delivered', 20000);
  assert.ok(receipt.publicMessages.some(({ author, content }) => author === member.id && content === 'Resource review completed.'));
  const fixtureAudit = JSON.parse(readText(signal('delivered')));
  assert.deepEqual(fixtureAudit, { readFileCalls: 1, submitted: true });
  const calls = receipt.toolSummaries.filter(({ memberId, toolName }) => memberId === member.id && toolName === 'read_file');
  assert.ok(calls.length <= 1, 'Product must not record replayed tool calls');
  const revokeStarted = performance.now();
  await rpc.request('group.member.remove', { groupId: group.id, memberId: member.id }, 40000);
  assert.equal((await buffered(issued)).status, 401);
  const revoked = await buffered(issued, rpcPost);
  assert.equal(revoked.status, 200);
  assert.equal(JSON.parse(revoked.bytes).error.code, -32001);
  assert.ok(!revoked.bytes.includes(token), 'MCP reflected revoked token');
  log('MCP', { badJson: -32700, unknownPost: -32001, unknownGet: 401, revokedGet: 401,
    revokeMs: Math.round(performance.now() - revokeStarted),
    unsupported: 405, sseReconnected: true, publicSubmission: true, readFileCalls: fixtureAudit.readFileCalls });
}

function verifyListener(ping) {
  const netstat = execFileSync('netstat.exe', ['-ano', '-p', 'tcp'], { encoding: 'utf8', windowsHide: true });
  const listening = netstat.split(/\r?\n/).map((line) => line.trim().split(/\s+/))
    .filter(([protocol, , foreign]) => protocol === 'TCP' && foreign?.endsWith(':0'));
  const bound = listening.filter(([, local]) => local === new URL(core.url).host);
  assert.equal(bound.length, 1);
  assert.equal(Number(bound[0].at(-1)), core.child.pid);
  assert.notEqual(ping.pid, core.child.pid);
  assert.ok(!listening.some((row) => Number(row.at(-1)) === ping.pid));
}

try {
  fs.cpSync(DIST, webRoot, { recursive: true });
  fs.mkdirSync(path.join(webRoot, 'resources'));
  fs.writeFileSync(path.join(webRoot, 'resources', 'café file.mjs'), 'export const ok = true;\n');
  {
    const outside = path.join(scratch, 'outside');
    fs.mkdirSync(outside);
    fs.writeFileSync(path.join(outside, 'sentinel.txt'), 'outside token-free sentinel');
    fs.symlinkSync(outside, path.join(webRoot, 'outside-link'), 'junction');
  }
  // This suite renames its Web root. A private native layout is required:
  // neither the checkout nor an installed program may be modified.
  const dev = path.join(REPO_ROOT, 'build', 'dev-native');
  const version = fs.readFileSync(path.join(dev, 'current.txt'), 'utf8').trim();
  assert.match(version, /^[a-f0-9]{64}$/i);
  fs.cpSync(path.join(dev, version), path.join(scratch, 'native'), { recursive: true });
  const coreCommand = nativeCommand(host, worker, scratch);
  core = await startRealCore({ tempPrefix: 'aliasagent-local-resource-', coreCommand, prepareConfig });
  rpc = await Rpc.connect(core.wsUrl);
  const ping = await rpc.request('core.ping');
  verifyListener(ping);
  log('core identity', { transport: 'native Rust', listenerPid: core.child.pid,
    workerPid: ping.pid, launchId: ping.launchId, profile: ping.profile });
  const seededImage = await seedImage();
  if (guiFixture) {
    console.log(`GUI fixture: ${core.url}  会话：本机图片资源验收。按 Enter 关闭测试核心。`);
    await new Promise((resolve) => {
      process.stdin.once('data', resolve);
      process.stdin.once('end', resolve);
      process.stdin.resume();
    });
    process.stdin.pause();
  } else {
    await staticChecks();
    await imageChecks(seededImage.sha256);
    await attachmentChecks(seededImage);
    await mcpChecks();
    await pingAndShortHttp();
    const pendingImage = await slowImage();
    try {
      assert.equal((await rpc.request('core.shutdown', {}, 3000)).ok, true);
      await waitFor(() => core.child.exitCode !== null || core.child.signalCode !== null, 'shutdown with SSE and image open', 20000);
    } finally {
      pendingImage.destroy();
    }
    if (token) assert.ok(!readText(core.logPath).includes(token), 'Core diagnostics exposed token');
    log('shutdown', { rpcReplyReceived: true, hostExitCode: core.child.exitCode });
  }
} catch (error) {
  const message = String(error.stack ?? error);
  console.error(redact(message));
  process.exitCode = 1;
} finally {
  sse?.destroy();
  rpc?.close();
  if (core) await core.stop();
  fs.rmSync(scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
