import assert from 'node:assert/strict';
import { execFile, execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import { promisify } from 'node:util';
import path from 'node:path';
import http from 'node:http';
import { once } from 'node:events';
import { findDart, REPO_ROOT, Rpc, waitFor, writeTempConfig } from './real_core.mjs';

if (!process.argv[2]) throw new Error('Pass the built Windows release directory.');
const release = path.resolve(process.argv[2]);
const manifest = JSON.parse(fs.readFileSync(path.join(release, 'release-manifest.json')));
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-coexist-'));
const home = path.join(temp, 'home');
const checkout = path.join(temp, 'dev');
const testParent = path.join(temp, 'tests');
const debug = path.join(REPO_ROOT, 'sidecar/build/windows/Debug');
const shell = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe');
const dart = findDart();
const runBuild = promisify(execFile);
const runs = new Set();
const releaseReply = 'release-chat-persisted';
const sha = (file) => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
let reply;
const model = http.createServer(async (req, res) => {
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const isDev = Buffer.concat(chunks).toString().includes('dev ffi');
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  const send = event => res.write('data: ' + JSON.stringify(event) + '\n\n');
  send({ type: 'message_start', message: { usage: { input_tokens: 5, output_tokens: 1 } } });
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
  if (bundled) env.ALIASAGENT_PROGRAM_ROOT = release;
  const args = bundled ? [path.join(release, manifest.core)] :
    ['run', path.join(REPO_ROOT, 'bin/alias_agent_core.dart')];
  args.push('--profile', profile, '--web-root', bundled ? path.join(release, manifest.webRoot) : path.join(REPO_ROOT, 'web/dist'));
  if (profile !== 'daily') args.push('--port', '0');
  if (profile === 'test') args.push('--data-root', testParent);
  const logFile = path.join(temp, launchId + '.log');
  const out = fs.openSync(logFile, 'w');
  let child;
  try {
    child = spawn(bundled ? path.join(release, manifest.runtime) : dart, args,
      { cwd: checkout, env, windowsHide: true, stdio: ['ignore', out, out] });
  } finally { fs.closeSync(out); }
  const run = { child, profile, launchId, logFile };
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
  run.module = execFileSync(shell, ['-NoProfile', '-Command',
    '[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-Process -Id ' + ping.pid +
      ').Modules | Where-Object ModuleName -eq sidecar.dll | ForEach-Object FileName'],
    { encoding: 'utf8', windowsHide: true }).trim();
  assert.ok(fs.existsSync(run.module), run.module);
  console.log(JSON.stringify({ started: profile, pid: ping.pid, url, module: run.module }));
  return run;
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
}
function publishDevelopment(source) {
  execFileSync(shell, ['-NoProfile', '-File', path.join(checkout, 'scripts/sync_sidecar_dll.ps1'),
    '-SourceDirectory', source], { windowsHide: true, stdio: 'inherit' });
}

try {
  for (const dir of [home, checkout, testParent, path.join(checkout, 'scripts')]) fs.mkdirSync(dir, { recursive: true });
  fs.copyFileSync(path.join(REPO_ROOT, 'scripts/sync_sidecar_dll.ps1'), path.join(checkout, 'scripts/sync_sidecar_dll.ps1'));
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
  const cfg = writeTempConfig(dailyRoot, { port, providerBaseUrl: 'http://127.0.0.1:' + model.address().port + '/v1' });
  writeTempConfig(path.join(home, '.aliasagent-dev'), { providerBaseUrl: 'http://127.0.0.1:' + model.address().port + '/v1' });
  const configHash = sha(cfg);
  fs.writeFileSync(path.join(testParent, 'keep'), 'parent');
  const daily = await start('daily');
  const firstDev = await start('dev');
  assert.equal(new URL(daily.url).port, String(port));
  assert.equal(daily.module.toLowerCase(), path.join(release, 'native/sidecar.dll').toLowerCase());
  const original = sha(daily.module);
  const dailyFiles = [path.join(dailyRoot, 'attachments', 'keep.txt'), path.join(home, 'workspace-sentinel.txt')];
  fs.mkdirSync(path.dirname(dailyFiles[0]), { recursive: true });
  for (const filename of dailyFiles) fs.writeFileSync(filename, 'daily-sentinel');
  const oldDev = sha(firstDev.module);
  const tests = await Promise.all([start('test'), start('test')]);
  for (const [idx, run] of tests.entries()) await run.rpc.request('session.create', { title: 'test-' + idx });
  assert.deepEqual((await tests[0].rpc.request('session.list')).sessions.map(s => s.title), ['test-0']);
  await stop(tests[0]);
  assert.deepEqual((await tests[1].rpc.request('session.list')).sessions.map(s => s.title), ['test-1']);
  await firstDev.rpc.request('session.create', { title: 'dev-persisted' });
  const { session } = await daily.rpc.request('session.create', { title: 'daily-persisted' });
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
  const sent = daily.rpc.request('agent.send', { sessionId: session.id, text: 'hold my reply' }, 180000);
  sent.catch(() => {});
  await waitFor(() => !!reply, 'local fixture received daily request');
  await runBuild(cmake, ['--build', buildDir, '--config', 'Debug'], { windowsHide: true, stdio: 'inherit' });
  fs.copyFileSync(path.join(buildDir, 'Debug/sidecar.dll'), path.join(rebuilt, 'sidecar.dll'));
  assert.ok(fs.readFileSync(path.join(rebuilt, 'sidecar.dll')).includes(Buffer.from(fixtureMarker)));
  for (const name of fs.readdirSync(debug).filter(n => /^(libcurl|zlib).*\.dll$/i.test(n)))
    fs.copyFileSync(path.join(debug, name), path.join(rebuilt, name));
  publishDevelopment(rebuilt);
  await stop(firstDev);
  const dev = await start('dev');
  assert.notEqual(sha(dev.module), oldDev);
  assert.equal(sha(dev.module), sha(path.join(rebuilt, 'sidecar.dll')));
  const devSessions = (await dev.rpc.request('session.list')).sessions;
  assert.deepEqual(devSessions.map(s => s.title), ['dev-persisted']);
  await dev.rpc.request('agent.send', { sessionId: devSessions[0].id, text: 'dev ffi' }, 90000);
  reply();
  reply = undefined;
  await sent;
  const deadline = Date.now() + 30000;
  while (!(await daily.rpc.request('message.query', { sessionId: session.id, pageSize: 40 }))
    .messages.some(row => row.content === releaseReply)) {
    assert.ok(Date.now() < deadline, 'daily chat did not complete');
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  const devHistory = await dev.rpc.request('message.query', { sessionId: devSessions[0].id, pageSize: 40 });
  assert.ok(devHistory.messages.some(m => m.content === 'dev ffi ok'));
  assert.deepEqual((await daily.rpc.request('session.list')).sessions.map(s => s.title), ['daily-persisted']);
  assert.equal((await daily.rpc.request('core.ping')).pid, daily.pid);
  assert.equal(sha(daily.module), original);
  assert.equal(sha(cfg), configHash);
  for (const filename of dailyFiles) assert.equal(fs.readFileSync(filename, 'utf8'), 'daily-sentinel');
  await stop(tests[1]);
  assert.deepEqual(fs.readdirSync(testParent), ['keep']);
  console.log(JSON.stringify({ dailyPid: daily.pid, dailyPort: port, dailyModule: daily.module,
    devBefore: firstDev.module, devAfter: dev.module, dailyChat: releaseReply, testRootsClean: true }));
  await stop(dev);
  await stop(daily);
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
