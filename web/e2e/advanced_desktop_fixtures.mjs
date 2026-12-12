import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import tls from 'node:tls';
import path from 'node:path';
import readline from 'node:readline';
import { createFaultRelay, createSendFaults } from './paired_mobile_fault_relay.mjs';
import { sendFixtureChat } from './provider_catalog_chat.mjs';
import { insertMemberRow, insertMessageRow, insertSessionRow, inTransaction,
  openTempDb, Rpc, startRealCore } from './real_core.mjs';

const pairArg = process.argv.find(arg => arg.startsWith('--paired-fixture='));
const tlsPort = pairArg ? Number(pairArg.slice('--paired-fixture='.length)) : null;
const supplement = process.argv.includes('--desktop-supplement');
const mobileSupplement = process.argv.includes('--mobile-supplement');
const secondOrigin = process.argv.includes('--second-paired-origin');
const args = process.argv.slice(2).filter(arg => ![pairArg, '--desktop-supplement', '--mobile-supplement',
  '--second-paired-origin'].includes(arg));
assert.ok(!supplement || tlsPort === null, 'Desktop faults require an independent non-paired fixture');
assert.ok(!mobileSupplement || tlsPort !== null, 'Mobile supplement requires its own paired TLS port');
assert.ok(!secondOrigin || tlsPort !== null, 'Second origin requires its own paired TLS port');
assert.ok(tlsPort === null || Number.isInteger(tlsPort) && tlsPort >= 1025 && tlsPort <= 65535,
  'Invalid isolated TLS port');
assert.ok(args.length === 0 || args.length === 3,
  'Optional candidate arguments are Rust host, Dart VM, and worker kernel');
const [host, vm, worker] = args.map(file => fs.realpathSync.native(file));
assert.ok(tlsPort === null || host,
  'Paired mode requires the Rust host and the precompiled mobile transport fixture worker');
const fixtureOrigin = secondOrigin ? 'https://aliasagent-fixture-second.cpolar.cn' : 'https://aliasagent-fixture.cpolar.cn';
const pairedSockets = new Set();
let tlsFrontend;
let mobileOffline = false;
const coreCommand = host
  ? { executable: host, args: ['--worker', vm, `--worker-arg=${worker}`] }
  : undefined;
const model = 'qa-chat-vision';
const tempPrefix = 'aliasagent-advanced-preview-';
const single = 'fixture-long-single';
const group = 'fixture-long-group';
const missing = 'fixture-missing-image';
const browser = 'fixture-browser';
const missingBreakdown = 'fixture-missing-breakdown';
const legacyTemplate = 'qa-legacy-missing-tool';
const legacyTool = 'qa_retired_legacy_tool';
const previewSession = 'fixture-supplement-preview';
const hasSupplement = supplement || mobileSupplement;
const idleBrowser = 'fixture-browser-idle';
const members = [['fixture-history-a', '历史甲'], ['fixture-history-b', '历史乙']];
const imageId = `img_${randomUUID()}`;
const png = fs.readFileSync(new URL('../../assets/brand/alias-agent-icon-256.png', import.meta.url));
let core, providerUrl, savedImage, supplementalRelay, mobileRelay;

const gateway = http.createServer(async (request, response) => {
  if (request.method === 'GET' && request.url === '/browser-fixture') {
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end(
      '<!doctype html><title>配对传输浏览器验收</title><h1>浏览器进程中的真实本机预览</h1>' +
      '<p>QA_BROWSER_LOOPBACK · 测试页面不访问外网。</p>' +
      '<h2 id="tick"></h2><script>let tick=0;function advance(){document.getElementById("tick").textContent="QA_TICK "+(++tick)}advance();setInterval(advance,1000)</script>');
  } else if (request.method === 'POST' && request.url === '/v1/messages' &&
      request.headers['x-api-key'] === 'qa-loopback-demo') {
    try {
      await sendFixtureChat(request, response, model, { browserUrl: providerUrl + '/browser-fixture' });
    } catch {
      response.destroy();
    }
  } else {
    response.writeHead(404).end();
  }
});

