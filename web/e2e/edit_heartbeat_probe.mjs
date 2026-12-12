import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { createHash, randomUUID } from 'node:crypto';
import { REPO_ROOT, Rpc, startRealCore } from './real_core.mjs';

const args = process.argv.slice(2);
const stage2 = args[0] === '--stage2';
if (stage2) args.shift();
const resumeMode = stage2 && args[1] === '--resume';
assert.ok(stage2 ? (args.length === 1 || (resumeMode && args.length === 5 && args[3] === '--part' &&
  ['cancel', 'gateway', 'restart'].includes(args[4]))) : args.length === 0 || args.length === 3,
  'Usage: node web/e2e/edit_heartbeat_probe.mjs [<host.exe> <dartvm.exe> <worker.dill>] OR --stage2 <isolated-release-directory> [--resume <failure.json> --part cancel|gateway|restart]');
const [host, vm, worker] = args;
const programRoot = stage2 ? fs.realpathSync.native(args[0]) : null;
const digest = buffer => createHash('sha256').update(buffer).digest('hex');
const manifestSha256 = stage2 ? digest(fs.readFileSync(path.join(programRoot, 'release-manifest.json'))) : null;
const evidenceBase = path.join(REPO_ROOT, 'build', 'stage2-acceptance');
const receipts = [];
function sanitize(key, value) {
  return /credential|secret|cookie|authorization|api.?key|base64|(?:access|refresh|bearer|session|device|pairing)[_-]?token|^token$/i.test(key)
    ? '[redacted]' : value;
}
// Earlier failed runs masked tokenCount/outputTokenCount. Compare their retained
// fields while leaving current and future numeric metering intact.
function matchRetainedFields(current, recorded) {
  if (recorded === '[redacted]') return '[redacted]';
  if (Array.isArray(current)) return current.map((value, index) => matchRetainedFields(value, recorded?.[index]));
  if (current && typeof current === 'object') return Object.fromEntries(Object.entries(current)
    .map(([key, value]) => [key, matchRetainedFields(value, recorded?.[key])]));
  return current;
}
function observe(method, params, result) {
  if (['agent.send', 'send.status', 'agent.cancel'].includes(method)) {
    receipts.push({method, sessionId: params?.sessionId, clientSendId: params?.clientSendId, result});
  }
}
const acceptance = stage2 ? (await import('./edit_heartbeat_stage2_gateway.mjs'))
  .gatewayAcceptance(path.join(programRoot, 'aliasagent.exe'), programRoot, {observe}) : null;

const writeJson = (dest, value) => fs.writeFileSync(dest, JSON.stringify(value, sanitize, 2) + '\n');
const logs = [];
function snapshotLog(core, generation) {
  if (!core?.logPath || !fs.existsSync(core.logPath)) return;
  const signatures = ['host_execution=v1 gateway_model_started', 'host_execution=v1 codex_model_started',
    '[rust-core] loopback bound', '[rust-core] worker ready', '无头核心已停机', 'Core pipe failed', 'context_poisoned'];
  const filtered = [];
  for (const [index, line] of fs.readFileSync(core.logPath, 'utf8').split(/\r?\n/).entries()) {
    for (const signature of signatures) {
      if (line.includes(signature)) filtered.push({line: index + 1, event: signature});
    }
  }
  logs.push({generation, launchId: core.launchId, pid: core.child?.pid, filtered});
}

