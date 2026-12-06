// 单聊 / 群聊操作的真实页面 e2e（change `improve-chat-tool-experience` 4.1~4.3）。
//
// 假核心（HTTP 静态 + /ws JSON-RPC）驱动 `web/dist` 里的真实 App：单聊停止 /
// 停止中、模板缺工具的草稿恢复、群 Enter/Shift+Enter/输入法、空群添加引导、
// 成员私有工具详情与公开区隐私。断言以页面交互 + RPC payload + 假核心原始消息为准。
//
// 用法（先构建真实应用）：
//   cd web
//   npm run build
//   node e2e/chat_ops.mjs
// EDGE_PATH 可覆盖浏览器路径；CHAT_OPS_KEEP=1 时测完保持服务。
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';
import { WebSocketServer } from 'ws';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');
const DIST = path.join(ROOT, 'dist');

const results = [];
let failureCount = 0;

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function obs(label, value) {
  console.log(`  [量] ${label} = ${typeof value === 'string' ? value : JSON.stringify(value)}`);
}

async function waitFor(check, message, timeoutMs = 8000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  throw new Error(`等待超时：${message}`);
}

/**
 * 真实 IME 合成分词 + Enter：走 CDP 的 `Input.imeSetComposition`，让浏览器自己
 * 产生 compositionstart / keydown(isComposing) 信号；不再用页面里手工构造的
 * `new KeyboardEvent({ isComposing: true })` 冒充输入法。
 *
 * 返回浏览器实际产生的 composition 事件与 Enter keydown 读数；调用方负责断言
 * `isComposing`（或浏览器合成态的 keyCode 229）并确认没有发送。
 */
async function probeRealImeEnter(page) {
  const cdp = await page.createCDPSession();
  try {
    await page.click('[data-testid="group-input"]');
    await page.evaluate(() => {
      const input = document.querySelector('[data-testid="group-input"]');
      window.__imeProbe = { compositions: [], keydowns: [] };
      input.addEventListener('compositionstart', () => {
        window.__imeProbe.compositions.push('start');
      });
      input.addEventListener('compositionend', () => {
        window.__imeProbe.compositions.push('end');
      });
      input.addEventListener('keydown', (event) => {
        // 合成态 Enter 在 Chrome/Windows 上可能是 key=Enter，也可能是 key=Process；
        // 两种都记录下来，由浏览器给出的 isComposing / keyCode 判定真实合成态。
        window.__imeProbe.keydowns.push({
          key: event.key,
          isComposing: event.isComposing,
          keyCode: event.keyCode,
        });
      });
    });

    await cdp.send('Input.imeSetComposition', {
      text: '中文',
      selectionStart: 2,
      selectionEnd: 2,
    });
    await page.waitForFunction(
      () => window.__imeProbe?.compositions?.includes('start') === true,
      { timeout: 5000 },
    );
    await new Promise((resolve) => setTimeout(resolve, 120));

    // 物理 Enter 走 Puppeteer 的 CDP 键盘事件；合成态下浏览器自己给 keydown
    // 打 isComposing / keyCode 229，不是页面脚本伪造属性。
    await page.keyboard.press('Enter');
    await page.waitForFunction(
      () => (window.__imeProbe?.keydowns?.length ?? 0) > 0,
      { timeout: 5000 },
    );
    const probe = await page.evaluate(() => window.__imeProbe);

    // 空文本 = 取消合成；再用真实键盘清掉可能已上屏的候选字，避免污染后面的用例。
    await cdp.send('Input.imeSetComposition', {
      text: '',
      selectionStart: 0,
      selectionEnd: 0,
    });
    await page.click('[data-testid="group-input"]');
    await page.keyboard.down('Control');
    await page.keyboard.press('KeyA');
    await page.keyboard.up('Control');
    await page.keyboard.press('Backspace');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="group-input"]')?.value === '',
      { timeout: 5000 },
    );
    return probe;
  } finally {
    await cdp.detach();
  }
}

const pageErrors = new WeakMap();
const openedPages = [];

function errorsOf(page) {
  return pageErrors.get(page) ?? [];
}

function assertNoPageErrors(pages) {
  const problems = [];
  for (const page of pages) problems.push(...errorsOf(page));
  assert(problems.length === 0, `本用例出现未捕获的页面异常：${problems.join(' | ')}`);
}

async function run(name, fn) {
  const started = Date.now();
  const mark = openedPages.length;
  try {
    await fn();
    assertNoPageErrors(openedPages.slice(mark));
    results.push({ name, ok: true, ms: Date.now() - started });
    console.log(`[PASS] ${name}（${Date.now() - started}ms）`);
  } catch (error) {
    failureCount += 1;
    results.push({ name, ok: false, error: String(error?.message ?? error) });
    console.log(`[FAIL] ${name}：${error?.message ?? error}`);
  }
}

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.woff2': 'font/woff2',
  '.map': 'application/json; charset=utf-8',
};