async function listen(server, port = 0) {
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', resolve);
  });
}

function pairedListenerPort() {
  const file = core && path.join(core.configDir, 'mobile-fixture-port');
  if (!file || !fs.existsSync(file)) return 0;
  return Number(fs.readFileSync(file, 'utf8'));
}

async function startPairedTls() {
  const root = process.env.ALIASAGENT_ANDROID_FIXTURE_TLS;
  assert.ok(root && path.isAbsolute(root), 'Specify the authorized Android test certificate directory');
  const cert = fs.readFileSync(path.join(root, 'fixture.crt'));
  const key = fs.readFileSync(path.join(root, 'fixture.key'));
  const ca = fs.readFileSync(path.join(root, 'ca.crt'));
  tlsFrontend = tls.createServer({ cert, key }, (front) => {
    if (mobileOffline) {
      front.destroy();
      return;
    }
    // The Dart tunnel fixture writes the Rust listener port only after a bind.
    let port = 0;
    try {
      port = mobileRelay ? mobileRelay.server.address().port : pairedListenerPort();
    } catch (error) {
      if (error.code !== 'ENOENT') { front.destroy(error); return; }
    }
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      front.destroy();
      return;
    }
    const back = net.connect(port, '127.0.0.1');
    for (const [socket, peer] of [[front, back], [back, front]]) {
      pairedSockets.add(socket);
      socket.on('error', () => peer.destroy());
      socket.once('close', () => { pairedSockets.delete(socket); peer.destroy(); });
    }
    front.pipe(back).pipe(front);
  });
  await listen(tlsFrontend, tlsPort);
  return ca;
}

