import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import path from 'node:path';
import { createHash, randomUUID } from 'node:crypto';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';

const executeFile = promisify(execFile);
const imageBytes = fs.readFileSync(fileURLToPath(new URL('../../assets/brand/alias-agent-icon-256.png', import.meta.url)));
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const imageHash = digest(imageBytes);
const windowsPath = value => path.normalize(value).toLowerCase();
const successMarker = '[qa-stage2-gateway:vision]';
const cancelMarker = '[qa-stage2-gateway:cancel]';
const sourceText = 'stage2 synthetic gateway reads the right file';
const finalText = 'Stage 2 gateway read and image observed';
const toolId = 'stage2-gateway-read-once';

function event(response, type, fields = {}) {
  response.write(`data: ${JSON.stringify({ type, ...fields })}\n\n`);
}

function startStream(response, inputTokens) {
  response.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' });
  event(response, 'message_start', {
    message: { id: 'qa-stage2', role: 'assistant', model: 'e2e-model',
      type: 'message', content: [], usage: { input_tokens: inputTokens, cache_read_input_tokens: 2 } },
  });
}

function textDelta(response, text) {
  event(response, 'content_block_start', { index: 0, content_block: { type: 'text', text: '' } });
  event(response, 'content_block_delta', { index: 0, delta: { type: 'text_delta', text } });
  event(response, 'content_block_stop', { index: 0 });
}

function finishStream(response, reason, outputTokens) {
  event(response, 'message_delta', { delta: { stop_reason: reason }, usage: { output_tokens: outputTokens } });
  event(response, 'message_stop');
  response.end();
}

async function listenOwner(address) {
  const netstat = path.join(process.env.SystemRoot, 'System32', 'netstat.exe');
  const { stdout } = await executeFile(netstat, ['-ano', '-p', 'TCP'], { windowsHide: true, timeout: 5000 });
  for (const line of stdout.split(/\r?\n/)) {
    const [kind, local, remote, , pid] = line.trim().split(/\s+/);
    if (kind === 'TCP' && local === `127.0.0.1:${address.clientPort}` &&
        remote === `127.0.0.1:${address.serverPort}`) return Number(pid);
  }
  return null;
}

