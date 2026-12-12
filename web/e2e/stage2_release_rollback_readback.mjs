import { exitDesktop } from './desktop_exit.mjs';
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';

const run = promisify(execFile);
const repo = fileURLToPath(new URL('../..', import.meta.url));
const [oldPath, newPath, reportName, mode] = process.argv.slice(2);
assert(process.platform === 'win32' && oldPath && newPath && /^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(reportName ?? '') &&
  (mode === undefined || mode === '--preflight') && process.argv.length <= 6,
  'node web/e2e/stage2_release_rollback_readback.mjs <old-release> <stage2-release> <report-name> [--preflight]');
const proofRoot = path.join(repo, 'build', 'stage2-proof');
const output = path.join(proofRoot, reportName);
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const hash = file => sha(fs.readFileSync(file));
const same = (left, right) => path.normalize(left).toLowerCase() === path.normalize(right).toLowerCase();
function inventory(argument, expectedTransport) {
  const root = fs.realpathSync.native(argument);
  const manifestPath = path.join(root, 'release-manifest.json');
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  assert.equal(manifest.architecture, 'win-x64');
  assert.equal(manifest.transport ?? 'previous', expectedTransport);
  // Historical artifacts come only from the supplied, self-contained previous release.
  if (expectedTransport === 'rust') assert.equal(manifest.nativeRust, true);
  else for (const key of ['runtime', 'core']) assert(/^core\/[\w.-]+$/.test(manifest[key]));
  const artifacts = {
    cli: 'aliasagent.exe', shell: 'AliasAgent.Desktop.exe', webRoot: 'web/dist',
    ...(expectedTransport === 'rust'
      ? {host: 'core/aliasagent-core.exe', worker: 'core/aliasagent-worker.exe'}
      : {runtime: manifest.runtime, core: manifest.core}),
  };
  for (const [entry, expected] of Object.entries(artifacts)) assert.equal(manifest[entry], expected);
  const files = Object.fromEntries(Object.entries(artifacts).map(([key, entry]) => [key, path.join(root, entry)]));
  const hashed = Object.fromEntries(Object.entries(artifacts).map(([key, entry]) => [
    key === 'webRoot' ? entry + '/index.html' : entry,
    key === 'webRoot' ? path.join(files[key], 'index.html') : files[key],
  ]));
  hashed['native/sidecar.dll'] = path.join(root, 'native', 'sidecar.dll');
  const hashes = Object.fromEntries(Object.entries(hashed).map(([relative, full]) => {
    assert(same(fs.realpathSync.native(full), full), 'Redirected package component: ' + relative);
    const actual = hash(full);
    assert(manifest.files.some(entry => entry.path === relative && entry.sha256.toLowerCase() === actual),
      'Manifest mismatch: ' + relative);
    return [relative, actual];
  }));
  return {root, files, proof: {version: manifest.version, transport: expectedTransport, manifest: hash(manifestPath), hashes}};
}
const old = inventory(oldPath, 'previous');
const candidate = inventory(newPath, 'rust');
assert(!same(old.root, candidate.root) && !fs.existsSync(output), 'Use distinct packages and a new report name');
for (const directory of [path.dirname(proofRoot), proofRoot]) {
  if (fs.existsSync(directory)) assert(same(fs.realpathSync.native(directory), directory), 'Redirected proof directory');
}
if (mode === '--preflight') {
  console.log(JSON.stringify({ preflight: true, old: old.proof, candidate: candidate.proof }));
  process.exit(0);
}