function findEdge() {
  const candidates = [
    process.env.EDGE_PATH,
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  return null;
}

// ---------------------------------------------------------------------------
// 假核心数据
// ---------------------------------------------------------------------------

const sessions = [];
const groups = new Map();
const singleMessages = new Map();
const rpcLog = [];
let finishSessionCreate;
const responseLog = [];
let sockets = [];
let nextId = 1;

function sessionOf(id, title, agentType, kind = 'single') {
  return {
    id,
    title,
    agentType,
    parentSessionId: null,
    createdAt: Date.now(),
    updatedAt: Date.now(),
    kind,
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: true,
    workspace: null,
    ownerMemberId: null,
  };
}

function newSingle(id, title, agentType) {
  const session = sessionOf(id, title, agentType);
  sessions.push(session);
  singleMessages.set(id, []);
  return session;
}

function newGroup(id, title) {
  const session = sessionOf(id, title, 'general', 'group');
  sessions.push(session);
  const group = {
    session,
    members: [],
    messages: [],
    seq: 0,
    chain: {
      status: 'idle',
      triggerSeq: null,
      rounds: 0,
      stopReason: null,
      error: null,
      runningMemberIds: [],
      steps: [],
    },
  };
  groups.set(id, group);
  return group;
}

function addGroupMember(group, id, name) {
  group.members.push({
    id,
    name,
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: {
      tools: ['read_file', 'group_react'],
      model: 'fake-model',
      maxContextTokens: 200_000,
    },
  });
}

function pushMessage(group, { role, content, author = null, visibility = 'public', toolCalls = null, attachments = [] }) {
  group.seq += 1;
  const message = {
    id: `m-${group.session.id}-${group.seq}`,
    seq: group.seq,
    sessionId: group.session.id,
    role,
    content,
    toolCalls,
    thinking: null,
    tokenCount: null,
    outputTokenCount: null,
    createdAt: Date.now(),
    attachments,
    author,
    visibility,
  };
  group.messages.push(message);
  return message;
}

const singleNormal = newSingle('s-single', '单聊-正常', 'general');
const singleBroken = newSingle('s-broken', '单聊-缺工具', 'broken');
const emptyGroup = newGroup('g-empty', '空群');
const mixedGroup = newGroup('g-mixed', '混合群');
addGroupMember(mixedGroup, 'mem-a', '甲');
addGroupMember(mixedGroup, 'mem-b', '乙');
pushMessage(mixedGroup, { role: 'user', content: '你们各自核对一下，然后交卷' });
pushMessage(mixedGroup, {
  role: 'assistant',
  content: '',
  author: 'mem-a',
  visibility: 'private-to-author',
  toolCalls: [
    {
      type: 'tool_use',
      id: 'tool-read-a',
      name: 'read_file',
      input: { path: 'shared/a.txt' },
      status: 'done',
      result: '甲的读取结果：GREEN-271',
    },
  ],
});
pushMessage(mixedGroup, {
  role: 'assistant',
  content: '甲的公开结论：文件是 GREEN-271',
  author: 'mem-a',
});
pushMessage(mixedGroup, {
  role: 'assistant',
  content: '',
  author: 'mem-b',
  visibility: 'private-to-author',
  toolCalls: [
    {
      type: 'tool_use',
      id: 'tool-react-b',
      name: 'group_react',
      input: { message: '乙交卷：BLUE-314' },
      status: 'done',
      result: '已交卷（公开）',
    },
  ],
});
pushMessage(mixedGroup, {
  role: 'assistant',
  content: '乙的公开结论：BLUE-314',
  author: 'mem-b',
});

function describeGroup(group) {
  return {
    ...group.session,
    members: group.members.map((member) => ({ ...member })),
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
  };
}

// ---------------------------------------------------------------------------
// 单聊运行 / 停止控制
// ---------------------------------------------------------------------------

const singleState = {
  mode: 'hold', // hold = 等 /__finish_turns；complete = 自动完成
  pending: new Map(), // sessionId -> { message, socket, id, cancelled }
};

function broadcast(event) {
  const payload = JSON.stringify({ jsonrpc: '2.0', method: 'agent.event', params: event });
  for (const socket of sockets) {
    try {
      socket.send(payload);
    } catch {
      // 页面在事件中途关闭：与该事件无关，测试收尾会清理。
    }
  }
}

function reply(socket, id, result) {
  if (socket.readyState !== 1) return;
  responseLog.push({ id, result });
  socket.send(JSON.stringify({ jsonrpc: '2.0', id, result }));
}

function fail(socket, id, message) {
  if (socket.readyState !== 1) return;
  responseLog.push({ id, error: message });
  socket.send(JSON.stringify({ jsonrpc: '2.0', id, error: { code: -32603, message } }));
}

function finishSingle(sessionId, status) {
  const pending = singleState.pending.get(sessionId);
  if (!pending) return;
  singleState.pending.delete(sessionId);
  if (status === 'completed') {
    const messages = singleMessages.get(sessionId) ?? [];
    messages.push({
      id: `m-${sessionId}-${messages.length + 1}`,
      seq: messages.length + 1,
      sessionId,
      role: 'assistant',
      content: `收到：${pending.message}`,
      toolCalls: null,
      thinking: null,
      tokenCount: null,
      outputTokenCount: null,
      createdAt: Date.now(),
      attachments: [],
      author: null,
      visibility: 'public',
    });
    broadcast({
      sessionId,
      type: 'assistant.message',
      data: messages[messages.length - 1],
    });
  }
  broadcast({ sessionId, type: 'agent.streaming', data: { streaming: false } });
  reply(pending.socket, pending.id, {
    sessionId,
    status,
    finalText: status === 'completed' ? `收到：${pending.message}` : null,
    error: null,
  });
}

function pushSingleUserMessage(sessionId, text, attachments) {
  const messages = singleMessages.get(sessionId) ?? [];
  const message = {
    id: `m-${sessionId}-${messages.length + 1}`,
    seq: messages.length + 1,
    sessionId,
    role: 'user',
    content: text,
    toolCalls: null,
    thinking: null,
    tokenCount: null,
    outputTokenCount: null,
    createdAt: Date.now(),
    attachments,
    author: null,
    visibility: 'public',
  };
  messages.push(message);
  singleMessages.set(sessionId, messages);
  broadcast({ sessionId, type: 'user.message', data: message });
  return message;
}

// ---------------------------------------------------------------------------
// JSON-RPC
// ---------------------------------------------------------------------------

function handleRpc(socket, request) {
  const { id, method, params = {} } = request;
  rpcLog.push({ method, params, at: Date.now() });
  if (method === 'core.ping') {
    return reply(socket, id, { ok: true });
  }
  if (method === 'config.get') {
    return reply(socket, id, {
      missing: false,
      providers: {},
      agentTypes: {
        general: { input_modalities: ['text'] },
        broken: { input_modalities: ['text'] },
      },
      tools: ['read_file'],
      profile: { avatarPath: null, userId: null, identitySeed: 'local-user' },
    });
  }
  if (method === 'template.list') {
    return reply(socket, id, {
      templates: [
        { name: 'general', tools: ['read_file'] },
        { name: 'broken', tools: ['read_file', 'browser_click'] },
      ],
      tools: ['read_file'],
      providers: ['fake'],
      defaultTools: ['read_file'],
      thinkingEfforts: ['low', 'high'],
      allowedModalities: ['text'],
      effectiveNote: '测试夹具：模板工具与当前工具目录不同即缺工具。',
    });
  }
  if (method === 'session.list') {
    return reply(socket, id, { sessions });
  }
  if (method === 'session.create') {
    finishSessionCreate = () => fail(socket, id, '测试：新建会话失败');
    return;
  }
  if (method === 'message.query') {
    const group = groups.get(params.sessionId);
    const all = group
      ? [...group.messages].sort((a, b) => a.seq - b.seq)
      : [...(singleMessages.get(params.sessionId) ?? [])].sort((a, b) => a.seq - b.seq);
    const pageSize = Number(params.pageSize ?? 30);
    const pageOf = (start, end) => {
      const messages = all.slice(start, end);
      const firstSeq = messages.length > 0 ? messages[0].seq : null;
      const lastSeq = messages.length > 0 ? messages[messages.length - 1].seq : null;
      return {
        sessionId: params.sessionId,
        pageSize,
        messages,
        nextCursor: lastSeq !== null && all.some((m) => m.seq > lastSeq) ? lastSeq : null,
        prevCursor: firstSeq !== null && all.some((m) => m.seq < firstSeq) ? firstSeq : null,
      };
    };
    if (params.before !== undefined && params.before !== null) {
      const eligible = all.filter((message) => message.seq < params.before);
      return reply(socket, id, pageOf(Math.max(0, eligible.length - pageSize), eligible.length));
    }
    if (params.cursor !== undefined && params.cursor !== null) {
      const eligible = all.filter((message) => message.seq > params.cursor);
      return reply(socket, id, pageOf(0, Math.min(pageSize, eligible.length)));
    }
    if (params.anchor === 'head') return reply(socket, id, pageOf(0, pageSize));
    return reply(socket, id, pageOf(Math.max(0, all.length - pageSize), all.length));
  }
  if (method === 'group.list') {
    return reply(socket, id, { groups: [...groups.values()].map(describeGroup) });
  }
  if (method === 'group.view') {
    return reply(socket, id, {
      groupId: params.groupId,
      memberId: params.memberId,
      snapshot: null,
    });
  }
  if (method === 'group.chain') {
    const group = groups.get(params.groupId);
    if (!group) return fail(socket, id, `组 ${params.groupId} 不存在`);
    return reply(socket, id, {
      groupId: group.session.id,
      sessionId: group.session.id,
      ...group.chain,
    });
  }
  if (method === 'group.member.add') {
    const group = groups.get(params.groupId);
    if (!group) return fail(socket, id, `组 ${params.groupId} 不存在`);
    const memberId = `mem-${nextId++}`;
    addGroupMember(group, memberId, String(params.name ?? ''));
    return reply(socket, id, {
      groupId: group.session.id,
      member: group.members.find((member) => member.id === memberId),
    });
  }
  if (method === 'group.send') {
    const group = groups.get(params.groupId);
    if (!group) return fail(socket, id, `组 ${params.groupId} 不存在`);
    const text = String(params.text ?? '');
    const message = pushMessage(group, { role: 'user', content: text });
    broadcast({
      sessionId: group.session.id,
      groupId: group.session.id,
      type: 'user.message',
      data: message,
    });
    return reply(socket, id, {
      groupId: group.session.id,
      sessionId: group.session.id,
      status: 'started',
      triggerSeq: message.seq,
    });
  }
  if (method === 'session.switchTemplate') {
    const session = sessions.find((entry) => entry.id === params.sessionId);
    if (!session) return fail(socket, id, `会话 ${params.sessionId} 不存在`);
    session.agentType = String(params.templateName);
    return reply(socket, id, {
      sessionId: session.id,
      agentType: session.agentType,
      templateName: session.agentType,
    });
  }
  if (method === 'agent.send') {
    const session = sessions.find((entry) => entry.id === params.sessionId);
    if (!session) return fail(socket, id, `会话 ${params.sessionId} 不存在`);
    const text = String(params.text ?? '');
    const attachments = Array.isArray(params.attachments) ? params.attachments : [];
    if (session.agentType === 'broken') {
      // 与核心 `UnknownToolsException` 的真实文案同形：模板名 + 缺失工具。
      return fail(
        socket,
        id,
        'agent.send 失败：未知工具：browser_click（模板 "broken"）：不在 ToolCatalog 中。' +
          '不会静默丢弃；请修正模板的工具清单。',
      );
    }
    pushSingleUserMessage(session.id, text, attachments);
    broadcast({ sessionId: session.id, type: 'agent.streaming', data: { streaming: true } });
    singleState.pending.set(session.id, {
      message: text,
      socket,
      id,
      cancelled: false,
    });
    if (singleState.mode === 'complete') {
      setTimeout(() => finishSingle(session.id, 'completed'), 60);
    }
    return;
  }
  if (method === 'agent.cancel') {
    const pending = singleState.pending.get(params.sessionId);
    if (!pending) {
      return reply(socket, id, {
        sessionId: params.sessionId,
        cancelled: false,
        reason: '该会话没有运行中的 Agent 实例',
      });
    }
    pending.cancelled = true;
    // 只回「已请求停止」；真实终态（streaming=false + send RPC 收尾）由 /__finish_stop 放。
    return reply(socket, id, { sessionId: params.sessionId, cancelled: true });
  }
  if (method === 'attachment.upload') {
    return reply(socket, id, {
      path: `uploaded/${String(params.filename ?? 'image.png')}`,
      bytes: 0,
      mediaType: 'image/png',
    });
  }
  if (method === 'attachment.read') {
    return fail(socket, id, `附件不存在：${params.path}`);
  }
  return fail(socket, id, `fake core 未实现 ${method}`);
}

// ---------------------------------------------------------------------------
// 静态 + WS + 控制端点
// ---------------------------------------------------------------------------

function startServer() {
  const server = http.createServer((request, response) => {
    const requestPath = decodeURIComponent((request.url ?? '/').split('?')[0]);
    const query = new URL(request.url ?? '/', 'http://127.0.0.1').searchParams;
    if (requestPath === '/__set_single_mode') {
      singleState.mode = query.get('mode') ?? 'hold';
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
      response.end(JSON.stringify({ mode: singleState.mode }));
      return;
    }
    if (requestPath === '/__finish_stop') {
      for (const [sessionId, pending] of singleState.pending) {
        if (pending.cancelled) finishSingle(sessionId, 'cancelled');
      }
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
      response.end(JSON.stringify({ finished: true }));
      return;
    }
    if (requestPath === '/__finish_turns') {
      for (const sessionId of [...singleState.pending.keys()]) {
        finishSingle(sessionId, 'completed');
      }
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
      response.end(JSON.stringify({ finished: true }));
      return;
    }
    if (requestPath === '/__emit_streaming_false') {
      const sessionId = query.get('sessionId') ?? singleNormal.id;
      broadcast({ sessionId, type: 'agent.streaming', data: { streaming: false } });
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
      response.end(JSON.stringify({ sessionId, streaming: false }));
      return;
    }
    if (requestPath === '/__messages') {
      const sessionId = query.get('sessionId');
      const group = groups.get(sessionId);
      const messages = group ? group.messages : singleMessages.get(sessionId) ?? [];
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
      response.end(JSON.stringify({ sessionId, messages }));
      return;
    }
    if (requestPath === '/__close_sockets') {
      for (const socket of sockets) socket.close();
      sockets = [];
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
      response.end(JSON.stringify({ closed: true }));
      return;
    }
    const relative = requestPath === '/' ? 'index.html' : requestPath.replace(/^\/+/, '');
    const target = path.join(DIST, relative);
    if (!target.startsWith(DIST)) {
      response.writeHead(403).end('forbidden');
      return;
    }
    fs.readFile(target, (error, data) => {
      if (error) {
        response.writeHead(404).end('not found');
        return;
      }
      response.writeHead(200, {
        'Content-Type': MIME[path.extname(target)] ?? 'application/octet-stream',
        'Cache-Control': 'no-store',
      });
      response.end(data);
    });
  });
  const wss = new WebSocketServer({ server, path: '/ws' });
  wss.on('connection', (socket) => {
    sockets.push(socket);
    socket.on('message', (raw) => {
      let request;
      try {
        request = JSON.parse(raw.toString());
      } catch {
        return;
      }
      handleRpc(socket, request);
    });
    socket.on('close', () => {
      sockets = sockets.filter((entry) => entry !== socket);
    });
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      resolve({
        url: `http://127.0.0.1:${address.port}/`,
        close: () =>
          new Promise((done) => {
            for (const socket of sockets) socket.close();
            wss.close();
            server.close(done);
          }),
      });
    });
  });
}

