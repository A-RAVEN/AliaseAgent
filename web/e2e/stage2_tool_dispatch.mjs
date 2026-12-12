import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { gatewayAcceptance } from './edit_heartbeat_stage2_gateway.mjs';
import { startRealCore } from './real_core.mjs';

const [rootArg, mode] = process.argv.slice(2);
assert(rootArg && (mode === undefined || mode === '--preflight') && process.argv.length <= 4,
  'node web/e2e/stage2_tool_dispatch.mjs <isolated-release-dir> [--preflight]');
const programRoot = fs.realpathSync.native(rootArg);
const manifestPath = path.join(programRoot, 'release-manifest.json');
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
assert.equal(manifest.transport, 'rust');
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
function component(field, expected) {
  assert.equal(manifest[field], expected);
  const file = path.join(programRoot, expected);
  assert.equal(fs.realpathSync.native(file).toLowerCase(), file.toLowerCase());
  assert(manifest.files.some(entry => entry.path === expected && entry.sha256.toLowerCase() === hash(file)));
  return file;
}
const host = component('host', 'core/aliasagent-core.exe');
const runtime = component('runtime', 'core/dartvm.exe');
const worker = component('core', 'core/alias_agent_core.dill');
const cli = component('cli', 'aliasagent.exe');
const webRoot = path.join(programRoot, 'web', 'dist');
const index = path.join(webRoot, 'index.html');
const sidecar = path.join(programRoot, 'native', 'sidecar.dll');
for (const [entryPath, absolute] of [['web/dist/index.html', index], ['native/sidecar.dll', sidecar]]) {
  assert.equal(fs.realpathSync.native(absolute).toLowerCase(), absolute.toLowerCase());
  assert(manifest.files.some(entry => entry.path === entryPath && entry.sha256.toLowerCase() === hash(absolute)));
}
const artifacts = { version: manifest.version, manifestSha256: hash(manifestPath),
  hostSha256: hash(host), workerSha256: hash(worker), sidecarSha256: hash(sidecar) };
if (mode === '--preflight') {
  console.log(JSON.stringify({ stage2ToolDispatchPreflight: true, ...artifacts }));
  process.exit(0);
}
const { call } = gatewayAcceptance(cli, programRoot);
const oldText = 'QA-DISPATCH-ORIGINAL';
const otherText = 'QA-DISPATCH-OTHER';
const newText = 'QA-DISPATCH-WRITTEN';
const finalText = 'Ordered tool round persisted';
const tools = [
  {id: 'dispatch-read-first', name: 'read_file', input: {path: 'target.txt'}},
  {id: 'dispatch-read-other', name: 'read_file', input: {path: 'other.txt'}},
  {id: 'dispatch-write', name: 'write_file', input: {path: 'target.txt', content: newText}},
  {id: 'dispatch-read-after', name: 'read_file', input: {path: 'target.txt'}},
];
const expectedIds = tools.map(tool => tool.id);
let core, sessionId, clientSendId, providerFailure;
let modelRequests = 0;
let commitProjections = 0;
let storedBeforeNextModel;

