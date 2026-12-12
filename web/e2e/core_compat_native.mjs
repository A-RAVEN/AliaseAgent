// Native release adapter for the frozen wire-protocol scenarios. This file
// never runs the desktop or CLI. CLI evidence comes from an existing record.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { startRealCore, waitFor } from './real_core.mjs';

const sha = bytes => createHash('sha256').update(bytes).digest('hex');

export function nativeTarget(programRoot, manifest, manifestSha256) {
  assert.equal(manifest.nativeRust, true);
  assert.equal(manifest.transport, 'rust');
  assert.equal(manifest.architecture, 'win-x64');
  assert.equal(manifest.host, 'core/aliasagent-core.exe');
  assert.equal(manifest.worker, 'core/aliasagent-worker.exe');
  assert.equal(manifest.cli, 'aliasagent.exe');
  assert.equal(manifest.webRoot, 'web/dist');
  const allowed = new Set(['version', 'architecture', 'shell', 'cli', 'transport', 'nativeRust',
    'worker', 'host', 'webRoot', 'files', 'reusedManifestSha256', 'sidecarOverrideSha256']);
  for (const field of Object.keys(manifest)) {
    assert(allowed.has(field), 'Unexpected manifest field ' + field);
  }
  const check = relative => {
    const entries = manifest.files.filter(item => item.path === relative);
    assert.equal(entries.length, 1, 'Missing or duplicate release file ' + relative);
    const file = path.join(programRoot, relative);
    assert.equal(path.relative(file, fs.realpathSync.native(file)), '', 'Linked release file ' + relative);
    const digest = sha(fs.readFileSync(file));
    assert.equal(digest, entries[0].sha256.toLowerCase(), 'Release hash mismatch ' + relative);
    return digest;
  };
  const hostSha256 = check(manifest.host);
  const workerSha256 = check(manifest.worker);
  assert.equal(workerSha256, hostSha256, 'Worker and host must be the same build');
  const cliSha256 = check(manifest.cli);
  const sidecarSha256 = check('native/sidecar.dll');
  check('web/dist/index.html');
  const executable = path.join(programRoot, manifest.host);
  const worker = path.join(programRoot, manifest.worker);
  return {
    identity: { kind: 'native-release', version: manifest.version, programRoot, executable,
      worker, manifestSha256, hostSha256, workerSha256, cliSha256, sidecarSha256 },
    command: { executable, args: ['--worker', worker, '--worker-arg=--native-worker'],
      programRoot, webRoot: path.join(programRoot, manifest.webRoot) },
  };
}

// A packaged host needs an explicit nonzero port. The existing harness
// passes it on the command line, overriding the fixture's core.port=0.
async function loopbackPort(port = 0) {
  const server = net.createServer();
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen({ host: '127.0.0.1', port, exclusive: true }, resolve);
  });
  const actual = server.address().port;
  await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
  return actual;
}

function exited(pid) {
  try { process.kill(pid, 0); return false; }
  catch (error) {
    if (error.code !== 'ESRCH') throw error;
    return true;
  }
}