async function deadline(promise, ms, message) {
  let timer;
  try {
    return await Promise.race([promise, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(message)), ms);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

export function gatewayAcceptance(cliPath, programRoot, { observe } = {}) {
  const cli = fs.realpathSync.native(cliPath);
  const program = fs.realpathSync.native(programRoot);
  assert.equal(path.dirname(cli).toLowerCase(), program.toLowerCase(), 'CLI must come from the selected program root');
  const artifactPaths = {
    cli, host: path.join(program, 'core', 'aliasagent-core.exe'), vm: path.join(program, 'core', 'dartvm.exe'),
    kernel: path.join(program, 'core', 'alias_agent_core.dill'), sidecar: path.join(program, 'native', 'sidecar.dll'),
  };
  for (const artifact of Object.values(artifactPaths)) {
    assert.equal(windowsPath(fs.realpathSync.native(artifact)), windowsPath(artifact), 'Selected program artifact was redirected');
  }
  const started = Promise.withResolvers();
  const cancelled = Promise.withResolvers();
  let fixtureError, modelStarts = 0, toolResults = 0, imageConfirmed = false, heldRequests = 0;
  let nativeCloseBeforeCompleted = false;
  let launchId;
  let expectedHostPid;

  async function call(core, method, params) {
    const args = ['--profile', 'test', '--port', new URL(core.url).port, '--config', core.configPath, 'call', method];
    if (params === undefined) args.push('--empty');
    const child = spawn(cli, args, {
      cwd: program,
      env: {
        ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
          !/token|key|secret|credential|password|^aliasagent_/i.test(key))),
        ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: core.configDir,
      },
      stdio: ['pipe', 'pipe', 'pipe'],
      windowsHide: true,
    });
    const chunks = [];
    const errors = [];
    let size = 0;
    let errorSize = 0;
    child.stdout.on('data', chunk => {
      size += chunk.length;
      if (size > 4 * 1024 * 1024) child.kill();
      else chunks.push(chunk);
    });
    child.stderr.on('data', chunk => {
      errorSize += chunk.length;
      if (errorSize <= 64 * 1024) errors.push(chunk);
    });
    child.stdin.on('error', () => {});
    child.stdin.end(params === undefined ? undefined : JSON.stringify(params));
    const [exit] = await deadline(once(child, 'close'), method === 'agent.send' ? 180000 : 20000,
      'Management CLI exceeded timeout: ' + method).finally(() => {
      if (child.exitCode === null && child.signalCode === null) child.kill();
    });
    const observedMethod = ['send.status', 'agent.send', 'agent.cancel'].includes(method);
    if (exit !== 0 && observe && observedMethod) {
      const lastLine = Buffer.concat(errors).toString('utf8').trim().split(/\r?\n/).at(-1);
      const envelope = errorSize <= 64 * 1024 && lastLine
        ? (() => { try { return JSON.parse(lastLine); } catch { return null; } })()
        : null;
      const error = envelope?.error;
      await observe(method, params, { exitCode: exit, error: {
        kind: Number.isSafeInteger(error?.code) ? 'json-rpc' : 'cli-exit',
        ...(Number.isSafeInteger(error?.code) && {code: error.code}),
      } });
    }
    assert.equal(exit, 0, 'Management CLI failed: ' + method);
    const result = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    if (observe && observedMethod) {
      await observe(method, params, result);
    }
    return result;
  }

  function handle(body, request, response) {
    const blocks = Array.isArray(body.messages) ? body.messages.flatMap(message =>
      Array.isArray(message.content) ? message.content : [{ type: 'text', text: message.content }]) : [];
    const isPositive = blocks.some(block => block.type === 'text' && block.text?.includes(successMarker));
    const isCancelled = blocks.some(block => block.type === 'text' && block.text?.includes(cancelMarker));
    if (!isPositive && !isCancelled) return false;
    void (async () => {
      assert.equal(request.method, 'POST');
      assert.equal(request.url, '/v1/messages');
      assert.equal(body.stream, true);
      if (isCancelled) {
        heldRequests++;
        assert.equal(heldRequests, 1, 'Cancellation request must not be replayed');
        const { remotePort: clientPort, localPort: serverPort } = request.socket;
        startStream(response, 7);
        textDelta(response, 'Stage 2 stream starts before cancellation');
        response.once('close', () => {
          nativeCloseBeforeCompleted = !response.writableEnded;
          cancelled.resolve(nativeCloseBeforeCompleted);
        });
        started.resolve({clientPort, serverPort});
        return true;
      }

      modelStarts++;
      assert.equal(await listenOwner({ clientPort: request.socket.remotePort, serverPort: request.socket.localPort }),
        expectedHostPid, 'Gateway TCP peer is not the Rust host process');
      const image = blocks.find(block => block.type === 'image');
      assert.equal(image?.source?.media_type, 'image/png');
      assert.equal(digest(Buffer.from(image.source.data, 'base64')), imageHash, 'Gateway did not receive original image bytes');
      imageConfirmed = true;
      const results = blocks.filter(block => block.type === 'tool_result' && block.tool_use_id === toolId);
      const hasTool = results.length > 0;
      if (hasTool) {
        assert.equal(++toolResults, 1);
        assert.equal(results.length, 1);
        assert(!results[0].is_error && JSON.stringify(results[0].content).includes(sourceText));
        startStream(response, 17);
        textDelta(response, finalText);
        finishStream(response, 'end_turn', 5);
      } else {
        startStream(response, 11);
        textDelta(response, 'Stage 2 will read the requested file');
        event(response, 'content_block_start', { index: 1,
          content_block: { type: 'tool_use', id: toolId, name: 'read_file', input: {} } });
        event(response, 'content_block_delta', { index: 1,
          delta: { type: 'input_json_delta', partial_json: '{"path":"stage2-gateway-read.txt"}' } });
        event(response, 'content_block_stop', { index: 1 });
        finishStream(response, 'tool_use', 3);
      }
    })().catch(error => {
      fixtureError ??= error;
      response.destroy();
    });
    return true;
  }

  async function executeGateway(core, workspace) {
    launchId = core.launchId;
    expectedHostPid = core.child.pid;
    const time = performance.now();
    const positive = await call(core, 'session.create', { title: 'Stage 2 gateway image and tool', workspace });
    fs.writeFileSync(path.join(workspace, 'stage2-gateway-read.txt'), sourceText, { flag: 'wx' });
    const uploaded = await call(core, 'attachment.upload', {
      filename: 'stage2-gateway-image.png', base64: imageBytes.toString('base64'),
    });
    assert.equal(uploaded.mediaType, 'image/png');
    const original = { sessionId: positive.session.id, clientSendId: randomUUID() };
    const completed = await call(core, 'agent.send', {
      ...original, text: successMarker, attachments: [uploaded.path], expectImagesSupported: true,
    });
    if (fixtureError) throw fixtureError;
    assert.equal(completed.status, 'completed');
    assert.equal(completed.finalText, finalText);
    assert.equal(modelStarts, 2);
    assert.equal(toolResults, 1);
    assert(imageConfirmed);
    assert(fs.readFileSync(core.logPath, 'utf8').includes('host_execution=v1 gateway_model_started'),
      'Rust HostExecution v1 start diagnostic was not emitted');
    assert.deepEqual(
      [completed.metering.input_tokens, completed.metering.output_tokens,
        completed.metering.requests, completed.metering.tool_calls],
      [28, 8, 2, 1], 'Expected real provider token metering across both model steps',
    );

    const completedReceipt = await call(core, 'send.status', original);
    assert.equal(completedReceipt.status, 'completed');
    const before = await call(core, 'message.query', { sessionId: original.sessionId, pageSize: 40 });
    const toolIndex = before.messages.findIndex(message => JSON.stringify(message.toolCalls)?.includes(toolId));
    const finalIndex = before.messages.findIndex(message => message.content === finalText);
    assert(toolIndex >= 0 && toolIndex < finalIndex);
    assert(before.messages.some(message => message.attachments.some(attachment =>
      windowsPath(attachment) === windowsPath(uploaded.path))));
    return { original, path: uploaded.path, before: before.messages, beforeLaunchId: core.launchId,
      elapsedBeforeRestartMs: Math.round(performance.now() - time), metering: completed.metering };
  }

  async function execute(core, workspace) {
    const positive = await executeGateway(core, workspace);
    return { ...positive, ...await executeCancellation(core, workspace) };
  }

  async function executeCancellation(core, workspace) {
    launchId = core.launchId;
    const stopSession = await call(core, 'session.create', { title: 'Stage 2 gateway cancellation', workspace });
    const stopKey = { sessionId: stopSession.session.id, clientSendId: randomUUID() };
    const active = call(core, 'agent.send', { ...stopKey, text: cancelMarker });
    active.catch(() => {});
    const socket = await deadline(started.promise, 15000, 'Gateway cancellation SSE was not opened');
    assert.equal(await listenOwner(socket), core.child.pid, 'Gateway TCP peer is not the Rust host process');
    assert(fs.readFileSync(core.logPath, 'utf8').includes('host_execution=v1 gateway_model_started'),
      'Rust HostExecution v1 start diagnostic was not emitted');
    const cancelStarted = performance.now();
    const reply = await call(core, 'agent.cancel', { sessionId: stopKey.sessionId });
    assert.equal(reply.cancelled, true);
    assert.equal(await deadline(cancelled.promise, 12000, 'Rust did not close the native model stream'), true);
    assert.equal((await active).status, 'cancelled');
    const cancellationMs = Math.round(performance.now() - cancelStarted);
    const cancelledReceipt = await call(core, 'send.status', stopKey);
    assert.equal(cancelledReceipt.status, 'completed');
    assert.equal(cancelledReceipt.result?.status, 'cancelled');
    assert.equal(heldRequests, 1);
    return { stopKey, cancellationMs, beforeLaunchId: core.launchId, nativeCloseBeforeCompleted };
  }

  async function verifyCancellationRestart(core, proof) {
    const previousLaunchId = proof.beforeLaunchId ?? launchId;
    if (previousLaunchId) assert.notEqual(core.launchId, previousLaunchId);
    const cancellation = await call(core, 'send.status', proof.stopKey);
    assert.equal(cancellation.status, 'completed');
    assert.equal(cancellation.result?.status, 'cancelled');
    assert.equal(cancellation.clientSendId, proof.stopKey.clientSendId);
    return cancellation;
  }

  async function verifyGatewayRestart(core, proof) {
    expectedHostPid = core.child.pid;
    const priorLaunch = proof.beforeLaunchId ?? launchId;
    if (priorLaunch) assert.notEqual(core.launchId, priorLaunch);
    const result = await call(core, 'send.status', proof.original);
    assert.equal(result.status, 'completed');
    const previousCalls = modelStarts;
    const previousResults = toolResults;
    const replay = await call(core, 'agent.send', {
      ...proof.original, text: successMarker, attachments: [proof.path], expectImagesSupported: true,
    });
    assert.equal(replay.status, 'completed');
    assert.equal(modelStarts, previousCalls, 'Restart replay called the provider again');
    assert.equal(toolResults, previousResults, 'Restart replay repeated the tool');
    const query = await call(core, 'message.query', { sessionId: proof.original.sessionId, pageSize: 40 });
    assert.deepEqual(query.messages, proof.before);
    const attachment = await call(core, 'attachment.read', { path: proof.path });
    assert.equal(digest(Buffer.from(attachment.base64, 'base64')), imageHash);
    return { completedReceipt: result.status, historyEqual: true, imageBytesEqual: true, replayModelCalls: 0 };
  }

  async function verifyRestart(core, proof) {
    const positive = await verifyGatewayRestart(core, proof);
    const cancellation = await verifyCancellationRestart(core, proof);
    console.log(JSON.stringify({
      stage2GatewayVertical: true, configuredProgramRoot: true, nativeTcpOwnedByRust: true,
      provider: 'synthetic-loopback-sse', modelStarts, toolResults,
      cancelledStreamClosed: proof.nativeCloseBeforeCompleted,
      ...positive, cancelledReceipt: cancellation.result.status, metering: proof.metering, cancellationMs: proof.cancellationMs,
      elapsedBeforeRestartMs: proof.elapsedBeforeRestartMs,
      sha256: Object.fromEntries(Object.entries(artifactPaths).map(([name, file]) => [name, digest(fs.readFileSync(file))])),
      ids: { completed: proof.original, cancelled: proof.stopKey },
    }));
  }

  return { call, handle, execute, executeGateway, verifyGatewayRestart, executeCancellation,
    verifyCancellationRestart, verifyRestart };
}