function sse(response, type, payload = {}) {
  response.write(`data:${JSON.stringify({type, ...payload})}\n\n`);
}
function start(response, inputTokens) {
  response.writeHead(200, {'Content-Type': 'text/event-stream'});
  sse(response, 'message_start', {message: {role: 'assistant', content: [], usage: {input_tokens: inputTokens}}});
}
function finish(response, stopReason, outputTokens) {
  sse(response, 'message_delta', {delta: {stop_reason: stopReason}, usage: {output_tokens: outputTokens}});
  sse(response, 'message_stop');
  response.end();
}
function assertResults(results, render) {
  assert.equal(results.length, 4);
  for (const result of results) assert(!result.is_error && !result.result?.is_error &&
    (result.status === undefined || result.status === 'done'));
  const [first, second, write, after] = results.map(render);
  assert(first.includes(oldText) && !first.includes(newText), 'First read did not own the original content');
  assert(second.includes(otherText), 'Second read did not own the other file');
  const writtenPath = path.join(core.configDir, 'dispatch-fixture', 'target.txt').replaceAll('\\', '/');
  assert(write.includes('Wrote ' + writtenPath + ' (' + Buffer.byteLength(newText) + ' bytes)'),
    'Write result did not report the committed target and byte count');
  assert(after.includes(newText) && !after.includes(oldText), 'Final read did not see the committed write');
}
function storedToolRow(messages) {
  const rows = messages.filter(row => Array.isArray(row.toolCalls) &&
    row.toolCalls.some(tool => tool.id === expectedIds[0]));
  assert(rows.length === 1 || rows.length === 2, 'Missing or duplicated durable tool round');
  const round = rows.find(row => row.content !== finalText);
  assert(round && round.sessionId === sessionId && round.role === 'assistant');
  assert.deepEqual(round.toolCalls.map(tool => tool.id), expectedIds);
  assertResults(round.toolCalls, tool => JSON.stringify(tool.result));
  for (const row of rows) assert.equal(row.sessionId, sessionId);
  return {id: round.id, seq: round.seq, toolCalls: round.toolCalls};
}

const provider = http.createServer(async (request, response) => {
  try {
    assert.equal(request.method, 'POST');
    assert.equal(request.url, '/v1/messages');
    assert.equal(request.headers['x-api-key'], 'e2e-fake-key');
    const chunks = [];
    let bytes = 0;
    for await (const chunk of request) {
      bytes += chunk.length;
      assert(bytes < 1024 * 1024);
      chunks.push(chunk);
    }
    const body = JSON.parse(Buffer.concat(chunks));
    assert.equal(body.stream, true);
    assert.equal(body.model, 'e2e-model');
    const number = ++modelRequests;
    const blocks = body.messages.flatMap(row => Array.isArray(row.content) ? row.content : []);
    const results = blocks.filter(block => block.type === 'tool_result');
    if (number === 1) {
      assert.equal(results.length, 0);
      start(response, 31);
      for (const [index, {id, name, input}] of tools.entries()) {
        const content_block = {type: 'tool_use', id, name, input: {}};
        sse(response, 'content_block_start', {index, content_block});
        sse(response, 'content_block_delta', {index, delta: {type: 'input_json_delta', partial_json: JSON.stringify(input)}});
        sse(response, 'content_block_stop', {index});
      }
      finish(response, 'tool_use', 5);
      return;
    }
    assert.equal(number, 2, 'Provider received a duplicate next projection');
    assert.deepEqual(blocks.filter(block => block.type === 'tool_use').map(block => block.id), expectedIds);
    assert.deepEqual(results.map(block => block.tool_use_id), expectedIds);
    assertResults(results, block => JSON.stringify(block.content));

    // Check durable history from another management CLI before responding to
    // the post-tool projection, rather than observing only the final turn.
    const firstProjection = await call(core, 'message.query', { sessionId, pageSize: 40 });
    storedBeforeNextModel = storedToolRow(firstProjection.messages);
    assert.equal(firstProjection.messages.filter(row =>
      Array.isArray(row.toolCalls) && row.toolCalls.some(tool => tool.id === expectedIds[0])).length, 1);
    commitProjections++;
    start(response, 37);
    sse(response, 'content_block_start', {index: 0, content_block: {type: 'text', text: ''}});
    sse(response, 'content_block_delta', {index: 0, delta: {type: 'text_delta', text: finalText}});
    sse(response, 'content_block_stop', {index: 0});
    finish(response, 'end_turn', 7);
  } catch (error) {
    providerFailure ??= error;
    response.destroy();
  }
});

async function listen(server) {
  return await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve(server.address().port));
  });
}