const system = process.env.SystemRoot;
const ps = path.join(system, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
const netstatExe = path.join(system, 'System32', 'netstat.exe');
const capture = path.join(repo, 'scripts', 'capture_windows_release_window.ps1');
const home = path.join(output, 'synthetic-home');
const data = path.join(home, '.aliasagent-dev');
const cwd = path.join(output, 'unrelated-cwd');
const temp = path.join(output, 'temp');
const config = path.join(data, 'config.json');
const lock = path.join(data, 'core.lock');
const workspace = path.join(data, 'workspace');
const env = { SystemRoot: system, WINDIR: system, ComSpec: path.join(system, 'System32', 'cmd.exe'),
  Path: path.join(system, 'System32'), USERPROFILE: home, HOME: home, TMP: temp, TEMP: temp,
  APPDATA: home, LOCALAPPDATA: home };
const png = fs.readFileSync(path.join(repo, 'assets', 'brand', 'alias-agent-icon-256.png'));
const sourceText = 'Synthetic retained file read by the candidate tool';
const finalText = 'Stage 2 verified tool and image';
const toolId = 'qa-stage2-cross-version-read';
const token = 'synthetic-rollback-only';
const marker = 'Stage 2 ' + randomUUID().slice(0, 8);
let checkpoint = 'create-isolation', hostPid, calls = 0, executedTool = 0, fixtureError;
const startupDeadline = 90000;

function report(name, data) {
  fs.writeFileSync(path.join(output, name + '.json'), JSON.stringify(data, null, 2) + '\n', {flag: 'wx'});
}
async function until(check, ms, failure, abort = () => false) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (abort()) break;
    const result = await Promise.resolve().then(check).catch(() => null);
    if (result) return result;
    await delay(300);
  }
  throw new Error(failure);
}
async function power(script, extra = {}) {
  const encoded = Buffer.from("$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; " +
    script, 'utf16le').toString('base64');
  return (await run(ps, ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded],
    {cwd, env: {...env, ...extra}, windowsHide: true, timeout: 8000})).stdout.trim();
}
async function pidRow(pid) {
  assert(Number.isSafeInteger(pid) && pid > 0);
  const data = await power(`$p=Get-CimInstance Win32_Process -Filter 'ProcessId=${pid}'; if ($p) { $p | Select-Object ParentProcessId,ExecutablePath,CreationDate | ConvertTo-Json -Compress }`);
  return data ? JSON.parse(data) : null;
}
async function tcpOwner(localPort, remotePort) {
  const {stdout} = await run(netstatExe, ['-ano', '-p', 'TCP'], {cwd, env, windowsHide: true, timeout: 5000});
  for (const line of stdout.split(/\r?\n/)) {
    const [type, local, remote, , pid] = line.trim().split(/\s+/);
    if (type === 'TCP' && local === `127.0.0.1:${localPort}` &&
        remote === (remotePort ? `127.0.0.1:${remotePort}` : '0.0.0.0:0')) return Number(pid);
  }
  return null;
}
async function freeLock() {
  if (!fs.existsSync(lock)) return true;
  return await power(
    "$f=[IO.File]::Open($env:QA_LOCK,'Open','ReadWrite','ReadWrite'); try { try { $f.Lock(0,1); $f.Unlock(0,1); 'free' } catch [IO.IOException] { 'held' } } finally { $f.Dispose() }",
    {QA_LOCK: lock}) === 'free';
}
function isRunning(child) {
  return child?.pid && child.exitCode === null && child.signalCode === null;
}
function start(executable, args, launchEnv, options) {
  const child = spawn(executable, args, { cwd, env: {...env, ...launchEnv}, windowsHide: true, ...options });
  child.on('error', () => {});
  return child;
}
let port;
async function call(release, method, params) {
  const args = ['--profile', 'dev', '--port', String(port), '--config', config, 'call', method];
  if (params === undefined) args.push('--empty');
  const cli = start(release.files.cli, args, {ALIASAGENT_PROFILE: 'dev', ALIASAGENT_DATA_ROOT: data},
    {stdio: ['pipe', 'pipe', 'ignore']});
  const chunks = [];
  let bytes = 0;
  cli.stdout.on('data', chunk => {
    bytes += chunk.length;
    if (bytes > 4 * 1024 * 1024) cli.kill();
    else chunks.push(chunk);
  });
  cli.stdin.on('error', () => {});
  cli.stdin.end(params === undefined ? undefined : JSON.stringify(params));
  const timer = setTimeout(() => { if (isRunning(cli)) cli.kill(); }, method === 'agent.send' ? 60000 : 10000);
  try {
    const [exit] = await once(cli, 'close');
    assert.equal(exit, 0, 'Management CLI failed: ' + method);
    return JSON.parse(Buffer.concat(chunks).toString('utf8'));
  } finally {
    clearTimeout(timer);
  }
}

