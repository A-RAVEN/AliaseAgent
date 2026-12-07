import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import puppeteer from 'puppeteer-core';
import WebSocket, { WebSocketServer } from 'ws';
import { findEdge, insertMemberRow, insertSessionRow, openTempDb, Rpc, startRealCore, waitFor } from './real_core.mjs';

const listened = server => new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const selector = id => `[data-testid="${id}"]`;
const methods = { single: 'agent.send', group: 'group.send' };
const sends = [];
const groupGate = Promise.withResolvers();
const streamGate = Promise.withResolvers();
let toolRequests = 0;
let toolReturns = 0;
const gateway = http.createServer(async (request, response) => {
  let body = '';
  for await (const chunk of request) body += chunk;
  try {
    const parsed = JSON.parse(body);
    const latest = JSON.stringify(parsed.messages.at(-1));
    const toolResult = latest.includes('"type":"tool_result"');
    if (toolResult) toolReturns++;
    const runTool = latest.includes('stream-and-tool') && !toolResult;
    const lastSend = sends.at(-1)?.params?.text;
    if (lastSend?.includes('lost-group-response')) await groupGate.promise;
    response.writeHead(200, { 'Content-Type': 'text/event-stream' });
    const event = data => response.write('data: ' + JSON.stringify(data) + '\n\n');
    event({ type: 'message_start', message: { usage: { input_tokens: 12, output_tokens: 1 } } });
    event({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
    event({ type: 'content_block_delta', index: 0, delta: {
      type: 'text_delta', text: runTool ? 'partial-stream' : `final-result-${lastSend}`,
    } });
    event({ type: 'content_block_stop', index: 0 });
    if (runTool) {
      await streamGate.promise;
      toolRequests++;
      event({ type: 'content_block_start', index: 1, content_block: {
        type: 'tool_use', id: 'fault-list-directory', name: 'list_dir', input: {},
      } });
      event({ type: 'content_block_delta', index: 1, delta: {
        type: 'input_json_delta', partial_json: '{"path":"."}',
      } });
      event({ type: 'content_block_stop', index: 1 });
    }
    event({ type: 'message_delta', delta: { stop_reason: runTool ? 'tool_use' : 'end_turn' },
      usage: { output_tokens: 9 } });
    event({ type: 'message_stop' });
    response.end();
  } catch (error) {
    console.error(error);
    response.destroy();
  }
});
await listened(gateway);

const proxy = http.createServer();
await listened(proxy);
const relay = new WebSocketServer({ server: proxy });
let core, browser, observer;
let fault = null;
let offline = false;
let latestSocket;
relay.on('connection', (downstream) => {
  if (offline) {
    downstream.terminate();
    return;
  }
  latestSocket = downstream;
  const upstream = new WebSocket(core.wsUrl);
  let lostReply;
  let activeStream;
  downstream.on('error', () => {});
  upstream.on('error', () => downstream.terminate());
  downstream.on('close', () => upstream.terminate());
  upstream.on('close', () => downstream.terminate());
  downstream.on('message', buffer => {
    const raw = buffer.toString();
    const call = JSON.parse(raw);
    if (Object.values(methods).includes(call.method)) {
      sends.push(call);
      const action = fault;
      fault = null;
      if (action === 'before-delivery') {
        downstream.terminate();
        return;
      }
      if (action === 'drop-reply') lostReply = call.id;
      if (action === 'drop-tool') activeStream = true;
    }
    if (upstream.readyState === WebSocket.OPEN) upstream.send(raw);
    else upstream.once('open', () => upstream.send(raw));
  });
  upstream.on('message', buffer => {
    const raw = buffer.toString();
    const message = JSON.parse(raw);
    if ((lostReply !== undefined && lostReply === message.id) ||
        (activeStream && message.params?.type === 'tool.result')) {
      offline = true;
      downstream.terminate();
      return;
    }
    if (downstream.readyState === WebSocket.OPEN) downstream.send(raw);
  });
});

try {
  core = await startRealCore({
    tempPrefix: 'aliasagent-mobile-send-faults-',
    providerBaseUrl: `http://127.0.0.1:${gateway.address().port}`,
    prepareConfig(configPath) {
      const config = JSON.parse(fs.readFileSync(configPath));
      config.agent_types.general.tools = ['list_dir'];
      fs.writeFileSync(configPath, JSON.stringify(config));
      return configPath;
    },
  });
  const db = await openTempDb(core.dbPath);
  try {
    insertSessionRow(db, { id: 'single', title: 'Fault test single' });
    insertSessionRow(db, { id: 'group', title: 'Fault test group', kind: 'group', reactionsEnabled: false });
    insertMemberRow(db, { id: 'member', groupId: 'group', name: 'Member' });
  } finally { db.close(); }

  observer = await Rpc.connect(core.wsUrl);
  browser = await puppeteer.launch({ executablePath: findEdge(), headless: true });
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  await page.setViewport({ width: 390, height: 800, isMobile: true, hasTouch: true });
  await page.evaluateOnNewDocument((port) => {
    const NativeWebSocket = window.WebSocket;
    window.WebSocket = class extends NativeWebSocket {
      constructor(address, protocols) {
        const url = new URL(address);
        if (url.pathname === '/ws') url.port = port;
        super(url, protocols);
      }
    };
  }, proxy.address().port);
  const openSession = async (session) => {
    if (await page.$('.phone-back')) await page.locator('.phone-back').click();
    await page.locator(`[data-session-id="${session}"]`).click();
  };
  const input = (session) => selector(session === 'single' ? 'composer' : 'group-input');
  const send = (session) => selector(session === 'single' ? 'send' : 'group-send');
  const phase = (status) => `${selector('send-progress')}[data-phase="${status}"]`;
  const receipt = (session, call) => observer.request('send.status', {
    sessionId: session, clientSendId: call.params.clientSendId,
  });
  const history = (session) => observer.request('message.query', { sessionId: session, pageSize: 50 });
  const countUser = async (session, text) =>
    (await history(session)).messages.filter(message => message.role === 'user' && message.content === text).length;
  const waitUntilAvailable = async session => page.waitForFunction(
    selector => document.querySelector(selector)?.disabled === false, {}, send(session));

  await page.goto(core.url);
  await openSession('single');
  fault = 'before-delivery';
  await page.waitForSelector(input('single'), { visible: true });
  await page.type(input('single'), 'never-arrived');
  await waitUntilAvailable('single');
  await page.click(send('single'));
  await page.waitForSelector(phase('retry'), { visible: true });
  assert.equal((await receipt('single', sends[0])).status, 'unknown');
  assert.equal(await countUser('single', 'never-arrived'), 0);
  await page.type(input('single'), 'new-draft');
  await openSession('group');
  await page.waitForSelector(input('group'), { visible: true });
  await openSession('single');
  assert.equal(await page.$eval(input('single'), node => node.value), 'new-draft');
  await page.locator(`${phase('retry')} button`).click();
  await page.waitForSelector(phase('completed'), { visible: true });
  assert.deepEqual(sends[0].params, sends[1].params);
  assert.equal(await countUser('single', 'never-arrived'), 1);
  assert.equal(await page.$eval(input('single'), node => node.value), 'new-draft');

  await openSession('group');
  await waitUntilAvailable('group');
  fault = 'drop-reply';
  await page.select(selector('speaker-select'), 'member');
  await page.type(input('group'), 'lost-group-response');
  await page.click(send('group'));
  await waitFor(() => offline, 'group reply intercepted');
  const groupSend = sends.at(-1);
  assert.equal((await receipt('group', groupSend)).status, 'accepted');
  await page.waitForSelector(phase('checking'), { visible: true });
  await page.type(input('group'), 'offline-group-draft');
  offline = false;
  await page.reload();
  await openSession('group');
  await page.waitForSelector(phase('accepted'), { visible: true });
  assert.equal(await page.$eval(input('group'), node => node.value), 'offline-group-draft');
  groupGate.resolve();
  await page.waitForSelector(phase('completed'), { visible: true });
  assert.equal(await countUser('group', groupSend.params.text), 1);
  assert.equal(sends.filter(call => call.method === methods.group).length, 1);
  assert.equal(await page.$eval(input('group'), node => node.value), 'offline-group-draft');

  await openSession('single');
  await page.waitForSelector(input('single'), { visible: true });
  await page.click(input('single'));
  await page.keyboard.down('Control');
  await page.keyboard.press('A');
  await page.keyboard.up('Control');
  await page.type(input('single'), 'stream-and-tool');
  await waitUntilAvailable('single');
  fault = 'drop-tool';
  await page.click(send('single'));
  await waitFor(() => sends.at(-1).params.text === 'stream-and-tool', 'stream send reached relay');
  const streamSend = sends.at(-1);
  await page.waitForFunction(() => document.body.innerText.includes('partial-stream'));
  const foreground = await browser.newPage();
  await foreground.bringToFront();
  streamGate.resolve();
  await waitFor(() => offline, 'stream socket disconnected');
  await waitFor(async () => (await receipt('single', streamSend)).status === 'completed', 'core completed offline');
  offline = false;
  await page.bringToFront();
  await page.waitForFunction(() => document.body.innerText.includes('final-result-stream-and-tool'));
  await page.waitForSelector(phase('completed'), { visible: true });
  const finalHistory = await history('single');
  assert.equal(finalHistory.messages.filter(message => message.role === 'user' && message.content === 'stream-and-tool').length, 1);
  const historyCalls = finalHistory.messages.flatMap(message => message.toolCalls ?? [])
    .filter(call => call.id === 'fault-list-directory' || call.toolName === 'list_dir');
  assert.equal(new Set(historyCalls.map(call => call.id)).size, 1);
  await page.locator(selector('tool-group-toggle')).click();
  assert.equal((await page.$$(selector('tool-card'))).length, 1);
  assert.notEqual(await page.$eval(selector('tool-card-status'), node => node.dataset.status), 'executing');
  assert.equal(toolRequests, 1);
  assert.equal(toolReturns, 1);
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ browserWidth: 390, originalRetryId: sends[0].params.clientSendId === sends[1].params.clientSendId,
    preDeliveryUserRows: 1, lostGroupReplyUserRows: 1, streamedUserRows: 1, toolRequests, toolReturns }));
} finally {
  offline = false;
  groupGate.resolve();
  streamGate.resolve();
  await browser?.close();
  latestSocket?.terminate();
  for (const client of relay.clients) client.terminate();
  relay.close();
  proxy.close();
  observer?.close();
  await core?.stop();
  gateway.closeAllConnections();
  gateway.close();
}
