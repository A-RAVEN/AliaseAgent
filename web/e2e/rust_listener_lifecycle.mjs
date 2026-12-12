import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { crc32 } from 'node:zlib';
import { DIST, REPO_ROOT, Rpc, log, startRealCore, waitFor, writeTempConfig } from './real_core.mjs';
import { openProcessObserver } from './rust_listener_process_observer.mjs';

const argv = process.argv.slice(2);
assert.equal(process.platform, 'win32', 'This check uses the Windows process and listener tables');
assert.equal(argv.length, 2, 'Usage: node web/e2e/rust_listener_lifecycle.mjs <host.exe> <worker.exe>');
const [host, workerFile] = argv.map((file) => fs.realpathSync.native(file));
const prefix = 'aliasagent-rust-listener-lifecycle-';
const hostArgs = ['--worker', workerFile, '--worker-arg=--native-worker'];
const processObserver = await openProcessObserver();
const runOptions = {
  tempPrefix: prefix,
  startupTimeoutMs: 30000,
  coreCommand: { executable: host, args: hostArgs },
};
const runs = [];
const maxAttachmentBytes = 32 * 1024 * 1024;
const maxWebSocketBytes = 48 * 1024 * 1024;

function listeners() {
  const raw = execFileSync('netstat.exe', ['-ano', '-p', 'tcp'],
    { encoding: 'utf8', windowsHide: true, timeout: 8000 });
  // Listening rows have a zero foreign port, regardless of the localized state label.
  return raw.split(/\r?\n/).map((line) => line.trim().split(/\s+/))
    .filter(([protocol, , foreign]) => protocol === 'TCP' && foreign?.endsWith(':0'))
    .map(([, local, , , pid]) => ({ local, pid: Number(pid) }));
}

const exited = (child) => child.exitCode !== null || child.signalCode !== null;

async function inspect(run) {
  const rpc = await Rpc.connect(run.wsUrl);
  let ping;
  try {
    ping = await rpc.request('core.ping');
  } finally {
    rpc.close();
  }
  assert.equal(ping.launchId, run.launchId);
  assert.ok(Number.isSafeInteger(ping.pid));
  const [hostProcess, worker] = await Promise.all([
    processObserver.inspect(run.child.pid), processObserver.trackWorker(ping.pid),
  ]);
  assert.ok(hostProcess, 'spawn must identify a running Rust listener');
  assert.equal(hostProcess.ParentProcessId, process.pid);
  assert.equal(path.relative(host, hostProcess.ExecutablePath), '');
  assert.ok(worker, 'core.ping must identify a running worker');
  assert.equal(worker.ProcessId, ping.pid);
  assert.equal(worker.ParentProcessId, run.child.pid);
  assert.equal(path.relative(workerFile, worker.ExecutablePath), '');
  run.worker = worker;
  const all = listeners();
  const endpoint = new URL(run.url).host;
  assert.deepEqual(all.filter(({ pid }) => pid === run.child.pid), [{ local: endpoint, pid: run.child.pid }]);
  assert.deepEqual(all.filter(({ pid }) => pid === ping.pid), [], 'Worker must have no TCP listener');
  log('listener ownership', { endpoint, hostPid: run.child.pid, workerPid: ping.pid });
}

async function start(restartRoot) {
  const run = await startRealCore({ ...runOptions, restartRoot });
  runs.push(run);
  await inspect(run);
  return run;
}

async function checkClients(run) {
  const clients = [];
  const connect = async () => {
    const client = await Rpc.connect(run.wsUrl);
    clients.push(client);
    return client;
  };
  try {
    const [a, b, transient] = await Promise.all([connect(), connect(), connect()]);
    assert.equal(a.nextId, b.nextId);
    const ping = a.request('core.ping');
    const missing = assert.rejects(b.request('e2e.listener.unknown'), /method|方法/i);
    transient.socket.terminate();
    assert.equal((await ping).pid, run.worker.ProcessId);
    await missing;
    const newcomer = await connect();
    const replies = await Promise.all([a.request('core.ping'), b.request('core.ping'), newcomer.request('core.ping')]);
    assert.ok(replies.every((reply) => reply.launchId === run.launchId));
    await checkAttachment(a);
    const closed = new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('oversized WS frame was not closed')), 10000);
      newcomer.socket.once('close', (code) => {
        clearTimeout(timer);
        resolve(code);
      });
      newcomer.socket.send('x'.repeat(maxWebSocketBytes + 1));
    });
    const oversizedClose = await closed;
    assert.ok([1006, 1009].includes(oversizedClose), 'Oversized WS frame must close the offending client');
    assert.equal((await a.request('core.ping')).launchId, run.launchId);
    log('WS clients', { sharedRpcId: 1, distinctResponses: true, disconnectIsolated: true, oversizedClose });
  } finally {
    for (const client of clients) client.close();
  }
}

