import assert from 'node:assert/strict';
import { spawn, spawnSync, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';
import { findEdge, readText, Rpc, waitFor, writeTempConfig } from './real_core.mjs';

if (!process.argv[2]) throw new Error('usage: node web/e2e/windows_release.mjs <release-directory>');
const source = path.resolve(process.argv[2]);
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'AliasAgent-release-smoke-'));
const program = path.join(temp, 'Portable \u6D4B\u8BD5');
const aclPath = path.join(temp, 'Portable ACL');
const cwd = path.join(temp, 'unrelated-cwd');
const home = path.join(temp, 'home');
const data = path.join(home, '.aliasagent');
const workspace = path.join(data, 'workspace');
const testParent = path.join(temp, 'shell-test-parent');
const manifest = JSON.parse(fs.readFileSync(path.join(source, 'release-manifest.json'), 'utf8'));
const sha256 = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const manifestSha256 = sha256(path.join(source, 'release-manifest.json'));
const cliSha256 = sha256(path.join(source, manifest.cli));
const verifyRelease = fileURLToPath(new URL('../../scripts/test_windows_release.ps1', import.meta.url));
const system = process.env.SystemRoot;
const powershell = path.join(system, 'System32/WindowsPowerShell/v1.0/powershell.exe');
const isolatedEnv = {
  SystemRoot: system, WINDIR: system, ComSpec: path.join(system, 'System32/cmd.exe'),
  Path: path.join(system, 'System32'), TEMP: temp, TMP: temp, USERPROFILE: home,
  APPDATA: home, LOCALAPPDATA: home, HOME: home,
};
const runPowerShell = (script) => execFileSync(powershell, [
  '-NoProfile', '-EncodedCommand',
  Buffer.from("$ProgressPreference = 'SilentlyContinue'\n" + script, 'utf16le').toString('base64'),
], { encoding: 'utf8', windowsHide: true });
const psProgram = "'" + aclPath.replaceAll("'", "''") + "'";
const setReadOnly = (enabled) => runPowerShell(`
  $ErrorActionPreference = 'Stop'
  $acl = [IO.Directory]::GetAccessControl(${psProgram})
  $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
  $rule = [Security.AccessControl.FileSystemAccessRule]::new(
    $sid, 'Write', 'ContainerInherit,ObjectInherit', 'None', 'Deny')
  $acl.${enabled ? 'AddAccessRule' : 'RemoveAccessRuleSpecific'}($rule)
  [IO.Directory]::SetAccessControl(${psProgram}, $acl)
`);
const reply = 'aliasagent-portable-controlled-reply';
const marker = 'aliasagent-portable-file-marker';
const filename = '\u4E2D\u6587\u6807\u8BB0.txt';
const tools = [
  ['write_file', { path: filename, content: marker }],
  ['read_file', { path: filename }],
  ['grep_file', { pattern: marker }],
];
let observedTools = [];
let providerError;
let providerRequestCount = 0;
const provider = http.createServer(async (request, response) => {
  try {
    providerRequestCount++;
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    assert.equal(request.url, '/v1/messages');
    const input = JSON.parse(Buffer.concat(chunks).toString());
    const toolResults = input.messages.flatMap((message) => message.content)
      .filter((block) => block.type === 'tool_result');
    observedTools = toolResults;
    const pending = tools[toolResults.length];
    response.writeHead(200, { 'Content-Type': 'text/event-stream' });
    const send = (type, fields = {}) => response.write(`data: ${JSON.stringify({type, ...fields})}\n\n`);
    send('message_start', { message: { usage: { input_tokens: 10 } } });
    const contentBlock = pending
      ? { type: 'tool_use', id: `portable-call-${toolResults.length}`, name: pending[0], input: {} }
      : { type: 'text', text: '' };
    send('content_block_start', { index: 0, content_block: contentBlock });
    const delta = pending ? { type: 'input_json_delta', partial_json: JSON.stringify(pending[1]) }
      : { type: 'text_delta', text: reply };
    send('content_block_delta', { index: 0, delta });
    send('content_block_stop', { index: 0 });
    send('message_delta', { delta: { stop_reason: pending ? 'tool_use' : 'end_turn' },
      usage: { output_tokens: 10 } });
    send('message_stop');
    response.end();
  } catch (error) {
    providerError = error;
    response.writeHead(500).end();
  }
});