if (!fs.existsSync(path.join(DIST, 'index.html'))) {
  console.error('缺少 web/dist/index.html：先跑 `npm run build`。');
  process.exit(2);
}
const edgePath = findEdge();
if (!edgePath) {
  console.error('找不到 msedge.exe：设置 EDGE_PATH 指向本机 Edge。');
  process.exit(2);
}

const staticServer = await startServer();
const browser = await puppeteer.launch({
  executablePath: edgePath,
  headless: true,
  args: [
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-gpu',
    '--disable-dev-shm-usage',
    '--hide-scrollbars',
    '--force-device-scale-factor=1',
  ],
});
console.log(`[单聊/群聊操作 e2e] url=${staticServer.url} edge=${edgePath} headless=true`);

async function openPage(width = 1280, height = 900) {
  const page = await browser.newPage();
  await page.setViewport({ width, height });
  const errors = [];
  pageErrors.set(page, errors);
  openedPages.push(page);
  page.on('console', (message) => {
    if (message.type() === 'error') console.log(`  [页面错误] ${message.text()}`);
  });
  page.on('pageerror', (error) => {
    errors.push(String(error?.message ?? error));
    console.log(`  [页面异常] ${error.message}`);
  });
  await page.goto(staticServer.url, { waitUntil: 'domcontentloaded', timeout: 30000 });
  return page;
}