function provider() {
  return http.createServer(async (request, response) => {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks));
    if (acceptance?.handle(body, request, response)) return;
    const previous = body.messages.flatMap(({content}) => Array.isArray(content) ? content : []);
    const other = JSON.stringify(body.messages).includes('Stage 2 independent reply');
    const alias = JSON.stringify(body.messages).includes('Stage 2 alias write');
    const observed = !alias && previous.some(({tool_use_id}) => tool_use_id === 'read-probe-call');
    const applied = other || previous.some(({tool_use_id}) => tool_use_id ===
      (alias ? 'alias-probe-call' : 'edit-probe-call'));
    const tool = alias ? 'write_file' : observed ? 'edit_file' : 'read_file';
    const toolId = alias ? 'alias-probe-call' : observed ? 'edit-probe-call' : 'read-probe-call';
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    const event = (type, payload = {}) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...payload })}\n\n`);
    event('message_start', { message: { id: 'edit-probe', role: 'assistant', model: 'fixture-model',
      type: 'message', content: [], usage: { input_tokens: 10, output_tokens: 0 } } });
    event('content_block_start', { index: 0, content_block: applied ?
      { type: 'text', text: '' } : { type: 'tool_use', name: tool, id: toolId, input: {} } });
    event('content_block_delta', { index: 0, delta: applied ?
      { type: 'text_delta', text: other ? 'Independent reply observed' : 'Probe done' } :
      { type: 'input_json_delta', partial_json: JSON.stringify(alias ? {path: 'alias-write.txt', content: 'Alias write finished\n'} : observed ? { path: 'probe.txt',
        edits: [{ old_text: 'old-mark', new_text: 'new-mark', replace_all: true }] } : { path: 'probe.txt', limit: 2 }) } });
    event('content_block_stop', { index: 0 });
    event('message_delta', { delta: { stop_reason: applied ? 'end_turn' : 'tool_use' }, usage: { output_tokens: 5 } });
    event('message_stop');
    response.end();
  });
}

function tcp(url) {
  const remote = new URL(url);
  return new Promise((resolve, reject) => {
    const socket = net.connect({ host: remote.hostname, port: Number(remote.port) });
    socket.once('error', reject);
    socket.setTimeout(32000, () => socket.destroy(new Error('TCP timeout')));
    socket.once('connect', () => { socket.destroy(); resolve(); });
  });
}

const elapsed = (start) => Math.round(performance.now() - start);
const wait = (ms) => new Promise(resolve => setTimeout(resolve, ms));
async function availablePort() {
  const server = net.createServer();
  return await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const {port} = server.address();
      server.close(error => error ? reject(error) : resolve(port));
    });
  });
}
async function sample(label, count, coreCommand) {
  const source = ('old-mark=' + 'x'.repeat(27) + '\n').repeat(count);
  const gateway = provider();
  await new Promise((resolve) => gateway.listen(0, '127.0.0.1', resolve));
  let core, watch, send;
  let checkpoint = 'startup';
  let failed = false;
  let savedRoot;
  let generation = 'initial';
  const evidence = {manifestSha256, providerPort: gateway.address().port};
  try {
    core = await startRealCore({ tempPrefix: 'edit-heartbeat-probe-', coreCommand, retainOnFailure: stage2,
      providerBaseUrl: `http://127.0.0.1:${gateway.address().port}`,
      prepareConfig(configPath) {
        const cfg = JSON.parse(fs.readFileSync(configPath));
        cfg.agent_types.general.tools = stage2 ? ['read_file', 'edit_file', 'write_file'] : ['read_file', 'edit_file'];
        if (stage2) cfg.agent_types.general.input_modalities = ['text', 'image'];
        fs.writeFileSync(configPath, JSON.stringify(cfg));
      }});
    savedRoot = core.tempRoot;
    if (stage2) evidence.initialLaunchId = core.launchId;
    checkpoint = 'prepare-edit';
    const workspace = stage2 ? path.join(core.configDir, 'workspace') : core.configDir;
    fs.mkdirSync(workspace, {recursive: true});
    const file = path.join(workspace, 'probe.txt');
    fs.writeFileSync(file, source);
    watch = await Rpc.connect(core.wsUrl);
    send = await Rpc.connect(core.wsUrl);
    const call = (method, params, timeout) => acceptance
      ? acceptance.call(core, method, params, timeout)
      : send.request(method, params, timeout);
    const { session } = await call('session.create', { title: 'Edit probe', workspace });
    let independent, alias, aliasFile;
    let independentReplyArrival;
    if (stage2) {
      const alternate = path.join(core.configDir, 'same-workspace-alias');
      fs.symlinkSync(workspace, alternate, process.platform === 'win32' ? 'junction' : 'dir');
      assert.equal(fs.realpathSync.native(alternate), fs.realpathSync.native(workspace));
      aliasFile = path.join(workspace, 'alias-write.txt');
      ({session: independent} = await call('session.create', {title: 'Second session', workspace: alternate}));
      ({session: alias} = await call('session.create', {title: 'Alias writes', workspace: alternate}));
    }
    const clientSendId = randomUUID();
    const jobKey = {sessionId: session.id, clientSendId};
    evidence.edit = jobKey;
    const started = performance.now();
    const hit = Promise.withResolvers();
    let aliasRequestedBeforeCommit = false;
    watch.socket.on('message', (text) => {
      const obj = JSON.parse(text);
      const event = obj.method === 'agent.event' ? obj.params : null;
      if (event?.type === 'tool.call' && event.sessionId === session.id && event.data?.toolName === 'edit_file') {
        hit.resolve(elapsed(started));
      }
      if (stage2 && event?.type === 'tool.call' && event.sessionId === alias.id && event.data?.toolName === 'write_file') {
        aliasRequestedBeforeCommit = fs.readFileSync(file, 'utf8') === source;
      }
    });
    checkpoint = 'file-tool-dispatch';
    const job = call('agent.send', { ...jobKey, text: 'Make the synthetic replacements' }, 180000);
    job.catch(() => {});
    const toolStartMs = await Promise.race([hit.promise, new Promise((_, reject) => {
      const t = setTimeout(() => reject(new Error('No tool-call event')), 20000);
      t.unref();
    })]);
    checkpoint = 'edit-overlap';
    const measured = performance.now();
    const round = async (offset) => {
      const now = performance.now();
      const existingResult = watch.request('core.ping', {}, 165000).then(() => elapsed(now));
      const netResult = tcp(core.url).then(() => elapsed(now));
      const newResult = (async () => {
        const peer = await Rpc.connect(core.wsUrl, 165000);
        const handshake = elapsed(now);
        try { await peer.request('core.ping', {}, 165000); }
        finally { peer.close(); }
        const totalMs = elapsed(now);
        return { handshake, rpcAfterOpenMs: totalMs - handshake, totalMs };
      })();
      const templateResult = watch.request('template.list', {}, 165000).then(() => elapsed(now));
      const [existingWsPingMs, newTcpMs, newWs, templateListMs] = await Promise.all([
        existingResult, netResult, newResult, templateResult,
      ]);
      const sample = { offsetMs: Math.round(now - measured), existingWsPingMs, newTcpMs, newWs, templateListMs };
      if (stage2 && offset === 0) {
        assert(fs.readFileSync(file, 'utf8') === source, 'Immediate old/new WebSocket probes finished after edit commit');
        sample.oldAndNewWsBeforeCommit = true;
      }
      console.log(JSON.stringify({ label, count, sample }));
    };
    const overlap = !stage2 ? [] : [
      call('agent.send', {sessionId: independent.id, text: 'Stage 2 independent reply', clientSendId: randomUUID()})
        .then(result => {
          assert.equal(result.status, 'completed');
          assert.equal(result.finalText, 'Independent reply observed');
          independentReplyArrival = Date.now();
        }),
      call('agent.send', {sessionId: alias.id, text: 'Stage 2 alias write', clientSendId: randomUUID()}, 165000)
        .then(result => {
          assert.equal(result.status, 'completed');
          assert(aliasRequestedBeforeCommit, 'No alias write request was observed while the first file still had its old contents');
          assert(fs.readFileSync(file, 'utf8') === source.replaceAll('old-mark', 'new-mark'),
            'Aliased-workspace write completed before the pending edit committed');
          assert.equal(fs.readFileSync(aliasFile, 'utf8'), 'Alias write finished\n');
          console.log(JSON.stringify({aliasRequestedBeforeCommit, aliasWriteAfterCommit: true,
            windowsJunction: process.platform === 'win32'}));
        }),
    ];
    const operations = [job, ...overlap, ...[0, 100, 1100, 6100].map(async offset => {
      if (offset) await wait(offset);
      await round(offset);
    })];
    let outcome;
    if (stage2) {
      const settled = await Promise.allSettled(operations);
      const labels = ['edit-receipt', 'independent-reply', 'alias-write', 'immediate-ws',
        'ws-after-100ms', 'ws-after-1100ms', 'ws-after-6100ms'];
      evidence.overlapChecks = settled.map((entry, index) => ({check: labels[index],
        status: entry.status, category: entry.reason?.name}));
      const failedCheck = settled.findIndex(entry => entry.status === 'rejected');
      if (failedCheck !== -1) {
        checkpoint = labels[failedCheck];
        throw settled[failedCheck].reason;
      }
      outcome = settled[0].value;
    } else {
      [outcome] = await Promise.all(operations);
    }
    assert.equal(outcome.status, 'completed');
    const changed = fs.readFileSync(file, 'utf8');
    assert.ok(changed === source.replaceAll('old-mark', 'new-mark'), 'all synthetic lines must be replaced');
    console.log(JSON.stringify({ label, bytes: Buffer.byteLength(source), replacements: count, toolStartMs,
      observedWindowMs: elapsed(started), status: outcome.status }));
    if (stage2) {
      const root = core.tempRoot;
      const firstLaunchId = core.launchId;
      checkpoint = 'durable-edit-history';
      const independentHistory = await call('message.query', {sessionId: independent.id, pageSize: 40});
      const independentReply = independentHistory.messages.find(message =>
        message.role === 'assistant' && message.content === 'Independent reply observed');
      const editWriteTime = fs.statSync(file).mtimeMs;
      const independentTiming = {
        independentAssistantCreatedAtMs: independentReply?.createdAt,
        independentCliCompletedAtMs: independentReplyArrival,
        editWrittenAtMs: editWriteTime,
      };
      evidence.independentTiming = independentTiming;
      assert(Number.isSafeInteger(independentReply?.createdAt) && independentReply.createdAt < editWriteTime,
        'Independent assistant message must be recorded before the native edit writes the staged bytes');
      console.log(JSON.stringify({...independentTiming, independentReplyBeforeCommit: true}));
      const {messages} = await call('message.query', {sessionId: session.id, pageSize: 40});
      const serialized = JSON.stringify(messages);
      const readIndex = serialized.indexOf('read-probe-call');
      const editIndex = serialized.indexOf('edit-probe-call');
      assert(readIndex >= 0 && editIndex > readIndex, 'Expected ordered durable read and edit tool records');
      evidence.editMessages = messages;
      evidence.editedFileSha256 = digest(Buffer.from(changed));
      checkpoint = 'gateway-tool-meter-cancel';
      const proof = await acceptance.execute(core, workspace);
      evidence.gateway = proof;
      checkpoint = 'initial-shutdown';
      watch.close();
      send.close();
      await core.stop({keepData: true, requestShutdown: () => acceptance.call(core, 'core.shutdown')});
      assert.equal(core.child.exitCode, 0);
      snapshotLog(core, generation);
      generation = 'restart';
      core = null;
      checkpoint = 'same-root-restart';
      core = await startRealCore({ tempPrefix: 'edit-heartbeat-probe-', restartRoot: root, coreCommand,
        retainOnFailure: true });
      assert.notEqual(core.launchId, firstLaunchId);
      watch = await Rpc.connect(core.wsUrl);
      const receipt = await call('send.status', jobKey);
      assert.equal(receipt.status, 'completed');
      assert.equal(receipt.clientSendId, clientSendId);
      const afterRestart = await call('message.query', {sessionId: session.id, pageSize: 40});
      assert.deepEqual(afterRestart.messages, messages);
      assert.equal(fs.readFileSync(file, 'utf8'), changed);
      console.log(JSON.stringify({ ...jobKey, orderedReadAndEdit: true, restartReceipt: receipt.status,
        persistedMessagesEqual: true, persistedFileEqual: true }));
      checkpoint = 'restarted-gateway-receipts';
      await acceptance.verifyRestart(core, proof);
    }
  } catch (error) {
    if (!stage2) throw error;
    failed = true;
    const report = path.join(evidenceBase, randomUUID());
    fs.mkdirSync(report, {recursive: true});
    // Capture original receipts after failure without sending another edit.
    if (core && evidence.edit) {
      try {
        const receipt = await acceptance.call(core, 'send.status', evidence.edit);
        if (receipt.status === 'completed' && !evidence.editMessages) {
          const {messages} = await acceptance.call(core, 'message.query', {
            sessionId: evidence.edit.sessionId, pageSize: 40,
          });
          const bytes = fs.readFileSync(path.join(core.configDir, 'workspace', 'probe.txt'));
          evidence.editMessages = messages;
          evidence.editedFileSha256 = digest(bytes);
          evidence.capturedAfterFailedAssertion = true;
        }
      } catch {}
    }
    snapshotLog(core ?? {logPath: error.testLogPath, launchId: error.testLaunchId}, generation);
    evidence.root = core?.tempRoot ?? savedRoot ?? error.testRoot;
    evidence.checkpoint = checkpoint;
    evidence.category = error.name;
    evidence.failure = typeof error.code === 'string' ? error.code : undefined;
    evidence.resumeAvailable = typeof evidence.root === 'string' &&
      fs.existsSync(path.join(evidence.root, 'data', 'config.json')) &&
      fs.existsSync(path.join(evidence.root, 'data', 'workspace'));
    for (const entry of logs) writeJson(path.join(report, `core-${entry.generation}.json`), entry);
    writeJson(path.join(report, 'receipts.json'), receipts);
    writeJson(path.join(report, 'failure.json'), evidence);
    console.error(`Stage 2 failed at ${checkpoint} (${error.name}); ${path.join(report, 'failure.json')}`);
    process.exitCode = 1;
  } finally {
    watch?.close();
    send?.close();
    try {
      if (core) await core.stop(acceptance ?
        {keepData: failed, requestShutdown: () => acceptance.call(core, 'core.shutdown')} : undefined);
    } finally {
      gateway.closeAllConnections();
      gateway.close();
    }
  }
}