function sendSse(response, events) {
  response.writeHead(200, {'Content-Type': 'text/event-stream'});
  for (const [type, fields] of events) response.write(`data: ${JSON.stringify({type, ...fields})}\n\n`);
  response.end();
}
const gateway = http.createServer(async (request, response) => {
  try {
    assert.equal(request.method, 'POST');
    assert.equal(request.url, '/v1/messages');
    assert.equal(request.headers['x-api-key'], token);
    const chunks = [];
    let total = 0;
    for await (const chunk of request) {
      total += chunk.length;
      assert(total < 1024 * 1024);
      chunks.push(chunk);
    }
    const body = JSON.parse(Buffer.concat(chunks));
    const blocks = body.messages.flatMap(row => Array.isArray(row.content) ? row.content : []);
    const image = blocks.find(block => block.type === 'image');
    assert.equal(sha(Buffer.from(image.source.data, 'base64')), sha(png));
    assert.equal(await tcpOwner(request.socket.remotePort, request.socket.localPort), hostPid,
      'The provider connection does not belong to the Rust host');
    calls++;
    const result = blocks.find(block => block.type === 'tool_result' && block.tool_use_id === toolId);
    const usage = {message: {role: 'assistant', content: [], usage: {input_tokens: 13}}};
    if (!result) {
      assert.equal(calls, 1);
      sendSse(response, [
        ['message_start', usage],
        ['content_block_start', {index: 0, content_block: {type: 'tool_use', name: 'read_file', id: toolId, input: {}}}],
        ['content_block_delta', {index: 0, delta: {type: 'input_json_delta', partial_json: '{"path":"stage2-proof.txt"}'}}],
        ['content_block_stop', {index: 0}],
        ['message_delta', {delta: {stop_reason: 'tool_use'}, usage: {output_tokens: 3}}],
        ['message_stop', {}],
      ]);
    } else {
      assert.equal(++executedTool, 1);
      assert(!result.is_error && JSON.stringify(result.content).includes(sourceText));
      sendSse(response, [
        ['message_start', usage],
        ['content_block_start', {index: 0, content_block: {type: 'text', text: ''}}],
        ['content_block_delta', {index: 0, delta: {type: 'text_delta', text: finalText}}],
        ['content_block_stop', {index: 0}],
        ['message_delta', {delta: {stop_reason: 'end_turn'}, usage: {output_tokens: 4}}],
        ['message_stop', {}],
      ]);
    }
  } catch (error) {
    fixtureError ??= error;
    response.destroy();
  }
});

function schemaVersion() {
  const fd = fs.openSync(path.join(data, 'aliasagent.db'), 'r');
  try {
    const header = Buffer.alloc(100);
    assert.equal(fs.readSync(fd, header), 100);
    assert.equal(header.subarray(0, 16).toString('latin1'), 'SQLite format 3\0');
    return header.readUInt32BE(60);
  } finally {
    fs.closeSync(fd);
  }
}