async function clickSession(page, title) {
  await page.waitForSelector('[data-testid="session-list"]', { timeout: 15000 });
  await page.waitForFunction(
    (label) =>
      [...document.querySelectorAll('[data-testid="session-row"]')].some((row) =>
        row.textContent?.includes(label),
      ),
    { timeout: 15000 },
    title,
  );
  await page.evaluate((label) => {
    const rows = [...document.querySelectorAll('[data-testid="session-row"]')];
    rows.find((row) => row.textContent?.includes(label))?.click();
  }, title);
}

async function waitForComposer(page) {
  await page.waitForSelector('[data-testid="composer"]', { timeout: 15000 });
}

function rpcCount(method, predicate = () => true) {
  return rpcLog.filter((entry) => entry.method === method && predicate(entry)).length;
}

async function messagesOf(sessionId) {
  return fetch(
    `${staticServer.url}__messages?sessionId=${encodeURIComponent(sessionId)}`,
  ).then((response) => response.json());
}

async function setSingleMode(mode) {
  await fetch(`${staticServer.url}__set_single_mode?mode=${mode}`);
}

async function finishStop() {
  await fetch(`${staticServer.url}__finish_stop`);
}

async function finishTurns() {
  await fetch(`${staticServer.url}__finish_turns`);
}

