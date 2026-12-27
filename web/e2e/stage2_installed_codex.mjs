import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { execFile, spawn, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { StringDecoder } from 'node:string_decoder';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { findPowerShell } from './edge.mjs';

const [mode, releaseArg, codexArg, outputArg, previousCore] = process.argv.slice(2);
const storage = mode === '--storage';
const upgrading = storage && !!previousCore;
const action = storage ? 'group_route' : 'read_file';
assert(['--preflight', '--run', '--storage'].includes(mode) && releaseArg && codexArg && outputArg,
  'node web/e2e/stage2_installed_codex.mjs --preflight|--run|--storage <release-directory> <absolute-installed-codex.exe> <new-evidence-root> [prior-native-core.exe]');
assert(path.isAbsolute(codexArg), 'Use a verified absolute Codex executable');
const release = fs.realpathSync(releaseArg);
const codex = fs.realpathSync(codexArg);
const output = path.resolve(outputArg);
assert(!fs.existsSync(output), 'Use a new evidence directory');
const manifestFile = path.join(release, 'release-manifest.json');
const manifest = JSON.parse(fs.readFileSync(manifestFile, 'utf8'));
assert.equal(manifest.transport, 'rust');
const hostExe = path.join(release, manifest.host);
assert.equal(manifest.nativeRust, true);
const workerFile = path.join(release, manifest.worker);
const cli = path.join(release, manifest.cli);
const web = path.join(release, manifest.webRoot);
for (const file of [hostExe, workerFile, cli, codex, path.join(web, 'index.html')]) fs.accessSync(file);
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const binaries = { manifestSha256: hash(manifestFile), hostSha256: hash(hostExe),
  workerSha256: hash(workerFile), codexSha256: hash(codex), cliSha256: hash(cli) };
for (const name of [manifest.host, manifest.worker, manifest.cli]) {
  assert.equal(hash(path.join(release, name)),
    manifest.files.find(file => file.path === name)?.sha256.toLowerCase());
}
if (mode === '--preflight') {
  console.log(JSON.stringify({ preflight: true, ...binaries }));
  process.exit(0);
}

fs.mkdirSync(output, { recursive: false });
const home = path.join(output, 'home');
const data = path.join(home, '.aliasagent');
const workspace = path.join(data, 'workspace');
const temp = path.join(output, 'temp');
const desktopHome = path.join(home, '.codex');
const codexHome = storage ? path.join(data, 'codex') : desktopHome;
const filename = 'qa-stage2-read.txt';
const marker = 'QA_STAGE2_RUST_CODEX_READ_VALIDATED';
const model = 'gpt-5.3-codex';
for (const dir of [workspace, temp, codexHome, desktopHome]) fs.mkdirSync(dir, { recursive: true });
fs.writeFileSync(path.join(workspace, filename), marker + '\n');
const canary = path.join(desktopHome, 'personal.txt');
fs.writeFileSync(canary, 'desktop-only');
function checkDesktop() {
  if (!storage) return;
  if (!upgrading) assert.deepEqual(fs.readdirSync(desktopHome), ['personal.txt'], 'Desktop Codex storage changed');
  assert.equal(fs.readFileSync(canary, 'utf8'), 'desktop-only');
}
const system = process.env.SystemRoot;
const baseEnv = {
  SystemRoot: system, WINDIR: system, ComSpec: path.join(system, 'System32/cmd.exe'),
  Path: path.join(system, 'System32'), TEMP: temp, TMP: temp,
  USERPROFILE: home, LOCALAPPDATA: home, APPDATA: home, HOME: home,
  CODEX_HOME: desktopHome, ...(storage && {CODEX_SQLITE_HOME: desktopHome}), LOCAL_CAPTURE_TOKEN: 'fixture-loopback-only',
  HTTP_PROXY: 'http://127.0.0.1:1', HTTPS_PROXY: 'http://127.0.0.1:1',
  NO_PROXY: '127.0.0.1,localhost,::1',
};
const config = path.join(data, 'config.json');
const toolProvider = 'qa-codex-loopback';
const template = 'qa-codex-read';
const powershell = path.join(system, 'System32/WindowsPowerShell/v1.0/powershell.exe');
const exec = promisify(execFile);
const diagnostics = path.join(output, 'diagnostics');
fs.mkdirSync(diagnostics);
let round;
let serverFailure;
let responseNo = 0;
let launchNo = 0;
let cliNo = 0;
let latestLaunch;
const httpObservations = [];

function redact(line) {
  return line.replace(/(?:Bearer|Basic)\s+[A-Za-z0-9._~+\/=-]+/gi, '[authorization redacted]')
    .replace(/\/mcp\/[A-Za-z0-9_-]+/g, '/mcp/[redacted]')
    .replace(/\/pair#[A-Za-z0-9_-]+/g, '/pair#[redacted]')
    .replace(/\b(?:sk|sess)-[A-Za-z0-9_-]{8,}/g, '[credential redacted]')
    .replace(/(\b[\w-]*(?:token|secret|password|api[_-]?key|credential)[\w-]*["']?\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s,;]+)?/gi, '$1[redacted]')
    .replace(/\b(?:https?|wss?):\/\/[^\s/"']+@/gi, '[URL credentials redacted]@');
}

function capture(stream, name, onLine = () => {}) {
  const target = path.join(diagnostics, name);
  fs.writeFileSync(target, '', { flag: 'wx' });
  let remaining = 64 * 1024;
  const decoder = new StringDecoder('utf8');
  let held = '';
  function accept(line) {
    onLine(line);
    if (remaining <= 0) return;
    const safe = Buffer.from(redact(line.slice(0, 4096)) + '\n');
    const count = Math.min(remaining, safe.length);
    fs.appendFileSync(target, safe.subarray(0, count));
    remaining -= count;
  }
  function append(value) {
    const lines = value.split(/\r?\n/);
    for (const line of lines.slice(0, -1)) {
      accept(held + line.slice(0, 4096));
      held = '';
    }
    held = (held + (lines.at(-1) ?? '')).slice(0, 4096);
  }
  stream.on('data', chunk => append(decoder.write(chunk)));
  stream.once('end', () => {
    append(decoder.end());
    if (held) accept(held);
  });
}

function availableLoopbackPort() {
  return new Promise((resolve, reject) => {
    const listener = net.createServer();
    listener.once('error', reject);
    listener.listen({ host: '127.0.0.1', port: 0, exclusive: true }, () => {
      const { port } = listener.address();
      listener.close(error => error ? reject(error) : resolve(port));
    });
  });
}

function sendEvents(response, id, item, events) {
  response.writeHead(200, { 'content-type': 'text/event-stream' });
  const initial = { id, object: 'response', status: 'in_progress', model, output: [] };
  let sequence = 0;
  const send = (type, values) => response.write(`event: ${type}\ndata: ${JSON.stringify({
    type, sequence_number: ++sequence, ...values,
  })}\n\n`);
  send('response.created', { response: initial });
  for (const [type, values] of events) send(type, values);
  send('response.output_item.done', { output_index: 0, item });
  send('response.completed', { response: {
    ...initial, status: 'completed', output: [item],
    usage: { input_tokens: 100, output_tokens: 10, total_tokens: 110 },
  } });
  response.end();
}

async function respond(request, response) {
  if (request.method === 'GET' && request.url?.split('?')[0] === '/v1/models') {
    return response.writeHead(200, { 'content-type': 'application/json' })
      .end(JSON.stringify({ object: 'list', data: [{ id: model, object: 'model' }] }));
  }
  if (request.method !== 'POST' || request.url?.split('?')[0] !== '/v1/responses' || !round) {
    return response.writeHead(404).end();
  }
  const chunks = [];
  let length = 0;
  for await (const chunk of request) {
    length += chunk.length;
    if (length > 2 * 1024 * 1024) throw new Error('Fixture Responses input exceeds its budget');
    chunks.push(chunk);
  }
  const input = JSON.parse(Buffer.concat(chunks));
  const id = 'resp_qa_' + ++responseNo;
  const current = round;
  const observation = {
    turn: current.number,
    request: responseNo,
    toolTypes: [...new Set((input.tools ?? []).map(tool => tool.type))],
    knownAliasNamespaces: (input.tools ?? []).filter(tool =>
      tool.type === 'namespace' && ['aliasagent', 'mcp__aliasagent'].includes(tool.name)).map(tool => tool.name),
    inputTypes: [...new Set(Array.isArray(input.input) ? input.input.map(item => item?.type).filter(Boolean) : [])],
  };
  if (httpObservations.length < 24) {
    httpObservations.push(observation);
    fs.writeFileSync(path.join(diagnostics, 'loopback-responses.json'), JSON.stringify(httpObservations, null, 2));
  }
  current.upstreamSeen();
  // Allow the exact owned Codex process to be sampled before replying to any request.
  await current.pidObserved.promise;
  const result = input.input?.find(item => item?.type === 'function_call_output' && item.call_id === current.callId);
  if (result) {
    assert(JSON.stringify(result.output).includes(storage ? '已记录本轮提交' : marker),
      'Real MCP operation did not return the expected receipt');
    assert.equal(++current.results, 1, 'Duplicate tool result');
    const part = { type: 'output_text', text: current.reply, annotations: [], logprobs: [] };
    const item = { type: 'message', id: 'msg_' + id, role: 'assistant', status: 'completed', content: [part] };
    const fields = { item_id: item.id, output_index: 0, content_index: 0 };
    sendEvents(response, id, item, [
      ['response.output_item.added', { output_index: 0, item: { ...item, content: [], status: 'in_progress' } }],
      ['response.content_part.added', { ...fields, part: { ...part, text: '' } }],
      ['response.output_text.delta', { ...fields, delta: current.reply, logprobs: [] }],
      ['response.output_text.done', { ...fields, text: current.reply, logprobs: [] }],
      ['response.content_part.done', { ...fields, part }],
    ]);
    return;
  }
  const discovered = (input.input ?? []).filter(item => item?.type === 'tool_search_output' && item.call_id === current.searchId)
    .flatMap(item => item.tools ?? []);
  const toolset = [...(input.tools ?? []), ...discovered];
  let tool = toolset.find(entry => entry.type === 'function' && entry.name === 'mcp__aliasagent__' + action);
  let namespace;
  if (!tool) {
    for (const group of toolset) {
      if (group.type !== 'namespace' || !['aliasagent', 'mcp__aliasagent'].includes(group.name)) continue;
      const fn = group.tools?.find(entry => entry.type === 'function' && entry.name === action);
      if (fn) {
        tool = fn;
        namespace = group.name;
        break;
      }
    }
  }
  if (!tool && toolset.some(entry => entry.type === 'tool_search' && entry.execution === 'client') &&
      current.searchRequests === 0) {
    current.searchRequests++;
    sendEvents(response, id, {
      type: 'tool_search_call', id: 'ts_' + id, call_id: current.searchId,
      execution: 'client', status: 'completed', arguments: { query: 'aliasagent ' + action },
    }, []);
    return;
  }
  assert(tool, 'Actual Codex request did not advertise ' + action);
  assert.equal(++current.calls, 1, 'Duplicate tool request');
  const args = JSON.stringify(storage ? {pass:false, message:current.reply, members:[]} : { path: filename });
  const item = { type: 'function_call', id: 'fc_' + id, call_id: current.callId,
    name: tool.name, ...(namespace && { namespace }), arguments: args, status: 'completed' };
  const fields = { item_id: item.id, output_index: 0 };
  sendEvents(response, id, item, [
    ['response.output_item.added', { output_index: 0, item: { ...item, arguments: '', status: 'in_progress' } }],
    ['response.function_call_arguments.delta', { ...fields, delta: args }],
    ['response.function_call_arguments.done', { ...fields, arguments: args, name: tool.name }],
  ]);
}

const gateway = http.createServer((request, response) => {
  respond(request, response).catch(error => {
    serverFailure = error;
    round?.upstreamFailed(error);
    if (response.headersSent) response.destroy();
    else response.writeHead(400, { 'content-type': 'application/json' })
      .end('{"error":{"message":"Isolated Codex fixture did not recognize the turn protocol"}}');
  });
});
gateway.listen(0, '127.0.0.1');
await once(gateway, 'listening');
fs.writeFileSync(path.join(codexHome, 'config.toml'), `
model = "${model}"
model_provider = "qa_loopback"
cli_auth_credentials_store = "file"
[features]
tool_search = false
[model_providers.qa_loopback]
name = "Local Responses fixture"
base_url = "http://127.0.0.1:${gateway.address().port}/v1"
env_key = "LOCAL_CAPTURE_TOKEN"
wire_api = "responses"
supports_websockets = false
`);

function captureBeforeKill(pid, kind) {
  if (!pid) return;
  const prefix = path.join(diagnostics, kind + '-' + pid + '-' + Date.now());
  const command = '$a=[Reflection.Assembly]::LoadFrom($env:QA_DLL); $w=[Activator]::CreateInstance($a.GetType("AliasAgent.Desktop.MiniDumpWriter",$true),[object[]]@(,$null)); $w.Write([int]$env:QA_PID,$env:QA_DUMP,0x1000) | ConvertTo-Json | Set-Content -LiteralPath ($env:QA_DUMP+".json")';
  try {
    execFileSync(findPowerShell(), ['-NoProfile','-Command',command], {windowsHide:true,env:{
      ...process.env, QA_DLL:path.join(release,'AliasAgent.Desktop.dll'), QA_PID:String(pid), QA_DUMP:prefix+'.dmp'}});
  } catch(error) {
    fs.writeFileSync(prefix+'.error.json',JSON.stringify({pid,kind,code:error.status??error.code}));
  }
}
async function productCli(port, method, params) {
  return await new Promise((resolve, reject) => {
    const name = `cli-${++cliNo}-${method}`;
    const child = spawn(cli, ['--profile', 'daily', '--port', String(port), 'call', method], {
      env: baseEnv, cwd: output, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true,
    });
    capture(child.stderr, name + '.stderr.log');
    const chunks = [];
    child.stdout.on('data', chunk => chunks.push(chunk));
    child.stdin.on('error', () => {});
    child.stdin.end(params === undefined ? undefined : JSON.stringify(params));
    const timer = setTimeout(() => { captureBeforeKill(child.pid, 'cli'); child.kill(); }, method === 'agent.send' ? 60000 : 12000);
    child.once('error', () => reject(new Error('Could not start product CLI ' + method)));
    child.once('close', (code, signal) => {
      clearTimeout(timer);
      if (code !== 0) fs.writeFileSync(path.join(diagnostics, name + '.json'),
        JSON.stringify({ pid: child.pid ?? null, exitCode: code, signal }));
      try {
        assert.equal(code, 0, `Product CLI ${method} exit ${code}`);
        resolve(JSON.parse(Buffer.concat(chunks)));
      } catch (error) { reject(error); }
    });
  });
}

async function power(script) {
  const { stdout } = await exec(powershell, ['-NoProfile', '-EncodedCommand', Buffer.from(script, 'utf16le').toString('base64')],
    { env: baseEnv, windowsHide: true, timeout: 10000 });
  return stdout.trim();
}

async function ownedChild(hostPid, executable) {
  assert(Number.isInteger(hostPid) && hostPid > 0);
  const script = `[Console]::OutputEncoding=[Text.Encoding]::UTF8;
ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Process -Filter "ParentProcessId=${hostPid}" |
Select-Object ProcessId,ParentProcessId,ExecutablePath,@{Name='Created';Expression={$_.CreationDate.ToUniversalTime().ToString('o')}})`;
  const children = JSON.parse(await power(script));
  const match = children.filter(item => item.ExecutablePath?.toLowerCase() === executable.toLowerCase());
  assert(match.length <= 1, 'Candidate spawned duplicate children of the same type');
  return match[0];
}

function ownedProcessFilter(process) {
  const quote = value => "'" + value.replaceAll("'", "''") + "'";
  assert(Number.isInteger(process.ProcessId) && process.ProcessId > 0);
  assert(Number.isInteger(process.ParentProcessId) && process.ParentProcessId > 0);
  return `$row = Get-CimInstance Win32_Process -Filter "ProcessId=${process.ProcessId}"
    ($null -ne $row -and $row.ParentProcessId -eq ${process.ParentProcessId} -and
     $row.ExecutablePath -ieq ${quote(process.ExecutablePath)} -and
     $row.CreationDate.ToUniversalTime().ToString('o') -eq ${quote(process.Created)})`;
}

const alive = async process => (await power(ownedProcessFilter(process))) === 'True';

async function cleanChildren(children) {
  for (const process of children.values()) {
    if (!await alive(process)) continue;
    captureBeforeKill(process.ProcessId, 'owned-child');
    // The exact captured identity is verified while a handle to the PID is open.
    const condition = ownedProcessFilter(process);
    await power(`$p = Get-Process -Id ${process.ProcessId} -ErrorAction SilentlyContinue
      if ($null -eq $p) { return }
      try {
        $null = $p.Handle
        $same = & { ${condition} }
        if ($same) { $p.Kill(); $null = $p.WaitForExit(5000) }
      } finally { $p.Dispose() }`);
    assert.equal(await alive(process), false, 'Owned candidate child could not be released');
  }
}

async function start(hostExe, workerFile) {
  const launchId = randomUUID();
  // Packaged daily hosts require a nonzero explicit port; bind ownership is verified below.
  const port = await availableLoopbackPort();
  const name = 'host-' + ++launchNo;
  const child = spawn(hostExe, ['--worker', workerFile, '--worker-arg=--native-worker',
    '--profile', 'daily', '--port', String(port), '--config', config, '--lock', path.join(data, 'core.lock'),
    '--web-root', web], {
    env: { ...baseEnv, ALIASAGENT_PROFILE: 'daily', ALIASAGENT_DATA_ROOT: data,
      ALIASAGENT_PROGRAM_ROOT: release, ALIASAGENT_LAUNCH_ID: launchId },
    cwd: output, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true,
  });
  const logDetails = { pid: child.pid ?? null, port, ready: false, workerPid: null,
    exitCode: null, signal: null };
  latestLaunch = logDetails;
  const writeDetails = () => fs.writeFileSync(path.join(diagnostics, name + '.json'),
    JSON.stringify(logDetails, null, 2));
  writeDetails();
  child.once('error', error => {
    logDetails.spawnError = error.code ?? error.name;
    writeDetails();
  });
  let observedPort;
  capture(child.stdout, name + '.stdout.log', line => {
    const match = line.match(/URL:\s+http:\/\/127\.0\.0\.1:(\d+)/);
    if (match) observedPort = Number(match[1]);
  });
  capture(child.stderr, name + '.stderr.log');
  const closed = new Promise(resolve => child.once('close', (code, signal) => {
    logDetails.exitCode = code;
    logDetails.signal = signal;
    writeDetails();
    resolve();
  }));
  const exited = () => child.exitCode !== null || child.signalCode !== null;
  const children = new Map();
  const startDeadline = Date.now() + 30000;
  try {
    while (!observedPort && !exited() && !logDetails.spawnError && Date.now() < startDeadline) await delay(150);
    assert(observedPort === port && !exited(), `Isolated released host not ready (${name})`);
    const worker = await ownedChild(child.pid, workerFile);
    assert(worker, 'Candidate did not launch its packaged business worker');
    children.set(worker.ProcessId, worker);
    const identity = await productCli(port, 'core.ping');
    assert.equal(identity.profile, 'daily');
    assert.equal(identity.launchId, launchId);
    assert.equal(worker.ProcessId, identity.pid, 'CLI reached a different business worker');
    logDetails.workerPid = worker.ProcessId;
    logDetails.ready = true;
    writeDetails();
  } catch (error) {
    if (child.pid && children.size === 0) {
      const worker = await ownedChild(child.pid, workerFile).catch(() => null);
      if (worker) children.set(worker.ProcessId, worker);
    }
    if (child.pid && !exited()) { captureBeforeKill(child.pid, 'startup'); child.kill(); }
    const deadline = Date.now() + 5000;
    while (child.pid && !exited() && Date.now() < deadline) await delay(100);
    logDetails.hostReleased = !child.pid || exited();
    writeDetails();
    await cleanChildren(children);
    logDetails.childrenReleased = true;
    writeDetails();
    await Promise.race([closed, delay(3000, undefined, { ref: false })]);
    throw error;
  }
  let stopping;
  const stop = async () => {
    try {
      if (!exited()) {
        try { logDetails.shutdownAcknowledged = (await productCli(port, 'core.shutdown')).ok === true; }
        catch { logDetails.shutdownAcknowledged = false; }
        writeDetails();
      }
      const deadline = Date.now() + 18000;
      while (!exited() && Date.now() < deadline) await delay(100);
      assert.equal(child.exitCode, 0, 'Rust host did not exit cleanly');
    } finally {
      if (child.pid && !exited()) {
        captureBeforeKill(child.pid, 'shutdown'); child.kill();
        const deadline = Date.now() + 5000;
        while (!exited() && Date.now() < deadline) await delay(100);
      }
      const leftovers = [];
      for (const item of children.values()) if (await alive(item)) leftovers.push(item.ProcessId);
      logDetails.hostReleased = !child.pid || exited();
      logDetails.forcedChildren = leftovers;
      writeDetails();
      await cleanChildren(children);
      logDetails.childrenReleased = true;
      writeDetails();
      await Promise.race([closed, delay(3000, undefined, { ref: false })]);
      assert.deepEqual(leftovers, [], 'Candidate required force cleanup of captured owned children');
    }
  };
  return {
    pid: child.pid,
    async codexPid() {
      const process = await ownedChild(child.pid, codex);
      assert(process, 'Installed Codex must have the candidate Rust host as its actual parent');
      children.set(process.ProcessId, process);
      logDetails.codexPid = process.ProcessId;
      writeDetails();
      return process.ProcessId;
    },
    call: (method, params) => productCli(port, method, params),
    stop() { return stopping ??= stop(); },
  };
}

function boundThread(sessionId) {
  const db = new DatabaseSync(path.join(data, 'aliasagent.db'), { readOnly: true });
  try {
    return db.prepare(storage ? 'SELECT external_thread_id AS threadId FROM group_members WHERE group_session_id = ?' : 'SELECT external_thread_id AS threadId FROM sessions WHERE id = ?').get(sessionId)?.threadId;
  } finally { db.close(); }
}

async function sendTurn(instance, sessionId, roundNumber) {
  const received = Promise.withResolvers();
  const pidObserved = Promise.withResolvers();
  round = { number: roundNumber, calls: 0, results: 0, searchRequests: 0,
    callId: 'call_read_' + roundNumber, searchId: 'call_discover_' + roundNumber,
    reply: 'Verified isolated file, round ' + roundNumber,
    upstreamSeen: received.resolve, upstreamFailed: received.reject, pidObserved };
  const sendId = randomUUID();
  const sending = instance.call('agent.send', {
    sessionId, clientSendId: sendId, text: storage ? 'Verify isolated thread, round ' + roundNumber : 'Use the authorized read_file on ' + filename,
  });
  sending.catch(() => {});
  let codexPid;
  try {
    await Promise.race([
      received.promise,
      sending.then(result => { if (round.calls) return; fs.writeFileSync(path.join(diagnostics,'early-result-'+roundNumber+'.json'),JSON.stringify({status:result.status,error:redact(String(result.error))})); throw serverFailure ?? new Error('Turn ended before actual Codex requested the file'); }),
      delay(40000, undefined, { ref: false }).then(() => { throw new Error('No loopback Responses request was received'); }),
    ]);
    codexPid = await instance.codexPid();
    checkDesktop();
  } finally { pidObserved.resolve(); }
  const result = await sending;
  if (serverFailure) throw serverFailure;
  assert.equal(result.status, 'completed');
  if (!storage) assert.equal(result.finalText, round.reply);
  assert.equal(round.calls, 1);
  assert.equal(round.results, 1);
  const history = (await instance.call('message.query', { sessionId, pageSize: 30 })).messages;
  assert(history.some(entry => entry.content === round.reply), 'Delivery missing from public product history');
  if (!storage) assert(JSON.stringify(history).includes('read_file'), 'Tool is missing from persisted product history');
  return { hostPid: instance.pid, codexPid, clientSendId: sendId, tool: action, toolRequests: round.calls,
    verifiedToolOutputs: round.results, searches: round.searchRequests, delivered: true };
}

const evidence = { source: 'installed Codex App Server and real AliasAgent MCP ' + action + '; synthetic loopback Responses model', ...binaries };
let instance;
let stage = 'first-startup';
try {
  if (upgrading) {
    const old = fs.realpathSync(previousCore);
    evidence.priorNativeCoreSha256 = hash(old);
    assert.notEqual(evidence.priorNativeCoreSha256, binaries.workerSha256);
    fs.copyFileSync(path.join(codexHome,'config.toml'), path.join(desktopHome,'config.toml'));
    instance = await start(old, old);
  } else {
    instance = await start(hostExe, workerFile);
  }
  stage = 'first-cli-config';
  await instance.call('config.save', { providers: { [toolProvider]: {
    kind: 'codex', command: codex, startup_timeout_ms: 20000, shutdown_timeout_ms: 5000,
  } } });
  await instance.call('template.save', { name: template, provider: toolProvider, model, tools: ['read_file'] });
  const session = storage ? (await instance.call('group.create', {
    title:'Codex isolated group', owner:{templateName:template, name:'QA'}, workspace,
  })).group : (await instance.call('session.create', {
    title: 'Stage 2 isolated Codex read', workspace, agentType: template,
  })).session;
  evidence.sessionId = session.id;
  stage = 'first-real-codex-turn';
  evidence.first = await sendTurn(instance, session.id, 1);
  stage = 'first-release';
  const thread = boundThread(session.id);
  assert.equal(typeof thread, 'string');
  assert(thread.length > 0);
  await instance.stop();
  instance = undefined;
  fs.writeFileSync(path.join(output, 'checkpoint.json'), JSON.stringify({ ...evidence, stage }, null, 2));
  stage = 'second-startup';
  const oldRollout = upgrading ? fs.readdirSync(path.join(desktopHome,'sessions'), {recursive:true})
    .find(name => name.endsWith('-' + thread + '.jsonl')) : undefined;
  if (upgrading) assert(oldRollout, 'Missing legacy thread before upgrade');
  instance = await start(hostExe, workerFile);
  const history = (await instance.call('message.query', { sessionId: session.id, pageSize: 30 })).messages;
  assert(history.some(entry => entry.content === 'Verified isolated file, round 1'));
  stage = 'second-real-codex-turn';
  evidence.second = await sendTurn(instance, session.id, 2);
  stage = 'second-release';
  assert.equal(boundThread(session.id), thread, 'Persisted native thread was replaced');
  await instance.stop();
  instance = undefined;
  checkDesktop();
  if (storage) {
    const rollouts = fs.readdirSync(path.join(codexHome, 'sessions'), {recursive: true})
      .filter(name => name.endsWith('-' + thread + '.jsonl'));
    assert.equal(rollouts.length, 1, 'Expected exactly one persistent private rollout');
    evidence.storage = {personalFileUnchanged: true, nativeThread: thread, rollout: rollouts[0]};
    if (upgrading) {
      assert(!fs.existsSync(path.join(desktopHome,'sessions',oldRollout)));
      assert(fs.existsSync(path.join(desktopHome, 'archived_sessions', path.basename(oldRollout))));
      evidence.storage.oldThreadArchived = true;
    } else evidence.storage.desktopUnchanged = true;
  }
  evidence.sameNativeThread = true;
  evidence.priorDeliveryReadAfterRestart = true;
  fs.writeFileSync(path.join(output, 'evidence.json'), JSON.stringify(evidence, null, 2));
  console.log(JSON.stringify(evidence));
} catch (error) {
  try { await instance?.stop(); }
  catch { /* The launch record distinguishes graceful exit from confirmed cleanup. */ }
  instance = undefined;
  const cleanupCompleted = !latestLaunch || latestLaunch.hostReleased === true && latestLaunch.childrenReleased === true;
  fs.writeFileSync(path.join(output, 'failure.json'), JSON.stringify({
    ...evidence, stage, cleanupCompleted, errorType: error.name,
    fixtureRejectedResponse: serverFailure !== undefined,
    ...(serverFailure && { fixtureFailure: redact(serverFailure.message.split('\n', 1)[0]) }),
    observedToolCalls: round?.calls ?? 0, observedToolResults: round?.results ?? 0,
  }, null, 2));
  console.error(error.message);
  process.exitCode = 1;
} finally {
  try { await instance?.stop(); }
  finally {
    gateway.closeAllConnections();
    gateway.close();
  }
}