async function seed() {
  const workspace = path.join(core.configDir, 'workspace');
  fs.mkdirSync(workspace, { recursive: true });
  fs.copyFileSync(new URL('./fixtures/reference-dev/验收 摘要.md', import.meta.url),
    path.join(workspace, 'qa-preview-note.md'));
  fs.copyFileSync(new URL('./fixtures/reference-dev/月度 图表.html', import.meta.url),
    path.join(workspace, 'qa-preview-dashboard.html'));
  fs.writeFileSync(path.join(workspace, 'qa preview source.ts'),
    Array.from({ length: 140 }, (_, index) =>
      `export const qaItem${index + 1} = 'QA_SOURCE_LINE_${index + 1}';`).join('\n'));
  fs.writeFileSync(path.join(workspace, 'qa-preview-pending.ready'), '隔离预览故障已恢复。');
  if (hasSupplement) {
    const brokenSkill = path.join(core.configDir, 'skills', 'qa-missing-description');
    fs.mkdirSync(brokenSkill, { recursive: true });
    fs.writeFileSync(path.join(brokenSkill, 'SKILL.md'),
      '---\nname: qa-missing-description\n---\nSynthetic incomplete skill for the GUI fixture.\n');
    fs.writeFileSync(path.join(workspace, 'qa-send-attachment.png'), png);
    fs.writeFileSync(path.join(workspace, 'qa-preview-large-edit.txt'), 'QA_EDIT_BEFORE\n'.repeat(24000));
    fs.writeFileSync(path.join(workspace, 'qa-preview-edit.txt'), 'QA_EDIT_BEFORE\nQA_COUNT=1\n');
    fs.writeFileSync(path.join(workspace, 'qa-preview-damaged.html'), Buffer.from([0xff, 0x00, 0xfe]));
    if (supplement) console.log('S20 attachment ' + path.join(workspace, 'qa-send-attachment.png'));
  }
  const db = await openTempDb(core.dbPath);
  try {
    inTransaction(db, () => {
      if (hasSupplement) {
        insertSessionRow(db, { id: missingBreakdown, title: '验收用量 · 旧快照缺少拆分' });
        insertSessionRow(db, { id: previewSession, title: '验收预览 · 大差异与损坏 HTML', agentType: 'qa-preview' });
      }
      if (supplement) {
        insertSessionRow(db, { id: 'fixture-send-fault', title: '验收发送 · 确认丢失' });
        insertSessionRow(db, { id: 'fixture-supplement-links', title: '验收预览 · HTTPS 外链', agentType: 'qa-web' });
      }
      if (mobileSupplement) {
        insertSessionRow(db, { id: 'fixture-legacy-switch', title: '验收缺工具 · 换模板', agentType: legacyTemplate });
        insertSessionRow(db, { id: 'fixture-legacy-edit', title: '验收缺工具 · 编辑模板', agentType: legacyTemplate });
      }
      insertSessionRow(db, { id: single, title: '验收长单聊 · 160 条' });
      if (tlsPort !== null) {
        insertSessionRow(db, { id: 'fixture-origin-marker', title: secondOrigin ? '配对验收 · 电脑 B' : '配对验收 · 电脑 A' });
      }
      insertSessionRow(db, { id: group, title: '验收长群聊 · 甲与乙', kind: 'group', reactionsEnabled: false });
      insertSessionRow(db, { id: missing, title: '验收附件 · 实际缺失' });
      insertSessionRow(db, { id: browser, title: '验收浏览器 · 打开本机页', agentType: 'qa-browser' });
      insertSessionRow(db, { id: idleBrowser, title: '验收浏览器 · 未启动' });
      for (const [id, name] of members) insertMemberRow(db, { id, name, groupId: group });

      for (let n = 1; n <= 160; n++) {
        const user = n % 2 === 1;
        const index = String(n).padStart(3, '0');
        insertMessageRow(db, { sessionId: single, id: 'fixture-single-' + n, seq: n,
          role: user ? 'user' : 'assistant',
          content: `单聊历史 ${index} · 合成定位文字。用于验证加载更早消息和回到底部。` });
      }
      let seq = 0;
      for (let n = 1; n <= 100; n++) {
        const label = String(n).padStart(3, '0');
        insertMessageRow(db, { sessionId: group, id: 'fixture-group-user-' + n,
          seq: ++seq, role: 'user', content: `群公开输入 ${label} · 合成的群聊原文。` });
        for (const [author, name] of members) {
          insertMessageRow(db, { sessionId: group, id: `${author}-public-${n}`, seq: ++seq,
            role: 'assistant', author, content: `${name}公开交付 ${label} · 合成工作记录。` });
          insertMessageRow(db, { sessionId: group, id: `${author}-private-${n}`, seq: ++seq,
            role: 'assistant', author, visibility: 'private-to-author',
            content: `${name}私有过程 ${label} · 只允许相应成员看到的标记。` });
        }
      }
      insertMessageRow(db, { sessionId: missing, id: 'fixture-generated-image', seq: 1, role: 'assistant',
        content: `![隔离附件恢复样例](attachment:${imageId})` });
      db.prepare('UPDATE messages SET attachments=? WHERE id=?')
        .run(JSON.stringify([{ id: imageId }]), 'fixture-generated-image');
    });
  } finally {
    db.close();
  }

  // The ordinary generated-image lookup uses a UUID v5 derived from session and owner.
  const sha = createHash('sha1').update(Buffer.from('6ba7b8119dad11d180b400c04fd430c8', 'hex'))
    .update(JSON.stringify([missing, null])).digest();
  sha[6] = sha[6] & 15 | 80;
  sha[8] = sha[8] & 63 | 128;
  const folder = sha.subarray(0, 16).toString('hex')
    .replace(/^(........)(....)(....)(....)(............)$/, '$1-$2-$3-$4-$5');
  const directory = path.join(core.configDir, 'generated-images', folder);
  fs.mkdirSync(directory, { recursive: true });
  savedImage = path.join(directory, imageId);
  // Keep the exact bytes beside the intentionally absent attachment.
  fs.writeFileSync(savedImage + '.held', png, { flag: 'wx' });
}