// ---------------------------------------------------------------------------
// 用例
// ---------------------------------------------------------------------------

await run('新建会话等待期间锁定旧会话的模板和发送，失败后恢复', async () => {
  const page = await openPage();
  try {
    await clickSession(page, singleNormal.title);
    await waitForComposer(page);
    await page.type('[data-testid="composer"]', '保留这份草稿');
    const beforeSwitch = rpcCount('session.switchTemplate');
    const beforeSend = rpcCount('agent.send');

    await page.click('[data-testid="session-create"]');
    await waitFor(() => typeof finishSessionCreate === 'function', '等待收到暂缓处理的新建请求');
    const disabled = await page.evaluate(() => ({
      template: document.querySelector('[data-testid="composer-template-select"]')?.disabled,
      input: document.querySelector('[data-testid="composer"]')?.disabled,
      send: document.querySelector('[data-testid="send"]')?.disabled,
    }));
    assert(disabled.template && disabled.input && disabled.send, '新建期间必须锁定旧会话操作');
    // Puppeteer 可派发程序化 change，即使原生下拉已禁用。
    await page.select('[data-testid="composer-template-select"]', 'broken');
    await page.keyboard.press('Enter');

    finishSessionCreate();
    finishSessionCreate = undefined;
    await page.waitForFunction(() =>
      document.body.textContent?.includes('测试：新建会话失败') &&
      !document.querySelector('[data-testid="composer-template-select"]')?.disabled);
    assert(rpcCount('session.switchTemplate') === beforeSwitch, '等待期间旧会话不得切换模板');
    assert(rpcCount('agent.send') === beforeSend, '等待期间旧会话不得误发草稿');
    assert(await page.$eval('[data-testid="composer"]', (node) =>
      !node.disabled && node.value === '保留这份草稿'), '失败后旧会话应保留草稿并恢复使用');
  } finally {
    await page.close();
  }
});

await run('4.1 单聊：首轮停止 → 停止中 → 原会话续发，迟到旧空闲不重置新轮', async () => {
  const page = await openPage();
  try {
    await waitForComposer(page);
    await setSingleMode('hold');
    const before = await messagesOf(singleNormal.id);

    await page.type('[data-testid="composer"]', '第一次任务：先不要工具');
    await page.keyboard.press('Enter');
    await page.waitForSelector('[data-testid="composer-stop"]', { timeout: 15000 });
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer"]')?.value === '',
      { timeout: 15000 },
    );
    const runningState = await page.evaluate(() => ({
      stop: document.querySelector('[data-testid="composer-stop"]')?.textContent ?? '',
      send: document.querySelector('[data-testid="send"]') !== null,
    }));
    obs('首轮运行态', runningState);
    assert(runningState.stop.includes('停止'), `运行中必须有停止入口，实测「${runningState.stop}」`);
    assert(!runningState.send, '运行中发送按钮应换成停止入口');

    await page.click('[data-testid="composer-stop"]');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer-stop"]')?.textContent?.includes('停止中'),
      { timeout: 5000 },
    );
    const stoppingState = await page.evaluate(() => ({
      stop: document.querySelector('[data-testid="composer-stop"]')?.textContent ?? '',
      disabled: document.querySelector('[data-testid="composer-stop"]')?.disabled ?? null,
    }));
    obs('停止请求后', stoppingState);
    assert(stoppingState.stop.includes('停止中'), '真实终态前必须显示停止中');
    assert(stoppingState.disabled === true, '停止中按钮必须禁用（不能重复请求）');
    assert(
      (await rpcCount('agent.cancel', (entry) => entry.params?.sessionId === singleNormal.id)) === 1,
      '点击停止必须发一次 agent.cancel',
    );

    await finishStop();
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer-stop"]') === null,
      { timeout: 15000 },
    );
    await page.waitForSelector('[data-testid="cancelled-notice"]', { timeout: 5000 });
    const cancelledNotice = await page.$eval(
      '[data-testid="cancelled-notice"]',
      (element) => element.textContent ?? '',
    );
    obs('停止终态提示', cancelledNotice);
    assert(cancelledNotice.includes('已停止本轮'), '取消终态必须可见，不能只让停止按钮消失');
    const afterStop = await messagesOf(singleNormal.id);
    obs('停止后的原始消息条数', afterStop.messages.length);
    assert(afterStop.messages.length === before.messages.length + 1, '停止前已写入的用户消息必须保留');

    // 同会话续发；第二次 turn 挂住后伪造旧轮的迟到 streaming=false。
    await page.type('[data-testid="composer"]', '第二次任务：继续');
    await page.keyboard.press('Enter');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer-stop"]') !== null,
      { timeout: 15000 },
    );
    assert(
      (await page.$('[data-testid="cancelled-notice"]')) === null,
      '新一轮发送开始后旧「已取消」提示必须清掉',
    );
    await fetch(`${staticServer.url}__emit_streaming_false?sessionId=${singleNormal.id}`);
    await new Promise((resolve) => setTimeout(resolve, 150));
    const afterLateIdle = await page.evaluate(() => ({
      stop: document.querySelector('[data-testid="composer-stop"]')?.textContent ?? null,
      send: document.querySelector('[data-testid="send"]') !== null,
    }));
    obs('迟到旧空闲后', afterLateIdle);
    assert(
      afterLateIdle.stop !== null && !afterLateIdle.send,
      '旧轮的迟到 streaming=false 不得把新轮重置成空闲',
    );

    await finishTurns();
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer-stop"]') === null,
      { timeout: 15000 },
    );
    const afterSecond = await messagesOf(singleNormal.id);
    const users = afterSecond.messages.filter((message) => message.role === 'user');
    obs('原会话续发后的用户消息', users.map((message) => message.content));
    assert(users.length === 2, `同会话应恰好两条用户消息，实测 ${users.length}`);
    assert(users[1].content === '第二次任务：继续', '第二条消息必须是续发内容');
  } finally {
    await page.close();
  }
});

