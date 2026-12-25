import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { createInterface } from 'node:readline/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

assert(process.env.ALIASAGENT_FIXTURE_ONLY === '1', 'Historical paired CLI fixture only. Not dev product acceptance.');
const repo = fileURLToPath(new URL('../..', import.meta.url));
const root = path.join(process.env.TEMP, 'aliasagent-advanced-preview-n6Bk4l', 'data');
const port = 55224;
const serial = 'emulator-5558';
const avd = 'rustmobile';
const packageName = 'com.aliasagent.mobile.acceptance';
const sessionId = 'fixture-origin-marker';
const [cliArg, reportName, mode] = process.argv.slice(2);
const unattended = mode === '--unattended';
assert(cliArg && /^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(reportName ?? ''),
  'node web/e2e/android_paired_cli_readback.mjs <packaged-aliasagent.exe> <new-report-name>');
assert((mode === undefined || unattended) && process.argv.length <= 5, 'Unexpected capture mode');
const cli = fs.realpathSync(cliArg);
const manifestPath = path.join(path.dirname(cli), 'release-manifest.json');
const config = path.join(root, 'config.json');
const adb = path.join(process.env.LOCALAPPDATA, 'Android', 'Sdk', 'platform-tools', 'adb.exe');
const output = path.join(repo, 'build', '1d-transport-discovery', reportName);
const title = 'CLI Android 1D ' + reportName;
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const samePath = (a, b) => path.normalize(a).toLowerCase() === path.normalize(b).toLowerCase();

assert(samePath(fs.realpathSync(root), root), 'The 19466 test data directory was redirected');
assert(samePath(fs.realpathSync(config), config), 'The 19466 test configuration was redirected');
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
const cliSha = sha(fs.readFileSync(cli));
assert(manifest.cli === 'aliasagent.exe' && path.basename(cli) === manifest.cli &&
  manifest.files.some(entry => entry.path === manifest.cli && entry.sha256.toLowerCase() === cliSha),
  'Packaged management CLI does not match its manifest');
assert(!fs.existsSync(output), 'Choose a new report name');

function command(exe, args, input) {
  const result = spawnSync(exe, args, { windowsHide: true, timeout: 15000, input,
    maxBuffer: 16 * 1024 * 1024 });
  assert.equal(result.status, 0, exe === cli ? 'Management CLI command failed' : 'ADB read-only call failed');
  return result.stdout;
}

function call(method, params) {
  const argumentsForCall = ['--profile', 'test', '--port', String(port), '--config', config, 'call', method];
  if (params === undefined) argumentsForCall.push('--empty');
  return JSON.parse(command(cli, argumentsForCall, params === undefined ? undefined : JSON.stringify(params)));
}

function identity() {
  const ping = call('core.ping');
  assert(ping.ok === true && ping.profile === 'test' && typeof ping.dataRoot === 'string' &&
    samePath(root, ping.dataRoot) && Number.isInteger(ping.pid) && ping.pid > 0 &&
    typeof ping.launchId === 'string' && ping.launchId.length > 0, 'Unexpected core identity');
  return { pid: ping.pid, launchId: ping.launchId };
}

function row() {
  const rows = call('session.list').sessions.filter(item => item.id === sessionId);
  assert.equal(rows.length, 1, 'Expected the existing synthetic marker in the original paired data root');
  return rows[0];
}

function adbRead(...args) {
  return command(adb, ['-H', '127.0.0.1', '-P', '5037', '-s', serial, ...args]);
}

function requireAcceptanceApp() {
  assert.equal(adbRead('emu', 'avd', 'name').toString().split('\n')[0].trim(), avd);
  const resumed = adbRead('shell', 'dumpsys', 'activity', 'activities').toString().split(/\r?\n/);
  assert(resumed.some(line => /mResumedActivity|topResumedActivity/.test(line) &&
    /\bcom\.aliasagent\.mobile\.acceptance\//.test(line)), 'Acceptance APK is not the foreground activity');
}

function capture(name) {
  requireAcceptanceApp();
  const image = adbRead('exec-out', 'screencap', '-p');
  assert.equal(image.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', 'Expected an Android PNG');
  fs.writeFileSync(path.join(output, name + '.png'), image, { flag: 'wx' });
  return sha(image);
}

async function requireRunningAdbServer() {
  await new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: '127.0.0.1', port: 5037 });
    socket.setTimeout(1500, () => socket.destroy(new Error('Expected the existing local ADB server')));
    socket.once('error', () => reject(new Error('Expected the existing local ADB server')));
    socket.once('connect', () => { socket.destroy(); resolve(); });
  });
}

await requireRunningAdbServer();
requireAcceptanceApp();
const initial = identity();
const original = row();
assert(/^(配对验收 · 电脑 A|CLI Android [A-Za-z0-9 _-]+)$/.test(original.title) && original.title !== title,
  'The known synthetic marker must have a different title');
const prompt = unattended ? null : createInterface({ input: process.stdin, output: process.stdout });
try {
  const ready = unattended ? 'READY' : await prompt.question(
    '确认 Android 会话列表可见旧标题、画面无邀请或凭据后，输入 READY 截取并用管理 CLI 改名一次：');
  if (ready.trim() !== 'READY') process.exitCode = 1;
  else {
    assert.deepEqual(identity(), initial, 'Core changed while waiting for the before capture');
    assert.equal(row().title, original.title, 'Fixture marker changed before CLI write');
    fs.mkdirSync(output);
    const beforeSha256 = capture('android-before');
    const renamed = call('session.rename', { sessionId, title });
    assert(renamed.session?.id === sessionId && renamed.session.title === title, 'Unexpected rename receipt');
    assert.equal(row().title, title, 'Same-root CLI readback did not observe the new title');
    const proof = {
      sessionId, previousTitle: original.title, title, cliSha256: cliSha, cliVersion: manifest.version,
      serial, packageName, initialWorkerPid: initial.pid, beforeSha256, afterSha256: null,
      visualReview: unattended ? 'pending' : 'confirmed-before',
    };
    if (unattended) await delay(4000);
    const after = unattended ? 'CAPTURE' : await prompt.question(
      `确认相同 Android 会话行已显示 ${title} 且画面无邀请或凭据，再输入 CAPTURE：`);
    if (after.trim() === 'CAPTURE') {
      assert.deepEqual(identity(), initial, 'Core changed before the Android readback capture');
      assert.equal(row().title, title);
      proof.afterSha256 = capture('android-after');
      if (!unattended) proof.visualReview = 'confirmed-before-and-after';
    }
    fs.writeFileSync(path.join(output, 'result.json'), JSON.stringify({ ...proof, evidenceSource: 'isolated-android-fixture', productAcceptance: false }, null, 2) + '\n', { flag: 'wx' });
    if (!proof.afterSha256) process.exitCode = 1;
  }
} finally {
  prompt?.close();
}