async function verify() {
  const rpc = await Rpc.connect(core.wsUrl);
  try {
    const rows = (await rpc.request('session.list')).sessions;
    for (const id of [single, group, missing, browser, idleBrowser]) assert.ok(rows.some(row => row.id === id));
    const last = await rpc.request('message.query', { sessionId: single, pageSize: 20 });
    assert.equal(last.messages.length, 20);
    assert.ok(last.messages.at(-1).content.includes('160'));
    const history = await rpc.request('message.query', { sessionId: group, pageSize: 40 });
    // The desktop protocol returns tagged rows; the member UI projects them.
    for (const [memberId, name] of members) {
      const row = history.messages.find(message => message.author === memberId &&
        message.visibility === 'private-to-author' && message.content.includes(name + '私有过程'));
      assert.ok(row);
    }
    const route = new URL('/generated-image', core.url);
    route.search = new URLSearchParams({ sessionId: missing, attachmentId: imageId });
    assert.equal((await fetch(route)).status, 404);
    await assert.rejects(rpc.request('browser.screenshot', { sessionId: idleBrowser }), /no_session|unknown_context/);
    const catalog = await rpc.request('template.list');
    if (mobileSupplement) {
      assert.deepEqual(catalog.templates.find(row => row.name === legacyTemplate)?.tools, [legacyTool]);
      assert.ok(!catalog.tools.includes(legacyTool));
      assert.deepEqual(catalog.templates.find(row => row.name === 'qa-preview')?.tools, ['read_file', 'edit_file']);
      for (const id of [missingBreakdown, previewSession, 'fixture-legacy-switch', 'fixture-legacy-edit']) {
        assert.ok(rows.some(row => row.id === id));
      }
    }
    console.log('夹具启动检查', JSON.stringify({ historySeeded: true, privateRowsTaggedByAuthor: true,
      attachmentHttp: 404, browserNoSession: true, browserRegisteredAtReady: catalog.tools.includes('browser_navigate') }));
  } finally {
    rpc.close();
  }
}

async function readBrowserHistory(rpc) {
  const { messages } = await rpc.request('message.query', { sessionId: browser, pageSize: 20 });
  return messages.some(row => row.toolCalls?.some(call =>
    (call.name ?? call.toolName) === 'browser_navigate'));
}

function suppressBreakdown(message) {
  const p = message.params;
  if (message.method !== 'agent.event' || p?.sessionId !== missingBreakdown ||
      p.type !== 'context.snapshot' || !p.data?.breakdown) return null;
  return { ...message, params: { ...p, data: { ...p.data, breakdown: null } } };
}

function desktopRelay() {
  return createFaultRelay({
    surface: 'pc',
    upstreamPort: () => Number(new URL(core.url).port),
    ...createSendFaults(),
    transformReply: suppressBreakdown,
  });
}

async function restartBrowser() {
  const before = await Rpc.connect(core.wsUrl);
  try {
    if (!await readBrowserHistory(before)) {
      console.log('先在验收浏览器会话真实执行 browser_navigate，再重启。');
      return;
    }
  } finally {
    before.close();
  }
  const restartRoot = core.tempRoot;
  await core.stop({ keepData: true });
  assert.equal(core.child.exitCode, 0);
  core = await startRealCore({ tempPrefix, coreCommand, restartRoot });
  const after = await Rpc.connect(core.wsUrl);
  try {
    assert.ok(await readBrowserHistory(after));
    await assert.rejects(after.request('browser.screenshot', { sessionId: browser }), /no_session|unknown_context/);
  } finally {
    after.close();
  }
  console.log('同根重开入口 ' + core.url);
  console.log('旧浏览器工具卡已从历史读回；不要重新发送命令，从原卡片打开看页面。');
}