await run('4.1 单聊：模板缺工具首发失败不丢草稿与图片，预检/失败合并后只发一次', async () => {
  const page = await openPage();
  const tempImage = path.join(os.tmpdir(), `chat-ops-${Date.now()}.png`);
  fs.writeFileSync(
    tempImage,
    Buffer.from(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8AAAwAB/wD/2y6JAAAAAElFTkSuQmCC',
      'base64',
    ),
  );
  try {
    await clickSession(page, '单聊-缺工具');
    await waitForComposer(page);
    await page.waitForSelector('[data-testid="template-tool-warning"]', { timeout: 15000 });
    const warning = await page.$eval(
      '[data-testid="template-tool-warning"]',
      (element) => element.textContent ?? '',
    );
    obs('选模板时的缺工具提示', warning);
    assert(warning.includes('browser_click'), '选模板时就应提示缺失的 browser_click');

    await (await page.$('[data-testid="image-input"]')).uploadFile(tempImage);
    await page.waitForSelector('[data-testid="pending-image"]', { timeout: 15000 });
    await page.type('[data-testid="composer"]', '请读取 shared/a.txt');

    const sendCallsBefore = rpcCount('agent.send', (entry) => entry.params?.sessionId === singleBroken.id);
    await page.click('[data-testid="send"]');
    await page.waitForSelector('[data-testid="send-failure"]', { timeout: 15000 });
    const failed = await page.evaluate(() => ({
      text: document.querySelector('[data-testid="composer"]')?.value ?? null,
      images: document.querySelectorAll('[data-testid="pending-image"]').length,
      failure: document.querySelector('[data-testid="send-failure"]')?.textContent ?? '',
    }));
    obs('首发失败后的输入区', failed);
    assert(failed.text === '请读取 shared/a.txt', '发送被拒后必须保留原文');
    assert(failed.images === 1, `发送被拒后必须保留图片，实测 ${failed.images}`);
    assert(failed.failure.includes('broken'), '失败提示必须指明模板');
    assert(failed.failure.includes('browser_click'), '失败提示必须列出缺失工具');
    assert(sendCallsBefore === 0, '失败前不应有 agent.send（夹具从零开始）');

    // 预检与失败必须合并：同一模板/工具只出现一次，换模板/编辑模板也只有一组。
    const guidance = await page.evaluate(() => {
      const warnings = [...document.querySelectorAll('[data-testid="template-tool-warning"]')];
      const buttons = [...document.querySelectorAll('button')];
      const text = document.body.textContent ?? '';
      return {
        failures: document.querySelectorAll('[data-testid="send-failure"]').length,
        warnings: warnings.length,
        standaloneWarnings: warnings.filter(
          (node) => node.closest('[data-testid="send-failure"]') === null,
        ).length,
        switchButtons: buttons.filter((button) => button.textContent?.trim() === '换模板').length,
        editButtons: buttons.filter((button) => button.textContent?.trim() === '编辑模板').length,
        retryButtons: buttons.filter((button) => button.textContent?.trim() === '重试').length,
        browserClickCount: (text.match(/browser_click/g) ?? []).length,
      };
    });
    obs('失败后的合并引导', guidance);
    assert(guidance.failures === 1, `失败提示必须只有一块，实测 ${guidance.failures}`);
    assert(guidance.warnings === 1, `模板缺工具提示必须只有一份，实测 ${guidance.warnings}`);
    assert(
      guidance.standaloneWarnings === 0,
      '失败后不得再留一块独立的模板预检（必须合并进 send-failure）',
    );
    assert(guidance.switchButtons === 1, `「换模板」只能出现一次，实测 ${guidance.switchButtons}`);
    assert(guidance.editButtons === 1, `「编辑模板」只能出现一次，实测 ${guidance.editButtons}`);
    assert(guidance.retryButtons === 1, `「重试」只能出现一次，实测 ${guidance.retryButtons}`);
    assert(
      guidance.browserClickCount === 1,
      `同一缺失工具名不应重复堆叠，实测 browser_click 出现 ${guidance.browserClickCount} 次`,
    );

    // 转编辑：真实打开模板管理页再关闭，草稿仍在。
    await page.click('[data-testid="send-failure-edit-template"]');
    await page.waitForSelector('[data-testid="templates-page"]', { timeout: 15000 });
    obs('转编辑入口', 'templates-page 已打开');
    await page.click('[data-testid="templates-close"]');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="templates-page"]') === null,
      { timeout: 15000 },
    );
    assert(
      (await page.$eval('[data-testid="composer"]', (element) => element.value)) ===
        '请读取 shared/a.txt',
      '打开 / 关闭模板管理不得清空草稿',
    );

    // 换模板：真实 select 变化 → session.switchTemplate；失败提示与缺工具警告都消失。
    await page.select('[data-testid="composer-template-select"]', 'general');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="template-tool-warning"]') === null,
      { timeout: 15000 },
    );
    await page.waitForFunction(
      () => document.querySelector('[data-testid="send-failure"]') === null,
      { timeout: 15000 },
    );
    assert(
      (await page.$eval('[data-testid="composer"]', (element) => element.value)) ===
        '请读取 shared/a.txt',
      '换模板不得清空草稿',
    );

    await setSingleMode('complete');
    await page.click('[data-testid="send"]');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer"]')?.value === '',
      { timeout: 15000 },
    );
    await page.waitForFunction(
      () => document.querySelector('[data-testid="composer-stop"]') === null,
      { timeout: 15000 },
    );
    const sent = await messagesOf(singleBroken.id);
    const userMessages = sent.messages.filter((message) => message.role === 'user');
    obs('改正后重试的用户消息', userMessages);
    assert(userMessages.length === 1, `改正后只发送一次，实测用户消息 ${userMessages.length} 条`);
    const sendCallsAfter = rpcCount(
      'agent.send',
      (entry) => entry.params?.sessionId === singleBroken.id,
    );
    obs('agent.send 次数（含首次被拒）', sendCallsAfter);
    assert(sendCallsAfter === 2, `应为「首次被拒 + 重试一次」两次 RPC，实测 ${sendCallsAfter}`);
  } finally {
    fs.rmSync(tempImage, { force: true });
    await page.close();
  }
});

