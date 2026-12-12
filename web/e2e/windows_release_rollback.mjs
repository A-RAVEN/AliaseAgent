import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import net from 'node:net';
import os from 'node:os';
import http from 'node:http';
import { once } from 'node:events';
import { createHash, randomUUID } from 'node:crypto';
import { spawn, spawnSync } from 'node:child_process';
import { setTimeout as delay } from 'node:timers/promises';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { sendFixtureChat } from './provider_catalog_chat.mjs';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const base = path.join(repo, 'build', '1d-transport-discovery');
const args = process.argv.slice(2);
const [previousArg, candidateArg, outputName, portArg] = args.filter(arg => !arg.startsWith('--'));
const options = args.filter(arg => arg.startsWith('--'));
assert(previousArg && candidateArg && /^[A-Za-z0-9_-]+$/.test(outputName ?? '') &&
  options.every(arg => ['--resume', '--replace-candidate', '--selftest=separate', '--selftest=failed'].includes(arg)) &&
  new Set(options).size === options.length && options.filter(arg => arg.startsWith('--selftest=')).length <= 1,
  'node web/e2e/windows_release_rollback.mjs <previous-release> <candidate-release> <output-name> [fixed-port] [--resume] [--replace-candidate] [--selftest=separate|--selftest=failed]');
const previousSource = fs.realpathSync(previousArg);
const candidateSource = fs.realpathSync(candidateArg);
assert.notEqual(previousSource.toLowerCase(), candidateSource.toLowerCase());
const output = path.join(base, outputName);
const resume = options.includes('--resume');
const replaceCandidate = options.includes('--replace-candidate');
assert(resume || !replaceCandidate, '--replace-candidate requires --resume');
const selftestMode = options.find(arg => arg.startsWith('--selftest='))?.split('=')[1];
const stateFile = name => path.join(output, name + '.json');
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const same = (a, b) => path.normalize(a).toLowerCase() === path.normalize(b).toLowerCase();
function contained(root, file) {
  return fs.realpathSync.native(file).toLowerCase().startsWith(fs.realpathSync.native(root).toLowerCase() + path.sep);
}
const originalArtifacts = resume ? read(stateFile('artifacts')) : null;
const priorReleased = resume ? read(stateFile('previous-released')) : null;
const sandbox = resume ? fs.realpathSync.native(originalArtifacts.sandbox) :
  fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-release-'));
assert(same(path.dirname(sandbox), fs.realpathSync.native(os.tmpdir())) &&
  /^aliasagent-release-[A-Za-z0-9]+$/.test(path.basename(sandbox)), 'Invalid isolated sandbox');
const port = Number(portArg ?? priorReleased?.port ?? '55264');
assert(Number.isInteger(port) && port > 1024 && port <= 65535);
const system = process.env.SystemRoot;
const ps = path.join(system, 'System32/WindowsPowerShell/v1.0/powershell.exe');
const home = path.join(sandbox, 'home');
const data = path.join(home, '.aliasagent');
const cwd = path.join(sandbox, 'unrelated-cwd');
const temp = path.join(sandbox, 'temp');
const env = {
  SystemRoot: system, WINDIR: system, ComSpec: path.join(system, 'System32/cmd.exe'),
  Path: path.join(system, 'System32'), TEMP: temp, TMP: temp, USERPROFILE: home,
  APPDATA: home, LOCALAPPDATA: home, HOME: home,
};
const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jPuoAAAAASUVORK5CYII=';
let marker = '1D ' + randomUUID().slice(0, 8);
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const quote = value => "'" + value.replaceAll("'", "''") + "'";
const save = (name, value) => {
  const target = stateFile(name);
  const tmp = target + '.' + randomUUID() + '.tmp';
  fs.writeFileSync(tmp, JSON.stringify(value, null, 2), {flag: 'wx'});
  fs.renameSync(tmp, target);
};
const captureScript = path.join(repo, 'scripts', 'capture_windows_release_window.ps1');
const priorManifestSha = 'acc9d4f5137bdde8214e2c250312d530e1b38896b6789949f6e25bafd0a791b7';
const toolReply = '收到本轮真实工具结果。';
const providerName = 'qa-release-gateway';
const model = 'e2e-model';
const contextWindow = 100000;
const vmUri = path.join(data, 'core.vmuri');