async function checkAttachment(rpc) {
  const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aOc8AAAAASUVORK5CYII=', 'base64');
  const raw = Buffer.alloc(maxAttachmentBytes, 0x61);
  const end = raw.length - 12;
  const offset = pixel.copy(raw, 0, 0, pixel.length - 12);
  raw.writeUInt32BE(end - offset - 12, offset);
  raw.write('tEXtComment\0', offset + 4);
  raw.writeUInt32BE(crc32(raw.subarray(offset + 4, end - 4)), end - 4);
  pixel.copy(raw, end, pixel.length - 12);
  const base64 = raw.toString('base64');
  const uploaded = await rpc.request('attachment.upload', { filename: 'limit.png', base64 }, 30000);
  assert.equal(uploaded.bytes, maxAttachmentBytes);
  assert.equal(uploaded.mediaType, 'image/png');
  const read = await rpc.request('attachment.read', { path: uploaded.path }, 30000);
  const responseBytes = Buffer.from(read.base64, 'base64');
  assert.equal(responseBytes.length, maxAttachmentBytes);
  const digest = bytes => createHash('sha256').update(bytes).digest('hex');
  assert.equal(digest(responseBytes), digest(raw));
  const oversizedImage = Buffer.concat([raw, Buffer.from([0])]).toString('base64');
  await assert.rejects(rpc.request('attachment.upload', { filename: 'oversized.png', base64: oversizedImage }, 30000),
    /超过单张上限/);
  log('attachment boundary', { rawBytes: raw.length, encodedBytes: base64.length,
    verifiedSha256: digest(raw), oversizedImageRejected: true });
}

async function assertReleased(run) {
  await waitFor(() => exited(run.child), 'Rust host exit');
  await waitFor(async () => !await processObserver.workerRunning(run.worker), 'native worker exit');
  const local = new URL(run.url).host;
  await waitFor(() => !listeners().some((row) => row.local === local), 'loopback listener released');
}

async function checkIdleReconnects(run) {
  const established = await Rpc.connect(run.wsUrl);
  const idleMs = 15000;
  const newCount = 8;
  try {
    assert.equal((await established.request('core.ping')).launchId, run.launchId);
    for (let round = 1; round <= 2; round++) {
      const idleStart = performance.now();
      await delay(idleMs);
      const idleElapsedMs = Math.round(performance.now() - idleStart);
      const probes = await Promise.allSettled(Array.from({ length: newCount }, () => Rpc.connect(run.wsUrl)));
      const connected = probes.filter((probe) => probe.status === 'fulfilled').map((probe) => probe.value);
      try {
        assert.equal(connected.length, newCount,
          probes.filter((probe) => probe.status === 'rejected').map((probe) => probe.reason.message).join('; '));
        const replies = await Promise.all([established, ...connected].map((peer) => peer.request('core.ping')));
        assert.ok(replies.every(({ launchId }) => launchId === run.launchId));
        log('idle and reconnect', { round, idleElapsedMs, existing: 1, newConnections: connected.length, launchId: run.launchId });
      } finally {
        for (const peer of connected) peer.close();
      }
    }
  } finally {
    established.close();
  }
}

