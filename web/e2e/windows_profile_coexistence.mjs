import assert from 'node:assert/strict';
import { execFile, execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import { promisify } from 'node:util';
import path from 'node:path';
import http from 'node:http';
import { once } from 'node:events';
import { nativeCommand, sourcePort, REPO_ROOT, Rpc, waitFor, writeTempConfig } from './real_core.mjs';

if (!process.argv[2]) throw new Error('Pass the built Windows release directory.');
const release = path.resolve(process.argv[2]);
const manifest = JSON.parse(fs.readFileSync(path.join(release, 'release-manifest.json')));
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-coexist-'));
const home = path.join(temp, 'home');
const checkout = path.join(temp, 'dev');
const testParent = path.join(temp, 'tests');
const debug = path.join(REPO_ROOT, 'sidecar/build/windows/Debug');
const shell = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe');
const runBuild = promisify(execFile);
const runs = new Set();
const releaseReply = 'release-chat-persisted';
const sha = (file) => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
let reply;
const model = http.createServer(async (req, res) => {
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const body = JSON.parse(Buffer.concat(chunks).toString());
  const isDev = JSON.stringify(body.messages).includes('dev ffi');
  const result = body.messages.flatMap(message => Array.isArray(message.content) ? message.content : [])
    .find(entry => entry.type === 'tool_result' && entry.tool_use_id === 'read-profile');

  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  const send = event => res.write('data: ' + JSON.stringify(event) + '\n\n');
  send({ type: 'message_start', message: { usage: { input_tokens: 5, output_tokens: 1 } } });
  if (!result) {
    send({ type: 'content_block_start', index: 0,
      content_block: { type: 'tool_use', id: 'read-profile', name: 'read_file', input: {} } });
    send({ type: 'content_block_delta', index: 0,
      delta: { type: 'input_json_delta', partial_json: JSON.stringify({path: 'profile.txt'}) } });
    send({ type: 'content_block_stop', index: 0 });
    send({ type: 'message_delta', delta: { stop_reason: 'tool_use' }, usage: { output_tokens: 3 } });
    send({ type: 'message_stop' });
    return res.end();
  }
  assert(JSON.stringify(result.content).includes(isDev ? 'dev-profile' : 'daily-profile'));
  send({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
  const keepAlive = setInterval(() => send({ type: 'ping' }), 3000);
  res.on('close', () => clearInterval(keepAlive));
  const respond = () => {
    clearInterval(keepAlive);
    send({ type: 'content_block_delta', index: 0,
      delta: { type: 'text_delta', text: isDev ? 'dev ffi ok' : releaseReply } });
    send({ type: 'content_block_stop', index: 0 });
    send({ type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 3 } });
    send({ type: 'message_stop' });
    res.end();
  };
  if (isDev) respond();
  else reply = respond;
});

async function start(profile) {
  const bundled = profile === 'daily';
  const launchId = randomUUID();
  const env = { ...process.env, HOME: home, USERPROFILE: home,
    ALIASAGENT_PROFILE: profile, ALIASAGENT_LAUNCH_ID: launchId };
  for (const key of ['ALIASAGENT_DATA_ROOT', 'ALIASAGENT_PROGRAM_ROOT', 'ALIASAGENT_LIVE_CONFIG',
    'CODEX_HOME', 'ALIASAGENT_LIVE_CODEX_HOME']) delete env[key];
  assert.equal(runs.size, 0, 'Only one test application may run');
  const program = bundled ? release : checkout;
  const command = bundled
    ? nativeCommand(path.join(release, manifest.host), path.join(release, manifest.worker), release)
    : nativeCommand(undefined, undefined, checkout);
  const data = profile === 'test' ? fs.mkdtempSync(path.join(testParent, 'aliasagent-test-'))
    : path.join(home, bundled ? '.aliasagent' : '.aliasagent-dev');
  if (profile === 'test') writeTempConfig(data);
  env.ALIASAGENT_PROGRAM_ROOT = program;
  env.ALIASAGENT_DATA_ROOT = data;
  const config = path.join(data, 'config.json');
  const port = JSON.parse(fs.readFileSync(config)).core.port || await sourcePort();
  const args = [...command.args, '--profile', profile, '--web-root', command.webRoot,
    '--port', String(port), '--config', config, '--lock', path.join(data, 'core.lock')];
  const logFile = path.join(temp, launchId + '.log');
  const out = fs.openSync(logFile, 'w');
  let child;
  try {
    child = spawn(command.executable, args,
      { cwd: checkout, env, windowsHide: true, stdio: ['ignore', out, out] });
  } finally { fs.closeSync(out); }
  const run = { child, profile, launchId, logFile, data };
  runs.add(run);
  let url;
  await waitFor(() => {
    const text = fs.readFileSync(logFile, 'utf8');
    if (child.exitCode !== null) throw new Error('Core exited: ' + text);
    url = text.match(/URL:\s+(http:\/\/127\.0\.0\.1:\d+)/)?.[1];
    return !!url;
  }, 'core ' + profile, 120000);
  run.rpc = await Rpc.connect(url.replace('http:', 'ws:') + '/ws');
  const ping = await run.rpc.request('core.ping');
  assert.equal(ping.launchId, launchId);
  run.pid = ping.pid;
  run.url = url;
  return run;
}

// The Rust worker loads the sidecar only after a tool has executed.
function loadedSidecar(run) {
  const {profile, pid, url} = run;
  run.module = execFileSync(shell, ['-NoProfile', '-Command',
    '[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-Process -Id ' + pid +
      ').Modules | Where-Object ModuleName -eq sidecar.dll | ForEach-Object FileName'],
    { encoding: 'utf8', windowsHide: true }).trim();
  assert.ok(fs.existsSync(run.module), run.module);
  console.log(JSON.stringify({ started: profile, pid, url, module: run.module }));
  return run.module;
}

async function stop(run) {
  console.log(JSON.stringify({ stopping: run.profile, pid: run.pid }));
  const control = await Rpc.connect(run.url.replace('http:', 'ws:') + '/ws');
  try {
    assert.equal((await control.request('core.ping')).launchId, run.launchId);
    await control.request('core.shutdown');
  } finally { control.close(); }
  run.rpc.close();
  await waitFor(() => run.child.exitCode !== null, 'core shutdown', 30000);
  assert.equal(run.child.exitCode, 0);
  runs.delete(run);
  if (run.profile === 'test' && path.dirname(run.data) === testParent) fs.rmSync(run.data, { recursive: true });
}
function publishDevelopment(source) {
  execFileSync(shell, ['-NoProfile', '-File', path.join(checkout, 'scripts/sync_sidecar_dll.ps1'),
    '-SourceDirectory', source], { windowsHide: true, stdio: 'inherit' });
}

try {
  for (const dir of [home, checkout, testParent, path.join(checkout, 'scripts')]) fs.mkdirSync(dir, { recursive: true });
  fs.copyFileSync(path.join(REPO_ROOT, 'scripts/sync_sidecar_dll.ps1'), path.join(checkout, 'scripts/sync_sidecar_dll.ps1'));
  fs.mkdirSync(path.join(checkout, 'rust/core-host'), { recursive: true });
  fs.copyFileSync(path.join(REPO_ROOT,'rust/core-host/Cargo.toml'), path.join(checkout,'rust/core-host/Cargo.toml'));
  fs.cpSync(path.join(REPO_ROOT, 'web/dist'), path.join(checkout, 'web/dist'), { recursive: true });
  publishDevelopment(debug);
  model.listen(0, '127.0.0.1');
  await once(model, 'listening');
  // Reserve an available fixed daily port without disturbing the user's daily service.
  const reserve = http.createServer();
  reserve.listen(0, '127.0.0.1');
  await once(reserve, 'listening');
  const port = reserve.address().port;
  await new Promise((done) => reserve.close(done));
  const dailyRoot = path.join(home, '.aliasagent');
  for (const [profile, data, fixedPort] of [['daily', dailyRoot, port], ['dev', path.join(home, '.aliasagent-dev'), 0]]) {
    const cfg = writeTempConfig(data, {port: fixedPort, providerBaseUrl: 'http://127.0.0.1:' + model.address().port});
    const config = JSON.parse(fs.readFileSync(cfg));
    config.agent_types.general.tools = ['read_file'];
    fs.writeFileSync(cfg, JSON.stringify(config));
    fs.mkdirSync(path.join(data, 'workspace'), {recursive: true});
    fs.writeFileSync(path.join(data, 'workspace', 'profile.txt'), profile + '-profile');
  }
  const cfg = path.join(dailyRoot, 'config.json');
  const configHash = sha(cfg);
  fs.writeFileSync(path.join(testParent, 'keep'), 'parent');
  const daily = await start('daily');
  assert.equal(new URL(daily.url).port, String(port));
  const releaseLibrary = path.join(release, 'native/sidecar.dll');
  const original = sha(releaseLibrary);
  const dailyFiles = [path.join(dailyRoot, 'attachments', 'keep.txt'), path.join(home, 'workspace-sentinel.txt')];
  fs.mkdirSync(path.dirname(dailyFiles[0]), { recursive: true });
  for (const filename of dailyFiles) fs.writeFileSync(filename, 'daily-sentinel');
  const { session } = await daily.rpc.request('session.create', { title: 'daily-persisted' });
  await stop(daily);
  const firstDev = await start('dev');
  const native = path.join(checkout, 'build/dev-native');
  const oldVersion = fs.readFileSync(path.join(native, 'current.txt'), 'utf8').trim();
  assert.match(oldVersion, /^[a-f0-9]{64}$/i);
  const oldDevPath = path.join(native, oldVersion, 'sidecar.dll');
  const oldDev = sha(oldDevPath);
  await firstDev.rpc.request('session.create', { title: 'dev-persisted' });
  await stop(firstDev);
  for (const title of ['test-0','test-1']) {
    const isolated = await start('test');
    await isolated.rpc.request('session.create', { title });
    assert.deepEqual((await isolated.rpc.request('session.list')).sessions.map(s => s.title), [title]);
    await stop(isolated);
  }
  // Relink the actual Debug objects in a private output directory with a distinct PE image version.
  const rebuilt = path.join(temp, 'relinked');
  fs.mkdirSync(rebuilt);
  const vswhere = path.join(process.env['ProgramFiles(x86)'], 'Microsoft Visual Studio/Installer/vswhere.exe');
  const vs = execFileSync(vswhere, ['-latest', '-products', '*', '-property', 'installationPath'],
    { encoding: 'utf8', windowsHide: true }).trim();
  const cmake = path.join(vs, 'Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe');
  const fixtureMarker = 'aliasagent-dev-' + randomUUID();
  fs.writeFileSync(path.join(rebuilt, 'build_identity.cpp'),
    'extern "C" __declspec(dllexport) const char* test_build_identity() { return "' + fixtureMarker + '"; }');
  const objects = path.join(REPO_ROOT, 'sidecar/build/windows/sidecar.dir/Debug').replaceAll(path.sep, '/');
  fs.writeFileSync(path.join(rebuilt, 'CMakeLists.txt'), [
    'cmake_minimum_required(VERSION 3.20)', 'project(profile_rebuild LANGUAGES CXX)',
    'find_package(CURL REQUIRED)', 'file(GLOB objects "' + objects + '/*.obj")',
    'add_library(sidecar SHARED build_identity.cpp ${objects})',
    'target_link_libraries(sidecar PRIVATE CURL::libcurl ws2_32)',
  ].join('\n'));
  const cache = fs.readFileSync(path.join(REPO_ROOT, 'sidecar/build/windows/CMakeCache.txt'), 'utf8');
  const toolchain = cache.match(/^CMAKE_TOOLCHAIN_FILE:[^=]+=(.+)$/m)[1].trim();
  const generator = cache.match(/^CMAKE_GENERATOR:INTERNAL=(.+)$/m)[1].trim();
  const buildDir = path.join(rebuilt, 'build');
  await runBuild(cmake, ['-S', rebuilt, '-B', buildDir, '-G', generator, '-A', 'x64',
    '-DCMAKE_TOOLCHAIN_FILE=' + toolchain], { windowsHide: true, stdio: 'inherit' });
  const current = await start('daily');
  const sent = current.rpc.request('agent.send', { sessionId: session.id, text: 'hold my reply', clientSendId: randomUUID() }, 180000);
  sent.catch(() => {});
  await waitFor(() => !!reply, 'local fixture received daily request');
  await runBuild(cmake, ['--build', buildDir, '--config', 'Debug'], { windowsHide: true, stdio: 'inherit' });
  fs.copyFileSync(path.join(buildDir, 'Debug/sidecar.dll'), path.join(rebuilt, 'sidecar.dll'));
  assert.ok(fs.readFileSync(path.join(rebuilt, 'sidecar.dll')).includes(Buffer.from(fixtureMarker)));
  for (const name of fs.readdirSync(debug).filter(n => /^(libcurl|zlib).*\.dll$/i.test(n)))
    fs.copyFileSync(path.join(debug, name), path.join(rebuilt, name));
  publishDevelopment(rebuilt);
  reply();
  reply = undefined;
  await sent;
  const deadline = Date.now() + 30000;
  while (!(await current.rpc.request('message.query', { sessionId: session.id, pageSize: 40 }))
    .messages.some(row => row.content === releaseReply)) {
    assert.ok(Date.now() < deadline, 'daily chat did not complete');
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  assert.deepEqual((await current.rpc.request('session.list')).sessions.map(s => s.title), ['daily-persisted']);
  assert.equal((await current.rpc.request('core.ping')).pid, current.pid);
  assert.equal(loadedSidecar(current).toLowerCase(), releaseLibrary.toLowerCase());
  assert.equal(sha(current.module), original);
  await stop(current);
  const dev = await start('dev');
  const devSessions = (await dev.rpc.request('session.list')).sessions;
  assert.deepEqual(devSessions.map(s => s.title), ['dev-persisted']);
  await dev.rpc.request('agent.send', { sessionId: devSessions[0].id, text: 'dev ffi', clientSendId: randomUUID() }, 90000);
  assert.notEqual(sha(loadedSidecar(dev)), oldDev);
  assert.equal(sha(dev.module), sha(path.join(rebuilt, 'sidecar.dll')));
  const devHistory = await dev.rpc.request('message.query', { sessionId: devSessions[0].id, pageSize: 40 });
  assert.ok(devHistory.messages.some(m => m.content === 'dev ffi ok'));
  assert.equal(sha(cfg), configHash);
  for (const filename of dailyFiles) assert.equal(fs.readFileSync(filename, 'utf8'), 'daily-sentinel');
  assert.deepEqual(fs.readdirSync(testParent), ['keep']);
  console.log(JSON.stringify({ dailyPid: current.pid, dailyPort: port, dailyModule: current.module,
    devBefore: oldDevPath, devAfter: dev.module, dailyChat: releaseReply, testRootsClean: true }));
  await stop(dev);
} catch (error) {
  for (const { profile, logFile } of runs) {
    console.error(profile + ' output: ' + fs.readFileSync(logFile, 'utf8').slice(-1700));
  }
  throw error;
} finally {
  reply?.();
  model.closeAllConnections();
  model.close();
  for (const run of runs) {
    if (run.rpc && run.child.exitCode === null) {
      try { await stop(run); continue; } catch { /* fall back to the spawned tree */ }
    }
    run.rpc?.close();
    if (run.child.exitCode === null) {
      const exited = once(run.child, 'exit');
      try { execFileSync('taskkill.exe', ['/PID', String(run.child.pid), '/T', '/F'], { windowsHide: true }); }
      catch { run.child.kill(); }
      await exited.catch(() => {});
    }
  }
  fs.rmSync(temp, { recursive: true, maxRetries: 5, retryDelay: 200 });
}