async function resumePart(coreCommand) {
  const parent = fs.realpathSync.native(process.env.ALIASAGENT_TEST_PARENT ?? os.tmpdir());
  const reportFile = fs.realpathSync.native(args[2]);
  const report = path.dirname(reportFile);
  assert.equal(path.dirname(report), fs.realpathSync.native(evidenceBase));
  assert.equal(path.basename(reportFile), 'failure.json');
  const state = JSON.parse(fs.readFileSync(reportFile, 'utf8'));
  assert.equal(state.manifestSha256, manifestSha256, 'Resume requires the same package manifest');
  const manifest = JSON.parse(fs.readFileSync(path.join(programRoot, 'release-manifest.json'), 'utf8'));
  for (const relative of ['aliasagent.exe', 'core/aliasagent-core.exe', 'core/dartvm.exe',
    'core/alias_agent_core.dill', 'native/sidecar.dll']) {
    const entry = manifest.files.find(file => file.path === relative);
    assert(entry && digest(fs.readFileSync(path.join(programRoot, relative))) === entry.sha256.toLowerCase(),
      `Resume package component does not match the manifest: ${relative}`);
  }
  assert.equal(state.resumeAvailable, true);
  const root = fs.realpathSync.native(state.root);
  assert.equal(path.dirname(root), parent);
  assert(/^edit-heartbeat-probe-[a-z0-9]+$/i.test(path.basename(root)));
  const data = fs.realpathSync.native(path.join(root, 'data'));
  assert.equal(path.dirname(data), root);
  const config = JSON.parse(fs.readFileSync(path.join(data, 'config.json'), 'utf8'));
  assert.deepEqual(Object.keys(config.providers), ['e2e-provider']);
  const providerConfig = config.providers['e2e-provider'];
  assert(providerConfig.api_key === 'e2e-fake-key' && Number.isSafeInteger(state.providerPort) &&
    state.providerPort > 1024 && state.providerPort <= 65535 &&
    providerConfig.base_url === `http://127.0.0.1:${state.providerPort}`, 'Expected only the original loopback fixture');
  const workspace = fs.realpathSync.native(path.join(data, 'workspace'));
  assert.equal(path.dirname(workspace), data);
  const gateway = provider();
  const part = args[4];
  let core;
  let result;
  const round = `${part}-${randomUUID().slice(0, 8)}`;
  try {
    await new Promise((resolve, reject) => {
      gateway.once('error', reject);
      gateway.listen(state.providerPort, '127.0.0.1', resolve);
    });
    core = await startRealCore({tempPrefix: 'edit-heartbeat-probe-', restartRoot: root, coreCommand,
      retainOnFailure: true});
    assert.notEqual(core.launchId, state.initialLaunchId);
    if (part === 'cancel') {
      const cancellation = await acceptance.executeCancellation(core, workspace);
      result = {cancellation};
      writeJson(path.join(report, 'resume-cancel.json'), result);
    } else if (part === 'gateway') {
      result = {gateway: await acceptance.executeGateway(core, workspace)};
      writeJson(path.join(report, 'resume-gateway.json'), result);
    } else {
      const cancelPath = path.join(report, 'resume-cancel.json');
      const previousCancellation = fs.existsSync(cancelPath) ?
        JSON.parse(fs.readFileSync(cancelPath, 'utf8')).cancellation : state.gateway ?? recoveredCancellation(report);
      const gatewayPath = path.join(report, 'resume-gateway.json');
      const previousGateway = fs.existsSync(gatewayPath) ?
        JSON.parse(fs.readFileSync(gatewayPath, 'utf8')).gateway : state.gateway;
      const proof = {};
      if (state.edit) {
        proof.editReceipt = await acceptance.call(core, 'send.status', state.edit);
        if (state.editMessages) {
          assert.equal(proof.editReceipt.status, 'completed');
          const history = await acceptance.call(core, 'message.query', {sessionId: state.edit.sessionId, pageSize: 40});
          assert.deepEqual(matchRetainedFields(history.messages, state.editMessages), state.editMessages);
          assert.equal(digest(fs.readFileSync(path.join(workspace, 'probe.txt'))), state.editedFileSha256);
          proof.editHistoryAndFileMatched = true;
          if (state.capturedAfterFailedAssertion) proof.snapshotCapturedAfterFailure = true;
        }
      }
      if (previousCancellation?.stopKey) {
        proof.cancelReceipt = await acceptance.verifyCancellationRestart(core, previousCancellation);
      }
      if (previousGateway?.original) {
        proof.gatewayRestart = await acceptance.verifyGatewayRestart(core, previousGateway);
      }
      assert(Object.keys(proof).length > 0, 'No original receipt was available at this checkpoint');
      result = proof;
    }
    writeJson(path.join(report, `resume-${round}.json`), {part, result});
    console.log(JSON.stringify({part, isolatedRootRetained: true, evidenceDirectory: report}));
  } catch (error) {
    writeJson(path.join(report, `resume-${round}-failure.json`), {part, category: error.name});
    console.error(`Stage 2 resume failed (${part}, ${error.name}); ${report}`);
    process.exitCode = 1;
  } finally {
    snapshotLog(core, `resume-${round}`);
    for (const entry of logs) writeJson(path.join(report, `core-${entry.generation}.json`), entry);
    writeJson(path.join(report, `receipts-${round}.json`), receipts);
    try {
      if (core) await core.stop({keepData: true, requestShutdown: () => acceptance.call(core, 'core.shutdown')});
    } finally {
      gateway.closeAllConnections();
      gateway.close();
    }
  }
}