async function checkedExit(label, executable, args, { pipe = false, input, profile = 'test', empty = false } = {}) {
  const dir = fs.mkdtempSync(path.join(fs.realpathSync.native(os.tmpdir()), prefix));
  const config = writeTempConfig(dir);
  const lock = path.join(dir, 'core.lock');
  const dataBefore = fs.readdirSync(dir);
  const child = spawn(executable, [...args, '--profile', profile, '--config', config,
    '--lock', lock, '--web-root', DIST], {
    cwd: REPO_ROOT,
    env: {
      ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
        !/key|token|secret|credential|password|codex_home|^git_config_|^aliasagent_/i.test(key))),
      ALIASAGENT_PROFILE: profile,
      ALIASAGENT_DATA_ROOT: dir,
      ALIASAGENT_LAUNCH_ID: randomUUID(),
      ...(pipe && { ALIASAGENT_PIPE_WORKER: '1', ALIASAGENT_PIPE_PORT: '49152', ALIASAGENT_EXECUTION_VERSION: '1' }),
      ...(pipe && input && {ALIASAGENT_PROGRAM_ROOT: REPO_ROOT}),
    },
    stdio: ['pipe', 'pipe', 'pipe'],
    windowsHide: true,
  });
  let stdout = '';
  let stderr = '';
  let spawnError;
  let closed = false;
  child.on('error', (error) => { spawnError = error; });
  child.on('close', () => { closed = true; });
  child.stdin.on('error', () => {});
  child.stdout.on('data', (chunk) => { stdout += chunk; });
  child.stderr.on('data', (chunk) => { stderr += chunk; });
  try {
    if (input) {
      await waitFor(() => /"kind":"ready"/.test(stdout) || exited(child) || spawnError, `${label} ready`);
      assert.match(stdout, /"kind":"ready"/, stderr);
      child.stdin.end(input);
    } else {
      child.stdin.end();
    }
    await waitFor(() => closed || spawnError, `${label} exit`);
    if (spawnError) throw spawnError;
    assert.ok(Number.isInteger(child.exitCode) && child.exitCode > 0,
      `${label} must report rejection with a nonzero exit code: ${stderr}`);
    if (empty) {
      assert.deepEqual(fs.readdirSync(dir), dataBefore, 'Rejected launch wrote test data');
      assert.doesNotMatch(stdout, /URL:|"kind":"ready"/);
    }
    log(label, { exitCode: child.exitCode, stdout: stdout.trim(), stderr: stderr.trim().slice(-1200) });
    return { stdout, stderr };
  } finally {
    if (child.pid && !exited(child)) {
      child.kill('SIGKILL');
      await waitFor(() => exited(child), `${label} test process stopped`);
    }
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

let suiteError;
try {
  const original = await start();
  await checkClients(original);
  await checkIdleReconnects(original);
  const port = new URL(original.url).port;
  const occupied = await checkedExit('occupied port', host, [...hostArgs, '--port', port], { empty: true });
  assert.match(occupied.stderr, /bind|10048|already in use/i);
  const invalidPort = await checkedExit('invalid port rejected', host, [...hostArgs, '--port', '65536'], { empty: true });
  assert.match(invalidPort.stderr, /--port must be an integer in 0\.\.=65535/i);
  const holder = await Rpc.connect(original.wsUrl);
  try {
    assert.equal((await holder.request('core.ping')).launchId, original.launchId);
  } finally {
    holder.close();
  }

  original.child.kill('SIGKILL');
  await assertReleased(original);
  log('host forced exit', { hostPid: original.child.pid, workerExited: true });
  const afterHost = await start(original.tempRoot);
  const interruptedClient = await Rpc.connect(afterHost.wsUrl);
  let interruptedClose;
  interruptedClient.socket.once('close', (code) => { interruptedClose = code; });
  assert.ok(await processObserver.terminateWorker(afterHost.worker), 'must terminate the original native worker');
  try {
    await assertReleased(afterHost);
    await waitFor(() => interruptedClose !== undefined, 'WebSocket closed after worker exit');
  } finally {
    interruptedClient.close();
  }
  log('worker forced exit', { workerPid: afterHost.worker.ProcessId, hostExited: true, interruptedClose });
  const afterWorker = await start(original.tempRoot);
  const finalClient = await Rpc.connect(afterWorker.wsUrl);
  try {
    const shutdown = await finalClient.request('core.shutdown');
    assert.equal(shutdown.ok, true);
    log('graceful shutdown reply', shutdown);
  } finally {
    finalClient.close();
  }
  await assertReleased(afterWorker);

  const invalidFrameMarker = 'SYNTHETIC_PRIVATE_PIPE_FRAME';
  const invalid = await checkedExit('malformed line to native worker', workerFile, ['--native-worker', '--port', '49152'],
    { pipe: true, input: invalidFrameMarker + '\n' });
  assert.match(invalid.stderr, /invalid frame/i);
  assert.ok(!invalid.stderr.includes(invalidFrameMarker), 'worker diagnostics must omit the input frame');
  const malformedWorker = fileURLToPath(new URL('./rust_listener_lifecycle_bad_worker.mjs', import.meta.url));
  const invalidOutput = await checkedExit('malformed line to Rust listener', host,
    ['--worker', process.execPath, `--worker-arg=${malformedWorker}`, '--port', '0'], { empty: true });
  assert.match(invalidOutput.stderr, /invalid worker frame/i);
  const rejectedHost = await checkedExit('non-test host rejected', host, [...hostArgs, '--port', '0'],
    { profile: 'dev', empty: true });
  assert.match(rejectedHost.stderr, /requires --profile test/i);
  const rejectedWorker = await checkedExit('worker rejects missing program root', workerFile, ['--native-worker', '--port', '49152'],
    { profile: 'dev', pipe: true, empty: true });
  assert.match(rejectedWorker.stderr, /inconsistent native process identity/i);
} catch (error) {
  suiteError = error;
}

const cleanupErrors = [];
const retainedRoots = new Set();
for (const run of runs.reverse()) {
  try {
    try {
      await run.stop({ keepData: true });
    } finally {
      if (run.worker) {
        await processObserver.terminateWorker(run.worker);
        await waitFor(async () => !await processObserver.workerRunning(run.worker), 'owned worker cleanup');
      }
    }
  } catch (error) {
    retainedRoots.add(run.tempRoot);
    cleanupErrors.push(error);
  }
}
for (const root of new Set(runs.map((run) => run.tempRoot))) {
  if (retainedRoots.has(root)) continue;
  try {
    fs.rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  } catch (error) {
    cleanupErrors.push(error);
  }
}
await processObserver.close().catch((error) => cleanupErrors.push(error));
if (cleanupErrors.length) {
  throw new AggregateError(suiteError ? [suiteError, ...cleanupErrors] : cleanupErrors,
    'Lifecycle checks did not finish cleanly');
}
if (suiteError) throw suiteError;