async function phase(name, release, showShell, action) {
  checkpoint = name + '.preflight';
  assert.equal(await tcpOwner(port), null);
  assert(await freeLock());
  const launchId = randomUUID();
  const log = path.join(output, name + '-core.log');
  const fd = fs.openSync(log, 'wx');
  const child = showShell
    ? start(release.files.shell, ['--profile', 'dev', '--port', String(port), '--exit-stdin'], {},
      {windowsHide: false, stdio: ['pipe', fd, fd]})
    : start(release.files.runtime, [release.files.core, '--profile', 'dev', '--port', String(port),
      '--web-root', release.files.webRoot, '--config', config, '--lock', lock],
      {ALIASAGENT_PROFILE: 'dev', ALIASAGENT_DATA_ROOT: data, ALIASAGENT_PROGRAM_ROOT: release.root,
        ALIASAGENT_LAUNCH_ID: launchId}, {stdio: ['ignore', fd, fd]});
  fs.closeSync(fd);
  let identity, beforeOwner, failure, shutdownExit;
  try {
    checkpoint = name + '.identity';
    identity = await until(async () => {
      if (!isRunning(child)) return null;
      const ping = await call(release, 'core.ping');
      if (ping.ok !== true || !same(ping.dataRoot, data) || ping.profile !== 'dev' ||
          (showShell ? !ping.launchId : ping.launchId !== launchId)) return null;
      hostPid = await tcpOwner(port);
      if (!hostPid) return null;
      const worker = await pidRow(ping.pid);
      const owner = await pidRow(hostPid);
      if (!worker?.CreationDate || !owner?.CreationDate ||
          !same(worker.ExecutablePath, release.files.worker ?? release.files.runtime)) return null;
      if (showShell ? (!same(owner.ExecutablePath, release.files.host) || owner.ParentProcessId !== child.pid ||
          worker.ParentProcessId !== hostPid) : hostPid !== child.pid || ping.pid !== child.pid) return null;
      beforeOwner = {host: {pid: hostPid, birth: owner.CreationDate}, worker: {pid: ping.pid, birth: worker.CreationDate}};
      return ping;
    }, startupDeadline, 'Core did not advertise the expected package, parent and isolated root',
    () => !isRunning(child));
    checkpoint = name + '.action';
    const result = await action((method, params) => call(release, method, params), child.pid);
    report(name, { ...result, port, shellPid: showShell ? child.pid : null, hostPid, workerPid: identity.pid,
      launchId: identity.launchId, transport: release.proof.transport, verifiedRoot: true });
  } catch (error) {
    failure = error;
    throw error;
  } finally {
    try {
      if (identity && await tcpOwner(port) === hostPid) {
        const current = await call(release, 'core.ping');
        assert.equal(current.launchId, identity.launchId);
        if (showShell) await exitDesktop(child);
        else assert.equal((await call(release, 'core.shutdown')).ok, true);
        await until(async () => (!await tcpOwner(port)) && await freeLock() &&
          (await pidRow(beforeOwner.host.pid))?.CreationDate !== beforeOwner.host.birth &&
          (await pidRow(beforeOwner.worker.pid))?.CreationDate !== beforeOwner.worker.birth,
        18000, 'Owned core processes, port or lock were not released');
        if (!showShell) await until(() => !isRunning(child), 3000, 'Standalone child exit was not observed');
        shutdownExit = showShell ? 'core released' : child.exitCode;
        if (!showShell) assert.equal(shutdownExit, 0);
      }
    } catch (error) {
      failure ??= error;
    } finally {
      if (isRunning(child)) {
        child.kill();
        await until(() => !isRunning(child), 6000, 'Owned shell or standalone core did not exit');
      }
      const free = await tcpOwner(port) === null && await freeLock();
      report(name + '-released', { coreReleased: free, shellOwned: showShell, shutdownExit,
        verifiedIdentity: Boolean(identity), normalShutdownVerified: shutdownExit !== undefined });
      if (!free && !failure) failure = new Error('Port or lock remained owned after cleanup');
    }
    if (failure) throw failure;
  }
}