function recoveredCancellation(report) {
  const candidates = [];
  for (const name of fs.readdirSync(report)) {
    if (!/^receipts-cancel-[0-9a-f]{8}\.json$/i.test(name)) continue;
    const observed = JSON.parse(fs.readFileSync(path.join(report, name), 'utf8'));
    for (const row of observed) {
      if (row.method !== 'send.status' || row.result.status !== 'completed' ||
          row.result.result?.status !== 'cancelled') continue;
      const sameSession = entry => entry.sessionId === row.sessionId;
      const accepted = observed.some(entry => entry.method === 'agent.cancel' && sameSession(entry) &&
        entry.result.cancelled === true);
      const ended = observed.some(entry => entry.method === 'agent.send' && sameSession(entry) &&
        entry.clientSendId === row.clientSendId && entry.result.status === 'cancelled');
      if (!accepted || !ended) continue;
      const logName = name.replace(/^receipts-/, 'core-resume-');
      const coreLog = path.join(report, logName);
      const beforeLaunchId = fs.existsSync(coreLog) ? JSON.parse(fs.readFileSync(coreLog, 'utf8')).launchId : undefined;
      candidates.push({stopKey: {sessionId: row.sessionId, clientSendId: row.clientSendId}, beforeLaunchId});
    }
  }
  assert(candidates.length <= 1, 'Multiple original cancelled receipts were found');
  return candidates[0];
}

const command = programRoot ? {
  executable: path.join(programRoot, 'core', 'aliasagent-core.exe'),
  args: ['--worker', path.join(programRoot, 'core', 'dartvm.exe'), '--worker-arg=--no-dds',
    `--worker-arg=${path.join(programRoot, 'core', 'alias_agent_core.dill')}`],
  programRoot, port: await availablePort(), webRoot: path.join(programRoot, 'web', 'dist'),
} : host && { executable: path.resolve(host),
  args: ['--worker', path.resolve(vm), `--worker-arg=${path.resolve(worker)}`] };
const label = command ? 'Rust + Dart worker' : 'Dart';
const counts = (stage2 ? '6000' : process.env.EDIT_TEST_COUNTS ?? '200,6000').split(',').map(Number);
assert.ok(counts.every(count => Number.isInteger(count) && count > 0 && count <= 24000),
  'EDIT_TEST_COUNTS must contain comma-separated integers between 1 and 24000');
if (resumeMode) {
  await resumePart(command);
} else {
  for (const count of counts) await sample(label, count, command);
}