function run(exe, args, input, timeout = 30000) {
  const result = spawnSync(exe, args, { cwd, env, input, encoding: 'utf8', windowsHide: true,
    timeout, maxBuffer: 8 * 1024 * 1024 });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${path.basename(exe)} command failed (${result.status ?? result.signal})`);
  return result.stdout.trim();
}

function power(script) {
  return run(ps, ['-NoProfile', '-EncodedCommand', Buffer.from(
    "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; " + script,
    'utf16le').toString('base64')]);
}

async function until(check, description, tries = 60) {
  for (let i = 0; i < tries; i++) {
    try { const result = await check(); if (result) return result; } catch {}
    await delay(750);
  }
  throw new Error(description);
}

const processes = () => JSON.parse(power(
  '@(Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,ExecutablePath) | ConvertTo-Json -Compress'));
const listeningRows = (portNumber = port) => JSON.parse(power(
  `ConvertTo-Json -Compress -InputObject @(Get-NetTCPConnection -ErrorAction SilentlyContinue -State Listen -LocalPort ${portNumber} | Select-Object LocalAddress,OwningProcess)`));
const listener = (portNumber = port) => listeningRows(portNumber).map(row => row.OwningProcess);
function lockAvailable() {
  const lock = path.join(data, 'core.lock');
  if (!fs.existsSync(lock)) return true;
  return power(`$f=[IO.File]::Open(${quote(lock)},'Open','ReadWrite','ReadWrite'); try { try { $f.Lock(0,1); $f.Unlock(0,1); 'free' } catch [IO.IOException] { 'held' } } finally { $f.Dispose() }`) === 'free';
}
function freePort(portNumber = port, host = '127.0.0.1') {
  return new Promise(resolve => {
    const server = net.createServer();
    server.once('error', () => resolve(false));
    server.listen({ host, port: portNumber, exclusive: true },
      () => server.close(() => resolve(true)));
  });
}

function inventory(root) {
  const manifestName = path.join(root, 'release-manifest.json');
  const manifest = read(manifestName);
  const files = Object.fromEntries(manifest.files.map(file => {
    assert(/^[\w.-]+(?:\/[\w.-]+)*$/.test(file.path) &&
      !file.path.split('/').some(component => ['.', '..'].includes(component)));
    assert.equal(hash(path.join(root, file.path)), file.sha256.toLowerCase(), 'Release manifest mismatch: ' + file.path);
    return [file.path, file.sha256];
  }));
  for (const key of ['shell', 'cli', 'runtime', 'core']) assert(files[manifest[key]], 'Missing manifest entry ' + key);
  return { version: manifest.version, transport: manifest.transport ?? null,
    manifestSha256: hash(manifestName), files, manifest };
}

function changeReleaseAcl(root, enabled) {
  const command = enabled ? 'AddAccessRule' : 'RemoveAccessRuleSpecific';
  power(`
    $acl = [IO.Directory]::GetAccessControl(${quote(root)})
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $rule = [Security.AccessControl.FileSystemAccessRule]::new(
      $sid, 'Write', 'ContainerInherit,ObjectInherit', 'None', 'Deny')
    $acl.${command}($rule)
    [IO.Directory]::SetAccessControl(${quote(root)}, $acl)
  `);
}

function copyVerifiedRelease(source, name, inv) {
  run(ps, ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
    path.join(repo, 'scripts', 'test_windows_release.ps1'), '-ProgramRoot', source,
    '-ExpectedManifestSha256', inv.manifestSha256, '-ExpectedCliSha256', inv.files[inv.manifest.cli]], undefined, 120000);
  const target = path.join(sandbox, name);
  power(`Copy-Item -LiteralPath ${quote(source)} -Destination ${quote(target)} -Recurse -ErrorAction Stop`);
  assert.equal(inventory(target).manifestSha256, inv.manifestSha256);
  return target;
}

function checkReleaseCopy(root, inv) {
  assert(contained(sandbox, root), 'Release copy escaped isolated sandbox');
  assert.equal(inventory(root).manifestSha256, inv.manifestSha256, 'Isolated release copy digest differs');
}

async function cli(root, manifest, method, params, options = {}) {
  const args = ['--profile', options.profile ?? 'daily', '--port', String(port)];
  if (options.config) args.push('--config', options.config);
  args.push('call', method);
  if (params === undefined) args.push('--empty');
  const child = spawn(path.join(root, manifest.cli), args,
    { cwd, env: options.env ?? env, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] });
  const chunks = [];
  child.stdout.on('data', chunk => chunks.push(chunk));
  child.stdin.on('error', () => {});
  child.stdin.end(params === undefined ? undefined : JSON.stringify(params));
  const timer = setTimeout(() => child.kill(), method === 'agent.send' ? 45000 : 12000);
  try {
    const [code] = await once(child, 'close');
    assert.equal(code, 0, 'Product CLI failed: ' + method);
    return JSON.parse(Buffer.concat(chunks).toString('utf8'));
  } finally {
    clearTimeout(timer);
  }
}

async function verifyVmService(workerPid) {
  try {
    const diagnostic = read(vmUri);
    const uri = new URL(diagnostic.uri);
    const host = uri.hostname === '[::1]' ? '::1' : uri.hostname;
    const authenticatedPath = uri.pathname.split('/').filter(Boolean).length === 1;
    assert(uri.protocol === 'http:' && ['127.0.0.1', '::1'].includes(host) && Number(uri.port) > 0 &&
      !uri.username && !uri.password && !uri.search && !uri.hash && authenticatedPath);
    assert.equal(diagnostic.pid, workerPid);
    const vmPort = Number(uri.port);
    assert.deepEqual(listeningRows(vmPort), [{ LocalAddress: host, OwningProcess: workerPid }]);
    const reply = await fetch(new URL('getVM', uri), {
      redirect: 'error', signal: AbortSignal.timeout(5000),
    });
    const result = reply.ok ? (await reply.json()).result : null;
    assert(result?.type === 'VM' && result.pid === workerPid);
    const unauthorized = await fetch(new URL('/getVM', uri), {
      redirect: 'manual', signal: AbortSignal.timeout(5000),
    });
    assert(!(unauthorized.ok && (await unauthorized.json().catch(() => null))?.result?.type === 'VM'));
    await unauthorized.body?.cancel().catch(() => {});
    return { port: vmPort, host };
  } catch {
    throw new Error('Packaged worker authenticated loopback getVM did not match its actual PID');
  }
}

function tree(root, manifest, shellPid) {
  const rows = processes();
  const shell = rows.find(row => row.ProcessId === shellPid);
  assert(shell?.ExecutablePath && same(shell.ExecutablePath, path.join(root, manifest.shell)));
  const kids = rows.filter(row => row.ParentProcessId === shellPid && row.ExecutablePath);
  const owners = listener();
  assert.equal(owners.length, 1);
  const host = kids.find(row => row.ProcessId === owners[0]);
  assert(host?.ExecutablePath, 'Shell does not own the listener directly');
  const runtimePath = path.join(root, manifest.runtime);
  const worker = same(host.ExecutablePath, runtimePath) ? host :
    rows.find(row => row.ParentProcessId === host.ProcessId && row.ExecutablePath && same(row.ExecutablePath, runtimePath));
  assert(worker, 'Packaged Dart worker was not found');
  const expectedHost = manifest.host ?? manifest.rustHost ?? manifest.transportHost ?? 'core/aliasagent-core.exe';
  assert(same(host.ExecutablePath, path.join(root, worker === host ? manifest.runtime : expectedHost)));
  return { shellPid, hostPid: host.ProcessId, workerPid: worker.ProcessId, port,
    transport: worker === host ? 'dart' : 'rust',
    hostSha256: hash(host.ExecutablePath), workerSha256: hash(worker.ExecutablePath),
    workerKernelSha256: hash(path.join(root, manifest.core)) };
}

function dbVersion() {
  const fd = fs.openSync(path.join(data, 'aliasagent.db'), 'r');
  try {
    const header = Buffer.alloc(100);
    assert.equal(fs.readSync(fd, header), header.length);
    assert.equal(header.subarray(0, 16).toString('latin1'), 'SQLite format 3\0');
    return header.readUInt32BE(60);
  } finally {
    fs.closeSync(fd);
  }
}

async function phase(name, root, inv, action) {
  assert(await freePort(), 'Previous port still occupied');
  assert(lockAvailable(), 'Previous core lock is held');
  const { manifest } = inv;
  const shell = spawn(path.join(root, manifest.shell),
    ['--profile', 'daily', '--port', String(port)], { cwd, env, stdio: 'ignore', windowsHide: false });
  shell.on('error', () => {});
  let observed, vmEndpoint;
  try {
    checkpoint = name + '.readiness';
    await until(async () => {
      if (!shell.pid || shell.exitCode !== null) return false;
      observed = tree(root, manifest, shell.pid);
      return (await cli(root, manifest, 'core.ping')).profile === 'daily';
    }, name + ': no daily business ping');
    assert.equal(observed.transport, name === 'candidate' ? 'rust' : 'dart');
    if (name === 'candidate') {
      checkpoint = name + '.vm-service';
      await until(() => fs.existsSync(vmUri), 'candidate did not write core.vmuri');
      vmEndpoint = await verifyVmService(observed.workerPid);
    }
    checkpoint = name + '.static';
    const document = await fetch(`http://127.0.0.1:${port}/`, { signal: AbortSignal.timeout(5000) });
    assert(document.ok && /id=["']root["']/.test(await document.text()), 'Packaged static index not served');
    const call = (method, params) => {
      checkpoint = name + '.' + method;
      return cli(root, manifest, method, params);
    };
    const proof = await action(call, shell.pid, manifest);
    save(name, { ...observed, manifestSha256: inv.manifestSha256, version: inv.version, static: true, proof,
      ...(vmEndpoint && { vmService: { enabled: true, loopback: true, authenticatedGetVM: true,
        unauthenticatedDenied: true, workerPidMatched: true } }) });
  } finally {
    cleanupCheckpoint = name + '.shutdown';
    try {
      if (observed) {
        await cli(root, manifest, 'core.shutdown');
        await until(() => {
          const active = new Set(processes().map(row => row.ProcessId));
          return !active.has(observed.hostPid) && !active.has(observed.workerPid) &&
            listener().length === 0 && lockAvailable();
        }, name + ': core/port/lock release not confirmed');
      }
    } finally {
      // WM_CLOSE hides this shell. End only the owned shell, after attempting CLI shutdown.
      if (shell.pid && shell.exitCode === null) {
        shell.kill();
        await until(() => shell.exitCode !== null || shell.signalCode !== null, name + ': shell exit not confirmed');
      }
    }
    if (observed) {
      assert(await freePort() && lockAvailable());
      if (vmEndpoint) assert(!fs.existsSync(vmUri) && await freePort(vmEndpoint.port, vmEndpoint.host),
        'VM diagnostic endpoint not released');
      save(name + '-released', { shellPid: shell.pid, hostPid: observed.hostPid,
        workerPid: observed.workerPid, port, lockReleased: true, schemaVersion: dbVersion(),
        ...(vmEndpoint && { vmUriRemoved: true, vmListenerReleased: true }) });
    }
    cleanupCheckpoint = null;
  }
}

const oldRelease = inventory(previousSource);
const newRelease = inventory(candidateSource);
assert.equal(oldRelease.manifestSha256, priorManifestSha, 'Prior release was not the recorded 1.1.0 artifact');
assert.equal(newRelease.transport, 'rust', 'Candidate manifest must name the Rust transport');
fs.mkdirSync(base, { recursive: true });
if (!resume) {
  fs.mkdirSync(output);
  for (const dir of [cwd, home, temp]) fs.mkdirSync(dir);
}
let checkpoint = 'prepare';
let cleanupCheckpoint = null;
let previous, candidate, sid, attachment, added, gatewayPort = 0;
const workspace = path.join(data, 'workspace');
const backup = path.join(output, 'backup-before-candidate');
const readOnly = [];
let prompt;
const gateway = http.createServer((req, res) => {
  if (req.method !== 'POST' || req.url !== '/v1/messages') return res.writeHead(404).end();
  sendFixtureChat(req, res, model).catch(() => res.destroy());
});
let providerBaseUrl;

function recoverPrevious() {
  const prior = read(stateFile('previous'));
  assert(prior.proof?.attachmentEqual === true && priorReleased.lockReleased === true &&
    priorReleased.port === port && prior.port === port && priorReleased.shellPid === prior.shellPid &&
    priorReleased.hostPid === prior.hostPid && priorReleased.workerPid === prior.workerPid &&
    prior.manifestSha256 === oldRelease.manifestSha256 && prior.transport === 'dart');
  assert(dbVersion() === priorReleased.schemaVersion, 'Shared data has an unexpected schema version');
  const previousTitle = /^((?:1D )[0-9a-f]{8}) before$/.exec(prior.proof.title);
  assert(previousTitle && /^[0-9a-f-]{36}$/i.test(prior.proof.sid), 'Invalid previous fixture identifiers');
  [, marker] = previousTitle;
  sid = prior.proof.sid;
  const configName = path.join(data, 'config.json');
  assert(contained(sandbox, configName) && contained(output, path.join(backup, 'config.json')) &&
    hash(configName) === hash(path.join(backup, 'config.json')), 'Shared fixture configuration differs from backup');
  const config = read(configName);
  const provider = config.providers?.[providerName];
  const gateway = /^http:\/\/127\.0\.0\.1:(\d{1,5})\/?$/.exec(provider?.base_url ?? '');
  gatewayPort = Number(gateway?.[1]);
  assert(Object.keys(config.providers).length === 1 && provider.api_key === 'qa-release-synthetic' &&
    Number.isInteger(gatewayPort) && gatewayPort > 1024 && gatewayPort <= 65535 && gatewayPort !== port,
  'Fixture provider is not the original synthetic loopback gateway');
  const attachments = path.join(data, 'attachments');
  const [file, ...extra] = fs.readdirSync(attachments);
  assert(!extra.length && /^\d+_rollback\.png$/.test(file ?? ''), 'Expected one synthetic attachment');
  attachment = path.join(attachments, file);
  const backupAttachment = path.join(backup, 'attachments', file);
  assert(contained(sandbox, attachment) && contained(output, backupAttachment) &&
    fs.readFileSync(attachment).toString('base64') === png && hash(attachment) === hash(backupAttachment),
  'Synthetic attachment differs from backup');
}

function phaseComplete(name, inv) {
  if (!fs.existsSync(stateFile(name)) || !fs.existsSync(stateFile(name + '-released'))) return false;
  const finished = read(stateFile(name));
  const released = read(stateFile(name + '-released'));
  return finished.manifestSha256 === inv.manifestSha256 && finished.port === port && released.port === port &&
    released.lockReleased === true && finished.shellPid === released.shellPid &&
    finished.hostPid === released.hostPid && finished.workerPid === released.workerPid;
}
async function verifyFixtureConfiguration(call) {
  const config = await call('config.get');
  assert.equal(config.missing, false);
  const provider = config.providers[providerName];
  const template = config.agentTypes.general;
  assert(provider?.baseUrl === providerBaseUrl, 'Synthetic provider was not read from the shared root');
  assert(template?.model === model && template?.provider === providerName &&
    Number(template.max_context_tokens) === contextWindow && template.tools.includes('read_file'),
  'Synthetic template settings were not read from the shared root');
}
try {
  checkpoint = 'verify-isolated-roots';
  if (resume) {
    assert(contained(base, output), 'Output directory escaped evidence root');
    for (const dir of [home, data, workspace, cwd, temp]) assert(contained(sandbox, dir));
    assert([path.join(data, 'aliasagent.db'), path.join(data, 'core.lock')]
      .every(file => contained(sandbox, file)), 'Isolated core files escaped their root');
    assert.equal(oldRelease.manifestSha256, originalArtifacts.oldRelease.manifestSha256,
      'Previous release differs from saved proof');
    previous = path.join(sandbox, '发行 1.1.0 baseline');
    checkReleaseCopy(previous, oldRelease);
    await until(async () => await freePort() && lockAvailable(), 'Shared port or data lock is occupied', 3);
    recoverPrevious();
    const activeFile = stateFile('active-candidate');
    const recordedCandidate = fs.existsSync(activeFile) ? read(activeFile) : {
      directory: '发行 1D candidate', manifestSha256: originalArtifacts.newRelease.manifestSha256,
    };
    assert(/^(发行 1D candidate|candidate-[a-f0-9]{16})$/.test(recordedCandidate.directory));
    if (recordedCandidate.manifestSha256 === newRelease.manifestSha256) {
      candidate = path.join(sandbox, recordedCandidate.directory);
      checkReleaseCopy(candidate, newRelease);
    } else {
      assert(replaceCandidate && !fs.existsSync(stateFile('candidate')) &&
        !fs.existsSync(stateFile('candidate-attempt')),
      'Candidate changed; only an untouched candidate phase may opt in to replacement');
      const directory = 'candidate-' + newRelease.manifestSha256.slice(0, 16);
      candidate = copyVerifiedRelease(candidateSource, directory, newRelease);
      save('active-candidate', {directory, manifestSha256: newRelease.manifestSha256,
        replacedManifestSha256: recordedCandidate.manifestSha256});
    }
  } else {
    previous = copyVerifiedRelease(previousSource, '发行 1.1.0 baseline', oldRelease);
    candidate = copyVerifiedRelease(candidateSource, '发行 1D candidate', newRelease);
    save('artifacts', {sandbox, oldRelease, newRelease});
    fs.mkdirSync(workspace, {recursive: true});
  }
  checkpoint = 'start-fixture-gateway';
  gateway.listen(gatewayPort, '127.0.0.1');
  await once(gateway, 'listening');
  providerBaseUrl = `http://127.0.0.1:${gateway.address().port}`;
  prompt = createInterface({input: process.stdin, output: process.stdout});
  checkpoint = 'make-packaged-copies-read-only';
  for (const root of [previous, candidate]) {
    changeReleaseAcl(root, true);
    readOnly.push(root);
    assert.throws(() => fs.writeFileSync(path.join(root, 'write-probe'), 'unexpected'),
      error => ['EACCES', 'EPERM'].includes(error.code), 'Release copy must be read-only before launch');
  }
  if (!resume) {
    await phase('previous', previous, oldRelease, async call => {
      assert.equal((await call('config.get')).missing, true);
      await call('config.save', { providers: { [providerName]: {
        base_url: providerBaseUrl, api_key: 'qa-release-synthetic',
      } } });
      await call('template.save', { name: 'general', provider: providerName, model,
        tools: ['read_file'], maxContextTokens: contextWindow });
      await verifyFixtureConfiguration(call);
      sid = (await call('session.create', { title: marker + ' before', workspace, agentType: 'general' })).session.id;
      attachment = (await call('attachment.upload', { filename: 'rollback.png', base64: png })).path;
      assert.equal((await call('attachment.read', { path: attachment })).base64, png);
      return { sid, title: marker + ' before', attachmentEqual: true };
    });
    checkpoint = 'backup-previous';
    fs.cpSync(data, backup, {recursive: true, filter: file => !/^(WebView2|logs|crashes)$/i.test(path.basename(file))});
  }
  checkpoint = 'candidate-selftest';
  const selftestRecord = fs.existsSync(stateFile(checkpoint)) ? read(stateFile(checkpoint)) : null;
  let selftestStatus;
  if (selftestRecord?.exitCode === 0 &&
      (selftestRecord.manifestSha256 ?? originalArtifacts?.newRelease.manifestSha256) === newRelease.manifestSha256) {
    selftestStatus = 'reused-success';
  } else if (selftestMode) {
    selftestStatus = selftestMode;
  } else {
    const selftestParent = fs.mkdtempSync(path.join(output, 'selftest-parent-'));
    try {
      run(path.join(candidate, newRelease.manifest.shell),
        ['--selftest', '--profile', 'test', '--data-root', selftestParent], undefined, 90000);
    } catch (error) {
      save('candidate-selftest-failure', {manifestSha256: newRelease.manifestSha256, scope: 'packaged shell selftest', type: error.name});
      throw error;
    }
    save(checkpoint, {exitCode: 0, scope: 'packaged shell default-health selftest', manifestSha256: newRelease.manifestSha256});
    selftestStatus = 'passed';
  }
  save('selftest-disposition', {status: selftestStatus, manifestSha256: newRelease.manifestSha256});
  checkpoint = 'candidate.begin';
  if (phaseComplete('candidate', newRelease)) {
    added = read(stateFile('candidate')).proof.added;
  } else await phase('candidate', candidate, newRelease, async (call, shellPid) => {
    await verifyFixtureConfiguration(call);
    assert.equal((await call('session.list')).sessions.find(row => row.id === sid)?.title, marker + ' before');
    assert.equal((await call('attachment.read', { path: attachment })).base64, png);
    const newTitle = marker + ' new';
    const title = marker + ' candidate write';
    const journal = fs.existsSync(stateFile('candidate-attempt')) ? read(stateFile('candidate-attempt')) :
      {clientSendId: randomUUID(), manifestSha256: newRelease.manifestSha256};
    assert.equal(journal.manifestSha256, newRelease.manifestSha256);
    save('candidate-attempt', journal);
    const existing = (await call('session.list')).sessions.filter(row => [newTitle, title].includes(row.title));
    assert(existing.length <= 1, 'Candidate isolation marker is ambiguous');
    added = existing[0]?.id ?? (await call('session.create', {title: newTitle, workspace, agentType: 'general'})).session.id;
    fs.writeFileSync(path.join(workspace, 'qa-preview-note.md'), '1D_ROLLBACK_TOOL_FILE');
    const {clientSendId} = journal;
    const turn = await call('agent.send', {
      sessionId: added, text: '[qa-preview:thought] Read the synthetic note.', clientSendId,
    });
    assert.equal(turn.status, 'completed');
    const history = (await call('message.query', { sessionId: added, pageSize: 30 })).messages;
    assert(history.some(entry => entry.content === toolReply), 'Tool result missing from candidate history');
    assert(JSON.stringify(history).includes('read_file'), 'Candidate history has no read_file tool entry');
    assert.equal((await call('session.rename', { sessionId: added, title })).session.title, title);
    assert.equal((await call('workspace.show', { target: 'session', id: added })).requested, true);
    const response = await prompt.question('可见壳已显示目标会话与工具结果且画面不含凭据时输入 CAPTURE：');
    if (response.trim() === 'CAPTURE') {
      run(ps, ['-NoProfile', '-File', captureScript, '-WindowPid', String(shellPid),
        '-ShellPath', path.join(candidate, newRelease.manifest.shell), '-Dest', path.join(output, 'candidate.png')]);
    }
    save('candidate-object', { sid: added, title, clientSendId });
    return { sid, added, clientSendId, attachmentEqual: true, tool: 'read_file', screenshot: response.trim() === 'CAPTURE' };
  });
  checkpoint = 'rollback.begin';
  if (!phaseComplete('rollback', oldRelease)) await phase('rollback', previous, oldRelease, async call => {
    await verifyFixtureConfiguration(call);
    const { title } = read(path.join(output, 'candidate-object.json'));
    assert([title, marker + ' rollback write'].includes(
      (await call('session.list')).sessions.find(row => row.id === added)?.title));
    const history = (await call('message.query', { sessionId: added, pageSize: 30 })).messages;
    assert(history.some(entry => entry.content === toolReply), 'Candidate message missing after rollback');
    assert.equal((await call('attachment.read', { path: attachment })).base64, png);
    const updated = await call('session.rename', { sessionId: added, title: marker + ' rollback write' });
    assert.equal(updated.session.title, marker + ' rollback write');
    assert.equal((await call('session.list')).sessions.find(row => row.id === added)?.title, updated.session.title);
    return { added, title: updated.session.title, attachmentEqual: true };
  });
} catch (error) {
  const failure = {step: checkpoint, cleanupStep: cleanupCheckpoint, type: error.name,
    ...(typeof error.code === 'string' && /^[A-Z0-9_]+$/.test(error.code) && {code: error.code})};
  console.error(JSON.stringify(failure));
  if (fs.existsSync(output) && contained(base, output)) save('failure', failure);
  process.exitCode = 1;
} finally {
  prompt?.close();
  gateway.closeAllConnections();
  if (gateway.listening) gateway.close();
  for (const root of readOnly) changeReleaseAcl(root, false);
}