await run('4.2/4.3 空群添加入口 + 群真实 IME/Enter/Shift+Enter 只发一次', async () => {
  const page = await openPage();
  try {
    await clickSession(page, '空群');
    await page.waitForSelector('[data-testid="group-view"]', { timeout: 15000 });
    await page.waitForSelector('[data-testid="group-empty-members"]', { timeout: 15000 });
    const empty = await page.$eval(
      '[data-testid="group-empty-members"]',
      (element) => element.textContent ?? '',
    );
    obs('空群引导文案', empty);
    assert(empty.includes('添加第一位成员'), '空群必须直接引导添加第一位成员');

    await page.waitForSelector('[data-testid="empty-group-add-member"]', { timeout: 5000 });
    await page.click('[data-testid="empty-group-add-member"]');
    await page.waitForFunction(
      () => document.activeElement?.getAttribute('data-testid') === 'member-name-input',
      { timeout: 5000 },
    );
    obs('空群引导后的焦点', await page.evaluate(() => document.activeElement?.getAttribute('data-testid')));
    await page.type('[data-testid="member-name-input"]', '甲');
    await page.click('[data-testid="member-add"]');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="group-empty-members"]') === null,
      { timeout: 15000 },
    );
    const hint = await page.$eval(
      '[data-testid="timeline-empty"]',
      (element) => element.textContent ?? '',
    );
    obs('加人后的空时间线提示', hint);
    assert(hint.includes('直接发给全群') || hint.includes('点名'), '加人后必须改成可发送提示');
    await page.waitForFunction(
      () => {
        const input = document.querySelector('[data-testid="group-input"]');
        return input !== null && input.disabled === false;
      },
      { timeout: 5000 },
    );

    const sendsBefore = rpcCount('group.send');

    // 真实输入法合成（CDP Input.imeSetComposition）→ 合成态 Enter 不得发送。
    const ime = await probeRealImeEnter(page);
    obs('真实 IME 探针', ime);
    assert(
      ime.compositions.includes('start'),
      'Input.imeSetComposition 必须让浏览器产生 compositionstart',
    );
    const imeKey = ime.keydowns.at(-1);
    assert(imeKey !== undefined, '合成态 Enter 必须产生真实 keydown 事件');
    assert(
      imeKey.isComposing === true || imeKey.keyCode === 229,
      `合成态 Enter 的浏览器信号必须为 isComposing=true 或 keyCode=229，实测 ${JSON.stringify(imeKey)}`,
    );
    assert((await rpcCount('group.send')) === sendsBefore, '输入法组词确认不得发送');
    assert(
      (await page.$eval('[data-testid="group-input"]', (element) => element.value)) === '',
      'IME 探针清空后输入框必须为空，后续用例从干净草稿开始',
    );

    await page.type('[data-testid="group-input"]', '第一行');
    await page.keyboard.down('Shift');
    await page.keyboard.press('Enter');
    await page.keyboard.up('Shift');
    const afterShift = await page.evaluate(() => ({
      value: document.querySelector('[data-testid="group-input"]')?.value ?? '',
    }));
    obs('Shift+Enter 后的输入框', afterShift.value);
    assert(afterShift.value.includes('\n'), 'Shift+Enter 必须换行');
    assert((await rpcCount('group.send')) === sendsBefore, 'Shift+Enter 不得发送');

    await page.type('[data-testid="group-input"]', '第二行');
    await page.keyboard.press('Enter');
    await waitFor(
      async () => (await rpcCount('group.send')) === sendsBefore + 1,
      'Enter 应恰好发送一次',
    );
    const sent = rpcLog.filter((entry) => entry.method === 'group.send').at(-1);
    obs('群 Enter 发送的 payload', sent?.params);
    assert(
      String(sent?.params?.text ?? '').replace(/\r\n/g, '\n') === '第一行\n第二行',
      'Enter 发送内容必须包含 Shift+Enter 的换行',
    );
    await page.waitForFunction(
      () => document.querySelector('[data-testid="group-input"]')?.value === '',
      { timeout: 15000 },
    );

    // 组词结束后的独立 Enter：只发一次。
    const afterImeCount = await rpcCount('group.send');
    await page.type('[data-testid="group-input"]', '组词结束后发送');
    await page.keyboard.press('Enter');
    await waitFor(
      async () => (await rpcCount('group.send')) === afterImeCount + 1,
      '组词结束后的 Enter 只发送一次',
    );
    assert(
      (await rpcCount('group.send')) === afterImeCount + 1,
      '组词结束后的 Enter 不得重复发送',
    );
    obs('组词结束后 group.send 次数', await rpcCount('group.send'));
  } finally {
    await page.close();
  }
});