async function collect(record, root, logPath, reportFile, keepData) {
  // startRealCore truncates core.log when restarting the same root. Archive
  // it before handing that root back, even when startup failed.
  const log = fs.readFileSync(logPath);
  record.log = path.join(reportFile ? path.dirname(path.resolve(reportFile)) : os.tmpdir(),
    'aliasagent-compat-' + record.launchId + '.log');
  fs.writeFileSync(record.log, log, { flag: 'wx' });
  record.logSha256 = sha(log);
  if (record.hostPid) {
    assert(record.hostExit !== null || record.hostSignal !== null, 'Native host still running');
  }
  const match = /\[rust-worker\] pid=(\d+) profile=test port=(\d+) lock acquired/.exec(log.toString('utf8'));
  if (match) {
    record.workerPid = Number(match[1]);
    assert.equal(Number(match[2]), record.port);
    await waitFor(() => exited(record.workerPid), '原生 worker 退出', 5000);
    record.workerStopped = true;
  }
  await loopbackPort(record.port);
  record.portReleased = true;
  const retain = keepData && record.hostExit === 0 && record.workerStopped;
  if (!retain) {
    const parent = fs.realpathSync.native(process.env.ALIASAGENT_TEST_PARENT ?? os.tmpdir());
    assert.equal(path.dirname(root), parent);
    assert(path.basename(root).startsWith(record.prefix));
    assert.equal(path.relative(root, fs.realpathSync.native(root)), '');
    fs.rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
  record.keptForRestart = Boolean(retain);
  record.cleaned = true;
}

export async function startNative(options, selected, launches, reportFile) {
  assert(['aliasagent-compat-chat-', 'aliasagent-core-compaction-'].includes(options.tempPrefix));
  if (options.restartRoot) {
    assert(launches.some(run => run.keptForRestart && run.dataRoot === path.join(options.restartRoot, 'data')));
  }
  const port = await loopbackPort();
  const record = { prefix: options.tempPrefix, port, restart: !!options.restartRoot,
    startedAt: new Date().toISOString(), cleaned: false };
  launches.push(record);
  let core;
  try {
    core = await startRealCore({ ...options, retainOnFailure: true,
      coreCommand: { ...selected.command, port } });
  } catch (error) {
    if (error.testLogPath) {
      record.launchId = error.testLaunchId;
      record.dataRoot = path.join(error.testRoot, 'data');
      await collect(record, error.testRoot, error.testLogPath, reportFile, false);
    }
    throw error;
  }
  record.launchId = core.launchId;
  record.dataRoot = core.configDir;
  record.hostPid = core.child.pid;
  const stop = core.stop;
  let stopping;
  const shutdown = async ({ keepData = false, requestShutdown } = {}) => {
    try {
      await stop({ keepData: true, requestShutdown });
    } finally {
      record.hostExit = core.child.exitCode;
      record.hostSignal = core.child.signalCode;
      await collect(record, core.tempRoot, core.logPath, reportFile, keepData);
    }
    assert.equal(record.hostExit, 0, 'Native compatibility host did not exit cleanly');
    assert(record.workerStopped, 'Missing native worker process identity in ' + record.log);
  };
  core.stop = opts => stopping ??= shutdown(opts);
  if (new URL(core.url).port !== String(port)) {
    await core.stop();
    throw new Error('Unexpected native listener port');
  }
  return core;
}

export function readCliEvidence(file, target) {
  const source = fs.realpathSync.native(file);
  const bytes = fs.readFileSync(source);
  const state = JSON.parse(bytes.toString('utf8'));
  assert(Array.isArray(state.calls) && Array.isArray(state.launches) && state.launches.length);
  // stage5_native resumes completed steps across builds. A global step is
  // therefore never proof that it ran against any one launch or manifest.
  const times = state.launches.map(attempt => Date.parse(attempt.at));
  const attempts = state.launches.map((attempt, index) => {
    assert(Number.isFinite(times[index]) && (!index || times[index] > times[index - 1]));
    assert.match(attempt.hash, /^[a-f0-9]{64}$/i);
    return { mode: attempt.mode, version: attempt.version, manifestSha256: attempt.hash,
      sameArtifact: attempt.hash === target.manifestSha256 && attempt.version === target.version,
      at: attempt.at, shellPid: attempt.pid, workerPid: attempt.worker, launchId: attempt.launchId,
      portReleased: attempt.portReleased === true, workerStopped: attempt.workerStopped === true,
      calls: [] };
  });
  const unassigned = [];
  for (const [ordinal, call] of state.calls.entries()) {
    const at = Date.parse(call.at);
    const index = times.findLastIndex(t => t <= at);
    if (index < 0 || times[index] === at) {
      unassigned.push(ordinal);
      continue;
    }
    // Retain the original call index and digests. Do not include payloads,
    // secrets or the text of failed calls in this report.
    attempts[index].calls.push({ ordinal, command: call.command, at: call.at,
      pid: call.pid, exit: call.exit, code: call.code, request: call.request, response: call.response });
  }
  return { source, sha256: sha(bytes), attribution: 'launch timestamps',
    matchingBuild: attempts.filter(a => a.sameArtifact),
    otherArtifacts: attempts.filter(a => !a.sameArtifact),
    unassignedCallIndexes: unassigned, unassignedStepNames: Object.keys(state.steps ?? {}) };
}