try {
  if (mobileSupplement) {
    mobileRelay = createFaultRelay({ surface: 'mobile', upstreamPort: pairedListenerPort,
      transformReply: suppressBreakdown });
    await listen(mobileRelay.server);
  }
  const ca = tlsPort === null ? null : await startPairedTls();
  await listen(gateway);
  providerUrl = 'http://127.0.0.1:' + gateway.address().port;
  core = await startRealCore({ tempPrefix, coreCommand, providerBaseUrl: providerUrl,
    prepareConfig(configPath) {
      const config = JSON.parse(fs.readFileSync(configPath));
      config.providers['e2e-provider'].api_key = 'qa-loopback-demo';
      const usual = config.agent_types.general;
      Object.assign(usual, { model, tools: [] });
      if (hasSupplement) {
        usual.input_modalities = ['text', 'image'];
        config.agent_types['qa-preview'] = { ...usual, tools: ['read_file', 'edit_file'] };
      }
      if (mobileSupplement) config.agent_types[legacyTemplate] = { ...usual, tools: [legacyTool] };
      if (supplement) {
        config.agent_types['qa-web'] = { ...usual, tools: ['web_fetch'] };
        // This inert synthetic value enables registration. The qa-web template
        // cannot call web_search; web_fetch independently fetches the given URL.
        config.search = { zhipuai: { api_key: 'qa-unusable-registration-only' } };
      }
      config.agent_types['qa-browser'] = { ...usual, tools: ['browser_navigate'] };
      fs.writeFileSync(configPath, JSON.stringify(config));
      if (ca) {
        const root = path.dirname(configPath);
        fs.writeFileSync(path.join(root, 'mobile-fixture.json'), JSON.stringify({ origin: fixtureOrigin, tlsPort }));
        fs.writeFileSync(path.join(root, 'mobile-fixture-ca.pem'), ca);
      }
    } });
  await seed();
  await verify();
  if (supplement) {
    supplementalRelay = desktopRelay();
    await listen(supplementalRelay.server);
    console.log('桌面补充验收入口 http://127.0.0.1:' + supplementalRelay.server.address().port);
  } else {
    console.log('独立桌面验收入口 ' + core.url);
  }
  if (tlsPort !== null) {
    console.log(`Android 配对夹具 ${fixtureOrigin}，授权的本机 TLS 转发端口 ${tlsPort}。`);
    console.log('输入 offline 暂停手机转发，online 恢复；桌面与模型端保持可用。');
    console.log('从本次桌面测试核心的移动访问开启并生成二维码，测试设备须用现有转发指向该端口。');
  }
  console.log('在「验收附件 · 实际缺失」观察真实 404 时，输入 restore-image 回车恢复本次合成图片。浏览器真实发送完成后可输入 restart-browser。空行关闭夹具。');
  if (hasSupplement) console.log('确认损坏 HTML 显示编码错误后，输入 restore-html 并在原预览中重试。');
  for await (const command of readline.createInterface({ input: process.stdin })) {
    if (!command.trim()) break;
    if (tlsPort !== null && ['offline', 'online'].includes(command.trim())) {
      mobileOffline = command.trim() === 'offline';
      if (mobileOffline) {
        for (const socket of pairedSockets) socket.destroy();
      }
      console.log(mobileOffline ? '已暂停手机转发。' : '已恢复手机转发。');
      continue;
    }
    if (command.trim() === 'restore-html' && hasSupplement) {
      fs.copyFileSync(new URL('./fixtures/reference-dev/月度 图表.html', import.meta.url),
        path.join(core.configDir, 'workspace', 'qa-preview-damaged.html'));
      console.log('V05 已用有效 UTF-8 HTML 恢复同一文件。');
    }
    if (command.trim() === 'restart-browser') await restartBrowser();
    if (command.trim() === 'restore-image' && !fs.existsSync(savedImage)) {
      fs.renameSync(savedImage + '.held', savedImage);
      console.log('已恢复隔离根内的实际原图；在同一消息点击重试。');
    }
  }
} finally {
  supplementalRelay?.close();
  mobileRelay?.close();
  if (core) await core.stop();
  for (const socket of pairedSockets) socket.destroy();
  tlsFrontend?.close();
  gateway.closeAllConnections();
  await new Promise(resolve => gateway.close(resolve));
}