try {
  const modelPort = await listen(provider);
  const reservation = net.createServer();
  const port = await listen(reservation);
  await new Promise((resolve, reject) => reservation.close(error => error ? reject(error) : resolve()));
  core = await startRealCore({
    tempPrefix: 'stage2-tool-dispatch-',
    retainOnFailure: true,
    providerBaseUrl: `http://127.0.0.1:${modelPort}`,
    coreCommand: {
      executable: host, args: ['--worker', runtime, '--worker-arg=--no-dds', '--worker-arg=' + worker],
      programRoot, webRoot, port,
    },
    prepareConfig(configPath) {
      const config = JSON.parse(fs.readFileSync(configPath, 'utf8'));
      config.agent_types.general.tools = ['read_file', 'write_file'];
      config.tool = { parallel_max: 2 };
      config.core.health = { vm_service: false };
      fs.writeFileSync(configPath, JSON.stringify(config));
    },
  });
  const workspace = path.join(core.configDir, 'dispatch-fixture');
  fs.mkdirSync(workspace);
  fs.writeFileSync(path.join(workspace, 'target.txt'), oldText, {flag: 'wx'});
  fs.writeFileSync(path.join(workspace, 'other.txt'), otherText, {flag: 'wx'});
  sessionId = (await call(core, 'session.create', {title: 'Stage 2 ordered tool dispatch', workspace})).session.id;
  clientSendId = randomUUID();
  const identity = {sessionId, clientSendId};
  const started = performance.now();
  const reply = await call(core, 'agent.send', {...identity, text: 'Run the isolated ordered tool batch.'});
  if (providerFailure) throw providerFailure;
  assert.equal(reply.status, 'completed');
  assert.equal(reply.finalText, finalText);
  assert.deepEqual([reply.metering.requests, reply.metering.tool_calls, reply.metering.input_tokens,
    reply.metering.output_tokens], [2, 4, 68, 12]);
  assert.equal(fs.readFileSync(path.join(workspace, 'target.txt'), 'utf8'), newText);
  assert.equal(fs.readFileSync(path.join(workspace, 'other.txt'), 'utf8'), otherText);
  const receipt = await call(core, 'send.status', identity);
  assert.equal(receipt.status, 'completed');
  assert.equal(receipt.clientSendId, clientSendId);
  assert.equal(receipt.sessionId, sessionId);
  assert.equal(receipt.result?.status, 'completed');
  assert.equal(receipt.result?.finalText, finalText);
  const history = await call(core, 'message.query', {sessionId, pageSize: 40});
  assert.deepEqual(storedToolRow(history.messages), storedBeforeNextModel);
  const answer = history.messages.find(row => row.content === finalText);
  assert(answer && answer.sessionId === sessionId && answer.seq > storedBeforeNextModel.seq);
  assert.equal(modelRequests, 2);
  assert.equal(commitProjections, 1);
  const logs = fs.readFileSync(core.logPath, 'utf8');
  assert.equal((logs.match(/host_execution=v1 gateway_model_started/g) ?? []).length, 2);
  const elapsedMs = Math.round(performance.now() - started);
  await core.stop({keepData: true, requestShutdown: () => call(core, 'core.shutdown')});
  assert.equal(core.child.exitCode, 0);
  console.log(JSON.stringify({ stage2ToolDispatch: true, ...artifacts, ...identity, toolIds: expectedIds,
    rustHostExecution: 'v1', modelRequests, commitProjections, committedBeforeNextModel: true,
    orderedDurableResults: true, readAfterWrite: true, receipt: receipt.status,
    metering: reply.metering, elapsedMs, testRoot: core.tempRoot }));
} catch (error) {
  const failure = providerFailure ?? error;
  const clean = {kind: failure.name, sessionId, clientSendId, modelRequests, commitProjections,
    testRoot: core?.tempRoot ?? error.testRoot};
  console.error(JSON.stringify(clean));
  throw failure;
} finally {
  try {
    if (core && core.child.exitCode === null && core.child.signalCode === null) {
      await core.stop({keepData: true, requestShutdown: () => call(core, 'core.shutdown')});
    }
  } finally {
    provider.closeAllConnections();
    provider.close();
  }
}