try {
  for (const dir of [workspace, cwd, temp]) fs.mkdirSync(dir, {recursive: true});
  report('versions', { old: old.proof, candidate: candidate.proof });
  await new Promise((resolve, reject) => {
    gateway.once('error', reject);
    gateway.listen(0, '127.0.0.1', resolve);
  });
  const reserve = net.createServer();
  await new Promise((resolve, reject) => {
    reserve.once('error', reject);
    reserve.listen({port: 0, host: '127.0.0.1', exclusive: true}, resolve);
  });
  port = reserve.address().port;
  await new Promise(resolve => reserve.close(resolve));
  let original, upload, executed, history, windowCaptured = false;
  await phase('previous', old, false, async rpc => {
    checkpoint = 'previous.configure';
    await rpc('config.save', { providers: { 'qa-stage2': {
      api_key: token, base_url: `http://127.0.0.1:${gateway.address().port}`,
    } } });
    await rpc('template.save', { name: 'general', provider: 'qa-stage2', model: 'qa-stage2-model',
      maxContextTokens: 100000, inputModalities: ['text', 'image'], tools: ['read_file'] });
    checkpoint = 'previous.seed';
    original = (await rpc('session.create', {title: marker + ' before', workspace})).session;
    upload = await rpc('attachment.upload', {filename: 'stage2-proof.png', base64: png.toString('base64')});
    return {sessionId: original.id, originalImageSha256: sha(png)};
  });
  const oldSchema = schemaVersion();
  await phase('candidate', candidate, true, async (rpc, shellPid) => {
    checkpoint = 'candidate.prior-readback';
    assert((await rpc('session.list')).sessions.some(row => row.id === original.id && row.title === original.title));
    assert.equal(sha(Buffer.from((await rpc('attachment.read', {path: upload.path})).base64, 'base64')), sha(png));
    fs.writeFileSync(path.join(workspace, 'stage2-proof.txt'), sourceText, {flag: 'wx'});
    executed = {sessionId: original.id, clientSendId: randomUUID()};
    report('candidate-send-id', executed);
    checkpoint = 'candidate.send';
    const sent = await rpc('agent.send', { ...executed, text: 'Verify the synthetic image and note.',
      attachments: [upload.path], expectImagesSupported: true });
    if (fixtureError) throw fixtureError;
    assert.equal(sent.finalText, finalText);
    assert.equal(sent.status, 'completed');
    assert.equal(calls, 2);
    assert.equal(executedTool, 1);
    assert.deepEqual([
      sent.metering.input_tokens, sent.metering.output_tokens, sent.metering.requests, sent.metering.tool_calls,
    ], [26, 7, 2, 1]);
    assert.equal((await rpc('send.status', executed)).status, 'completed');
    history = (await rpc('message.query', {sessionId: original.id, pageSize: 40})).messages;
    assert(history.some(row => row.content === finalText) && JSON.stringify(history).includes(toolId));
    const shellLog = path.join(data, 'logs', 'desktop-shell.log');
    await until(() => fs.existsSync(shellLog) &&
      fs.readFileSync(shellLog, 'utf8').includes('host_execution=v1 gateway_model_started'),
    5000, 'Missing HostExecution v1 evidence in the owned shell log');
    checkpoint = 'candidate.window';
    const image = path.join(output, 'candidate-window.png');
    try {
      await until(async () => (await power(`[int64](Get-Process -Id ${shellPid}).MainWindowHandle`)) !== '0',
        12000, 'Candidate shell window did not appear');
      assert.equal((await rpc('workspace.show', {target: 'session', id: original.id})).requested, true);
      await delay(2500);
      await run(ps, ['-NoProfile', '-File', capture, '-WindowPid', String(shellPid), '-ShellPath',
        candidate.files.shell, '-Dest', image], {cwd, env, windowsHide: true, timeout: 12000});
      assert.equal(fs.readFileSync(image).subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
      windowCaptured = true;
    } catch (error) {
      report('candidate-window-failure', {checkpoint, category: error.name});
    }
    return { ...executed, nativeGatewayOwnsTcp: true, visualReview: windowCaptured ? 'pending' : 'not-captured',
      ...(windowCaptured && {screenshotSha256: hash(image)}),
      provider: 'synthetic-loopback-sse', gatewayCalls: calls, toolResults: executedTool };
  });
  assert.equal(schemaVersion(), oldSchema);
  await phase('rollback', old, false, async rpc => {
    checkpoint = 'rollback.readback';
    const messages = (await rpc('message.query', {sessionId: original.id, pageSize: 40})).messages;
    assert.deepEqual(messages, history);
    assert.equal((await rpc('send.status', executed)).status, 'completed');
    assert.equal(sha(Buffer.from((await rpc('attachment.read', {path: upload.path})).base64, 'base64')), sha(png));
    checkpoint = 'rollback.write';
    const title = marker + ' rollback write';
    assert.equal((await rpc('session.rename', {sessionId: original.id, title})).session.title, title);
    assert((await rpc('session.list')).sessions.some(row => row.id === original.id && row.title === title));
    return {...executed, historyEqual: true, imageEqual: true, wroteWithPreviousVersion: true};
  });
  assert.equal(schemaVersion(), oldSchema);
  report('summary', { singleVisibleShell: true, oldSchema, rollbackPassed: true,
    visualReview: windowCaptured ? 'pending' : 'not-captured' });
  if (!windowCaptured) process.exitCode = 1;
} catch (error) {
  fs.mkdirSync(output, {recursive: true});
  report('failure', {checkpoint, category: error.name});
  console.error('Stage 2 cross-version validation failed at ' + checkpoint);
  process.exitCode = 1;
} finally {
  gateway.closeAllConnections();
  gateway.close();
}