let child;
let devChild;
let rpc;
let browser;
const logs = [];
const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jPuoAAAAASUVORK5CYII=';
const shellSelfTest = (directory) => {
  const result = spawnSync(path.join(directory, manifest.shell), [
    '--selftest', '--profile', 'test', '--data-root', testParent,
  ], { cwd, env: isolatedEnv, encoding: 'utf8', windowsHide: true, timeout: 60000 });
  if (result.error) throw result.error;
  return { code: result.status, output: result.stdout + result.stderr };
};
function cli(args, input, expected = 0) {
  const result = spawnSync(path.join(program, manifest.cli), args, {
    cwd, env: isolatedEnv, encoding: 'utf8', windowsHide: true, timeout: 30000,
    input: input && JSON.stringify(input),
  });
  if (result.error) throw result.error;
  assert.equal(result.status, expected, result.stderr);
  return JSON.parse(expected ? result.stderr : result.stdout);
}

function verifyAgainstAccepted(directory, expectedFile) {
  const result = spawnSync(powershell, ['-NoProfile', '-ExecutionPolicy', 'Bypass',
    '-File', verifyRelease, '-ProgramRoot', directory, '-ExpectedManifestSha256', manifestSha256,
    '-ExpectedCliSha256', cliSha256], {cwd, env: isolatedEnv, encoding: 'utf8', windowsHide: true});
  if (result.error) throw result.error;
  if (expectedFile) {
    assert.notEqual(result.status, 0);
    assert.ok((result.stderr + result.stdout).includes(expectedFile), result.stderr);
  } else {
    assert.equal(result.status, 0, result.stderr);
  }
}
const rejectWithFileChange = (directory, relativePath, replace) => {
  const file = path.join(directory, relativePath);
  const backup = path.join(temp, 'mutation-backup');
  fs.renameSync(file, backup);
  try {
    if (replace) fs.writeFileSync(file, replace(fs.readFileSync(backup)));
    const result = shellSelfTest(directory);
    assert.equal(result.code, 2, result.output);
    assert.match(result.output, /\[SELFTEST\]/);
    assert.match(result.output, new RegExp(path.basename(relativePath).replaceAll('.', '\\.')));
  } finally {
    fs.rmSync(file, { force: true });
    fs.renameSync(backup, file);
  }
};
try {
  fs.cpSync(source, aclPath, { recursive: true });
  for (const dir of [cwd, workspace, home, testParent]) fs.mkdirSync(dir, { recursive: true });
  // Windows directory read-only attributes do not prevent writes. Deny write
  // access with an inherited ACL for the current test identity instead.
  setReadOnly(true);
  fs.renameSync(aclPath, program);
  assert.throws(() => fs.writeFileSync(path.join(program, 'write-check'), 'unexpected'),
    (error) => ['EACCES', 'EPERM'].includes(error.code));
  const snapshot = () => fs.readdirSync(program, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => {
      const full = path.join(entry.parentPath, entry.name);
      return [path.relative(program, full), createHash('sha256').update(fs.readFileSync(full)).digest('hex')];
    }).sort(([a], [b]) => a.localeCompare(b));
  const before = snapshot();
  const runtimeData = /(^|[\\/])(config\.json(?:\.bak.*)?|\.env(?:\..+)?|auth\.json|credentials\.json|core\.(lock|heartbeat|vmuri)|aliasagent\.db(?:-(?:wal|shm))?|attachments|workspace|backups)([\\/]|$)/i;
  assert.deepEqual(before.map(([file]) => file).filter(file => runtimeData.test(file)), [],
    'candidate contains runtime data or local credentials');
  verifyAgainstAccepted(program);
  assert.ok(cli(['methods']).includes('group.task.get'));
  assert.equal(cli(['methods', 'group.task.get']).method, 'group.task.get');
  const shellResult = shellSelfTest(program);
  assert.equal(shellResult.code, 0, shellResult.output);

  provider.listen(0, '127.0.0.1');
  await once(provider, 'listening');
  const configPath = writeTempConfig(data, {
    providerBaseUrl: `http://127.0.0.1:${provider.address().port}`,
  });
  const config = JSON.parse(readText(configPath));
  config.agent_types.general.tools = tools.map(([name]) => name);
  fs.writeFileSync(configPath, JSON.stringify(config));

  const start = async (pass) => {
    const logPath = path.join(temp, `core-${pass}.log`);
    logs.push(logPath);
    const out = fs.openSync(logPath, 'w');
    const exe = path.join(program, manifest.runtime);
    const env = {
      ...isolatedEnv,
      ALIASAGENT_PROFILE: 'daily', ALIASAGENT_DATA_ROOT: data, ALIASAGENT_PROGRAM_ROOT: program,
    };
    try {
      child = spawn(exe, ['--enable-vm-service=0', '--no-dds', path.join(program, manifest.core),
        '--port', '0', '--web-root', path.join(program, manifest.webRoot)], {
        cwd, env, stdio: ['ignore', out, out], windowsHide: true,
      });
    } finally {
      fs.closeSync(out);
    }
    let matches;
    await waitFor(() => {
      if (child.exitCode !== null) throw new Error(`Portable core exit ${child.exitCode}`);
      const output = readText(logPath);
      matches = [output.match(/URL:\s+(http:\/\/127\.0\.0\.1:\d+)/),
        output.match(/(?:listening on|available at) (http:\/\/127\.0\.0\.1:\d+\/\S+)/)];
      return matches.every(Boolean);
    }, 'portable core and VM service');
    const [, url] = matches[0];
    const [, vm] = matches[1];
    rpc = await Rpc.connect(`${url.replace(/^http/, 'ws')}/ws`);
    await rpc.request('core.ping');
    const html = await (await fetch(url)).text();
    assert.match(html, /<div id="root">/);
    const vmInfo = (await (await fetch(new URL('getVM', vm))).json()).result;
    const isolate = vmInfo.isolates.find(({ name }) => name === 'main');
    assert.ok(isolate);
    const stack = new URL('getStack', vm);
    stack.searchParams.set('isolateId', isolate.id);
    assert.equal((await (await fetch(stack)).json()).result.type, 'Stack');
    const modules = runPowerShell(`
      [Console]::OutputEncoding = [Text.Encoding]::UTF8
      (Get-Process -Id ${child.pid}).Modules | ForEach-Object FileName
    `);
    const loaded = modules.split(/\r?\n/);
    for (const dll of ['sidecar.dll', 'libcurl.dll', 'zlib1.dll']) {
      const name = path.join(program, 'native', dll);
      assert.ok(loaded.some((module) => module.toLowerCase() === name.toLowerCase()),
        `Missing module from ${name}`);
    }
    assert.ok(loaded.some((module) => module.toLowerCase() ===
      path.join(system, 'System32/winsqlite3.dll').toLowerCase()));
    console.log(JSON.stringify({ pass, coreExecutable: exe, cwd, webRoot: path.join(program, manifest.webRoot),
      modules: loaded.filter((file) => /winsqlite3|sidecar|libcurl|zlib1|vcruntime|msvcp140/i.test(file)) }));
    return url;
  };

  const stop = async () => {
    await rpc.request('core.shutdown');
    rpc.close();
    rpc = undefined;
    await waitFor(() => child.exitCode !== null, 'clean portable core exit');
    assert.equal(child.exitCode, 0);
    child = undefined;
  };

  const url = await start(1);
  const dailyPort = new URL(url).port;
  assert.equal(cli(['--port', dailyPort, 'call', 'core.ping', '--empty']).profile, 'daily');
  assert.ok(cli(['--port', dailyPort, 'call', 'template.list', '--empty']).templates.length);
  const devLog = path.join(temp, 'dev-core.log');
  const devData = path.join(home, '.aliasagent-dev');
  fs.mkdirSync(devData, {recursive: true});
  fs.copyFileSync(configPath, path.join(devData, 'config.json'));
  const devOut = fs.openSync(devLog, 'w');
  try {
    devChild = spawn(path.join(program, manifest.runtime), [path.join(program, manifest.core),
      '--profile', 'dev', '--port', '0', '--web-root', path.join(program, manifest.webRoot)],
    { cwd, env: {...isolatedEnv, ALIASAGENT_PROGRAM_ROOT: program}, stdio: ['ignore', devOut, devOut], windowsHide: true });
  } finally { fs.closeSync(devOut); }
  let devPort;
  await waitFor(() => {
    if (devChild.exitCode !== null) throw new Error(readText(devLog));
    devPort = readText(devLog).match(/URL:\s+http:\/\/127\.0\.0\.1:(\d+)/)?.[1];
    return devPort;
  }, 'parallel dev core');
  assert.equal(cli(['--profile', 'dev', '--port', devPort, 'call', 'core.ping', '--empty']).profile, 'dev');
  cli(['--port', devPort, 'call', 'session.create'], {title: 'wrong-profile-marker'}, 3);
  const afterMismatch = cli(['--profile', 'dev', '--port', devPort, 'call', 'session.list', '--empty']);
  assert.ok(!JSON.stringify(afterMismatch).includes('wrong-profile-marker'));
  cli(['--profile', 'dev', '--port', devPort, 'call', 'core.shutdown', '--empty']);
  await waitFor(() => devChild.exitCode !== null, 'clean dev core exit');
  assert.equal(devChild.exitCode, 0);
  devChild = undefined;
  const uploaded = await rpc.request('attachment.upload', { filename: 'pixel.png', base64: png });
  assert.ok(uploaded.path.startsWith(path.join(data, 'attachments') + path.sep));
  assert.equal((await rpc.request('attachment.read', { path: uploaded.path })).base64, png);
  const { session } = await rpc.request('session.create', { title: 'Portable release smoke', workspace });
  const sessionId = session.id;
  // Edge drives the turn over its own connection. Open a separate fresh
  // connection to inspect durable state after the browser finishes.
  rpc.close();
  rpc = undefined;
  browser = await puppeteer.launch({
    executablePath: findEdge(), headless: true, userDataDir: path.join(temp, 'edge'),
    args: ['--no-first-run', '--no-default-browser-check', '--disable-background-networking'],
  });
  const page = await browser.newPage();
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('[data-testid="connection-status"]')
    ?.textContent.includes('\u5DF2\u8FDE\u63A5'));
  await page.waitForSelector('[data-testid="composer"]:not([disabled])');
  await page.click('[data-testid="composer"]');
  await page.keyboard.type('Portable release smoke prompt');
  await page.keyboard.press('Enter');
  await page.waitForFunction((expected) =>
    document.body.innerText.includes(expected) &&
    document.querySelector('[data-streaming]')?.getAttribute('data-streaming') === 'false',
    { timeout: 90000 }, reply);
  if (providerError) throw providerError;
  rpc = await Rpc.connect(`${url.replace(/^http/, 'ws')}/ws`);
  const latest = await rpc.request('message.query', { sessionId, pageSize: 40 });
  assert.ok(latest.messages.some((message) => message.content === reply), JSON.stringify(latest));
  assert.equal(observedTools.length, tools.length);
  console.log(JSON.stringify({ requestedFileTools: tools, toolResults: observedTools,
    file: path.join(workspace, filename), content: readText(path.join(workspace, filename)) }));
  assert.equal(readText(path.join(workspace, filename)), marker);
  assert.match(JSON.stringify(observedTools[1].content), new RegExp(marker));
  assert.match(JSON.stringify(observedTools[2].content), new RegExp(marker));

  await stop();
  await browser.close();
  browser = undefined;
  await start(2);
  const history = await rpc.request('message.query', { sessionId, pageSize: 40 });
  assert.ok(history.messages.some((message) => message.content === reply));
  assert.equal((await rpc.request('attachment.read', { path: uploaded.path })).base64, png);
  await stop();
  assert.deepEqual(snapshot(), before);
  fs.renameSync(program, aclPath);
  setReadOnly(false);
  rejectWithFileChange(aclPath, manifest.cli);
  rejectWithFileChange(aclPath, manifest.cli, bytes => Buffer.concat([bytes, Buffer.from('changed')]));
  const cliFile = path.join(aclPath, manifest.cli);
  const manifestFile = path.join(aclPath, 'release-manifest.json');
  const originalManifest = fs.readFileSync(manifestFile);
  const cliLength = fs.statSync(cliFile).size;
  try {
    fs.appendFileSync(cliFile, 'different executable');
    const changed = JSON.parse(originalManifest);
    changed.files.find(file => file.path === manifest.cli).sha256 = sha256(cliFile);
    fs.writeFileSync(manifestFile, JSON.stringify(changed));
    verifyAgainstAccepted(aclPath, 'accepted candidate');
  } finally {
    fs.truncateSync(cliFile, cliLength);
    fs.writeFileSync(manifestFile, originalManifest);
  }
  const pageFile = path.join(aclPath, 'web/dist/index.html');
  const pageLength = fs.statSync(pageFile).size;
  try {
    fs.appendFileSync(pageFile, 'changed page');
    verifyAgainstAccepted(aclPath, 'index.html');
  } finally { fs.truncateSync(pageFile, pageLength); }
  rejectWithFileChange(aclPath, 'native/sidecar.dll');
  rejectWithFileChange(aclPath, 'web/dist/index.html');
  rejectWithFileChange(aclPath, manifest.core, (bytes) => Buffer.concat([bytes, Buffer.from('mixed version')]));
  rejectWithFileChange(aclPath, 'release-manifest.json', (bytes) => {
    const invalid = JSON.parse(bytes);
    invalid.files[0].path = '../escape';
    return JSON.stringify(invalid);
  });
  rejectWithFileChange(aclPath, 'release-manifest.json');
  const inventorySha256 = createHash('sha256').update(JSON.stringify(before)).digest('hex');
  console.log(JSON.stringify({ programFiles: before.length, fileInventoryUnchanged: true, inventorySha256,
    stackCaptured: true, sqliteRestart: true, browserChat: true, attachment: true, fileTools: true,
    shellSelfTest: true, packagedCli: true, profileMismatchRejected: true,
    manifestRejections: 9, cliSha256, manifestSha256, ripgrep: path.join(program, 'tools/rg.exe') }));
} catch (error) {
  console.error(`Local provider requests: ${providerRequestCount}, completed file tools: ${observedTools.length}`);
  for (const logPath of logs) console.error(readText(logPath).replace(
    /(Dart VM service is listening on http:\/\/127\.0\.0\.1:\d+\/)\S+/, '$1[redacted]'));
  if (providerError) console.error(providerError);
  throw error;
} finally {
  if (devChild?.exitCode === null) {
    const exited = once(devChild, 'exit');
    devChild.kill();
    await exited.catch(() => {});
  }
  rpc?.close();
  if (child?.exitCode === null) {
    const exited = once(child, 'exit');
    child.kill();
    await exited.catch(() => {});
  }
  await browser?.close();
  provider.close();
  if (fs.existsSync(program)) fs.renameSync(program, aclPath);
  if (fs.existsSync(aclPath)) setReadOnly(false);
  fs.rmSync(temp, { recursive: true, force: true, maxRetries: 6, retryDelay: 100 });
}
