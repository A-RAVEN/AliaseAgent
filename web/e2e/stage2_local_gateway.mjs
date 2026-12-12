import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { startRealCore } from './real_core.mjs';

const [directory, model, reportFile, resumeReport] = process.argv.slice(2);
assert(directory && model && reportFile, 'Usage: node stage2_local_gateway.mjs <release> <local Magpie model> <report.json> [previous-failure.json]');
assert(!fs.existsSync(reportFile), 'Choose a new report');
const programRoot = fs.realpathSync.native(directory);
const manifest = JSON.parse(fs.readFileSync(path.join(programRoot, 'release-manifest.json')));
const magpie = 'http://127.0.0.1:3425';
const previous = resumeReport ? JSON.parse(fs.readFileSync(resumeReport)) : null;
if (previous) {
  assert(!previous.passed && previous.check === 'send' && previous.model === model && previous.sessionId);
  const root = fs.realpathSync.native(previous.isolatedRoot);
  assert.equal(path.dirname(root), fs.realpathSync.native(process.env.ALIASAGENT_TEST_PARENT ?? os.tmpdir()));
  assert(/^aliasagent-stage2-live-[a-z0-9]+$/i.test(path.basename(root)));
  const config = JSON.parse(fs.readFileSync(path.join(root, 'data/config.json')));
  assert.equal(config.providers['e2e-provider'].base_url, magpie);
  assert.equal(config.agent_types.general.model, model);
}
const catalog = await fetch(magpie + '/v1/models', { signal: AbortSignal.timeout(3500) });
assert(catalog.ok && (await catalog.json()).data.some(entry => entry.id === model));
const reserve = net.createServer();
await new Promise((resolve, reject) => reserve.once('error', reject).listen(0, '127.0.0.1', resolve));
const port = reserve.address().port;
await new Promise(resolve => reserve.close(resolve));
const cli = path.join(programRoot, manifest.cli);
const proof = { version: manifest.version, model, port, check: 'start', passed: false };
let core;
function call(method, params) {
  const args = ['--profile', 'test', '--port', String(port), '--config', core.configPath, 'call', method];
  if (!params) args.push('--empty');
  return new Promise((resolve, reject) => {
    const child = execFile(cli, args, {windowsHide: true, cwd: programRoot, timeout: 120000,
      env: {...Object.fromEntries(Object.entries(process.env).filter(([name]) =>
        !/token|key|secret|credential|password|^aliasagent_/i.test(name))),
        ALIASAGENT_DATA_ROOT: core.configDir, ALIASAGENT_PROFILE: 'test'}},
      (error, stdout, stderr) => {
        if (error) {
          const failure = new Error('CLI failed at ' + method + ' (code ' + error.code + ')');
          const lines = (stderr + '\n' + stdout).split(/\r?\n/);
          for (const line of lines) {
            try {
              const parsed = JSON.parse(line);
              const code = parsed?.error?.code;
              if (Number.isInteger(code)) {
                failure.rpcCode = code;
                if (method === 'template.save' && code === -32602) {
                  failure.validation = String(parsed.error.message).slice(0, 200);
                }
              }
              if (error.code === 2 && typeof parsed?.error === 'string' &&
                  parsed.error.includes('方法或参数无效') && parsed.error.includes(method)) {
                failure.catalogRejected = true;
              }
            } catch { /* CLI diagnostic lines are kept out of the evidence. */ }
          }
          return reject(failure);
        }
        try { resolve(JSON.parse(stdout)); } catch (error) { reject(error); }
      });
    child.stdin.on('error', () => {});
    child.stdin.end(params && JSON.stringify(params));
  });
}

try {
  core = await startRealCore({tempPrefix: 'aliasagent-stage2-live-', restartRoot: previous?.isolatedRoot, retainOnFailure: true,
    providerBaseUrl: magpie, coreCommand: {executable: path.join(programRoot, manifest.host),
      args: ['--worker', path.join(programRoot, manifest.runtime), '--worker-arg=--no-dds',
        '--worker-arg=' + path.join(programRoot, manifest.core)],
      port, programRoot, webRoot: path.join(programRoot, manifest.webRoot)}});
  const workspace = path.join(core.configDir, 'workspace');
  fs.mkdirSync(workspace, {recursive: true});
  const file = path.join(workspace, 'stage2-check.txt');
  const content = previous ? fs.readFileSync(file, 'utf8') : 'QA-' + randomUUID();
  assert(/^QA-[a-f0-9-]{36}$/.test(content));
  let sessionId = previous?.sessionId;
  if (previous) {
    const receipt = await call('send.status', {sessionId, clientSendId: previous.clientSendId});
    assert.equal(receipt.status, 'failed');
    proof.previousFailureReadById = previous.clientSendId;
  } else {
    fs.writeFileSync(file, content, {flag: 'wx'});
    proof.check = 'public-private-boundary';
    await assert.rejects(call('execution.command', {}), error => error.catalogRejected || error.rpcCode === -32601);
    proof.publicCliRejectedPrivateCommand = true;
    proof.check = 'template';
    await call('template.save', {name: 'general', originalName: 'general', provider: 'e2e-provider', model,
      tools: ['read_file'], maxContextTokens: 64000, inputModalities: ['text']});
    sessionId = (await call('session.create', {title: '阶段二实际网关读取校验', workspace})).session.id;
  }
  proof.check = 'send';
  const key = {sessionId, clientSendId: randomUUID()};
  Object.assign(proof, key);
  const result = await call('agent.send', {...key,
    text: '请调用 read_file 读取当前工作目录下的 stage2-check.txt，把文件的完整内容写入最终回复。'});
  proof.status = result.status;
  proof.metering = result.metering;
  if (result.status !== 'completed') {
    const reason = String(result.error ?? '');
    proof.httpStatus = reason.match(/\b[45]\d\d\b/)?.[0] ?? null;
    proof.category = reason.includes('stream ended before terminal event') ? 'missing_stream_terminal' :
      /authentication failed/i.test(reason) ? 'authentication_failed' : 'model_turn_error';
    throw new Error('Actual provider turn failed');
  }
  proof.check = 'readback';
  assert(result.finalText.includes(content), 'Reply omitted the actual random file content');
  const {messages} = await call('message.query', {sessionId, pageSize: 30});
  assert(messages.some(item => JSON.stringify(item.toolCalls)?.includes('read_file')));
  assert.equal((await call('send.status', key)).status, 'completed');
  const diagnostics = fs.readFileSync(core.logPath, 'utf8');
  assert(diagnostics.includes('host_execution=v1 gateway_model_started'));
  proof.sseTerminals = (diagnostics.match(/content-type=text\/event-stream, end=message_stop/g) ?? []).length;
  assert(proof.sseTerminals >= 2, 'Expected a terminal SSE for the tool and its follow-up');
  Object.assign(proof, {passed: true, check: 'completed', fileSha256: createHash('sha256').update(content).digest('hex')});
} finally {
  try {
    if (core) await core.stop({keepData: Boolean(previous) || !proof.passed, requestShutdown: () => call('core.shutdown')});
  } finally {
    if (core && !proof.passed) proof.isolatedRoot = core.tempRoot;
    fs.writeFileSync(reportFile, JSON.stringify(proof, null, 2) + '\n', {flag: 'wx'});
  }
}