await run('4.2/4.3 混合群：成员私有工具详情可展开，公开区与其他成员不串', async () => {
  const page = await openPage();
  try {
    await clickSession(page, '混合群');
    await page.waitForSelector('[data-testid="group-view"]', { timeout: 15000 });
    await page.click('[data-testid="group-tab-members"]');
    const privateGroupToggle = '[data-testid="member-private-tools"] [data-testid="tool-group-toggle"]';
    await page.waitForSelector(privateGroupToggle, { timeout: 15000 });
    await page.click(privateGroupToggle);
    const memberACards = await page.$$eval(
      '[data-testid="member-private-tools"] [data-testid="tool-card"]',
      (nodes) => nodes.map((node) => node.textContent ?? ''),
    );
    const privateASection = await page.$eval(
      '[data-testid="member-private-section"]',
      (element) => element.textContent ?? '',
    );
    obs('甲的私有工具卡', memberACards);
    assert(memberACards.length === 1, `甲的分栏应有 1 张工具卡，实测 ${memberACards.length}`);
    assert(memberACards[0].includes('read_file'), '甲的工具卡必须显示真实工具名 read_file');
    assert(privateASection.includes('shared/a.txt'), '甲卡需有可核对的参数 path');
    assert(!privateASection.includes('group_react'), '甲的分栏不得出现乙的私有工具');

    const collapsed = await page.$eval(
      '[data-testid="member-private-tools"] [data-testid="tool-card"]',
      (element) => element.getAttribute('data-collapsed'),
    );
    await page.click('[data-testid="member-private-tools"] [data-testid="tool-card"] button');
    await page.waitForFunction(
      () =>
        document
          .querySelector('[data-testid="member-private-tools"] [data-testid="tool-card"]')
          ?.getAttribute('data-collapsed') === 'false',
      { timeout: 5000 },
    );
    const expandedText = await page.$eval(
      '[data-testid="member-private-tools"] [data-testid="tool-card"]',
      (element) => element.textContent ?? '',
    );
    obs('甲工具卡展开', { collapsed, expandedText });
    assert(expandedText.includes('shared/a.txt'), '展开后必须显示真实参数 path');
    assert(expandedText.includes('GREEN-271'), '展开后必须显示结果');

    await page.click('[data-testid="member-select-mem-b"]');
    await page.waitForSelector(`${privateGroupToggle}[aria-expanded="false"]`, { timeout: 5000 });
    await page.click(privateGroupToggle);
    const privateBSection = await page.$eval(
      '[data-testid="member-private-section"]',
      (element) => element.textContent ?? '',
    );
    const memberBCards = await page.$$eval(
      '[data-testid="member-private-tools"] [data-testid="tool-card"]',
      (nodes) => nodes.map((node) => node.textContent ?? ''),
    );
    obs('乙的私有工具卡', memberBCards);
    assert(memberBCards.length === 1, `乙的分栏应有 1 张工具卡，实测 ${memberBCards.length}`);
    assert(memberBCards[0].includes('group_react'), '乙的工具卡必须显示交卷工具 group_react');
    assert(!privateBSection.includes('read_file'), '乙的分栏不得出现甲的私有工具');

    await page.click('[data-testid="group-tab-chat"]');
    await page.waitForFunction(
      () =>
        document.querySelector('[data-testid="group-view"]')?.getAttribute('data-active-tab') ===
        'chat',
      { timeout: 5000 },
    );
    const timelineText = await page.$eval(
      '[data-testid="group-timeline"]',
      (element) => element.textContent ?? '',
    );
    obs('公开时间线文本', timelineText);
    assert(timelineText.includes('甲的公开结论'), '公开区必须保留甲的公开结论');
    assert(timelineText.includes('乙的公开结论'), '公开区必须保留乙的公开结论');
    assert(!timelineText.includes('read_file'), '公开区不得出现 read_file 私有工具');
    assert(!timelineText.includes('group_react'), '公开区不得出现 group_react 私有工具');
  } finally {
    await page.close();
  }
});

if (process.env.CHAT_OPS_KEEP !== '1') {
  await browser.close();
  await staticServer.close();
}
console.log(`\n[单聊/群聊操作 e2e] ${results.length - failureCount}/${results.length} 通过`);
console.log(JSON.stringify({ results, rpc: rpcLog.length, passed: results.length - failureCount, failed: failureCount }, null, 2));
process.exit(failureCount === 0 ? 0 : 1);
