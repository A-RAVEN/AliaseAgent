// Two real group-member runtimes, a gated SSE gateway and a local App Server
// fixture. Run on Windows against web/dist with npm run e2e:group-activity.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';
import { findEdge, inTransaction, insertMessageRow, openTempDb, Rpc, startRealCore } from './real_core.mjs';

const tempPrefix = 'group-activity-e2e-';
const fixture = fileURLToPath(new URL('./group_activity_codex.mjs', import.meta.url));
const testId = id => '[data-testid="' + id + '"]';
const summary = testId('group-member-activity');
const timeline = testId('group-timeline');
const ready = Promise.withResolvers();
let ownerCalls = 0;
let workerCalls = 0;
let gatewayError;

function toolResponse(res, { id, name, input }) {
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  const event = data => res.write('data: ' + JSON.stringify(data) + '\n\n');
  event({ type: 'message_start', message: { id: 'msg-' + id, type: 'message', role: 'assistant', content: [], model: 'fixture', usage: { input_tokens: 10, output_tokens: 0 } } });
  event({ type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id, name, input: {} } });
  event({ type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: JSON.stringify(input) } });
  event({ type: 'content_block_stop', index: 0 });
  event({ type: 'message_delta', delta: { stop_reason: 'tool_use' }, usage: { output_tokens: 5 } });
  event({ type: 'message_stop' });
  res.end();
}

const gateway = http.createServer(async (req, res) => {
  try {
    let body = '';
    for await (const chunk of req) body += chunk;
    const request = JSON.parse(body);
    assert.ok(!JSON.stringify(request.messages).includes('codex-private-'), 'Codex private detail reached gateway member');
    if (request.tools.some(tool => tool.name === 'group_route')) {
      const members = ownerCalls++ === 0 ? ['Codex', '网关'] : [];
      toolResponse(res, { id: 'route-' + ownerCalls, name: 'group_route', input: { pass: true, message: '', members } });
    } else {
      await ready.promise;
      const n = ++workerCalls;
      if (n <= 2) toolResponse(res, { id: 'shared-' + n, name: 'read_file', input: { path: n === 1 ? 'gateway-private-present.txt' : 'gateway-private-absent.txt' } });
      else toolResponse(res, { id: 'react-' + n, name: 'group_react', input: { pass: n > 3, message: n === 3 ? 'Gateway public result' : '' } });
    }
  } catch (error) {
    gatewayError = error;
    res.writeHead(500).end();
  }
});

function prepare(configPath) {
  const dir = path.dirname(configPath);
  const config = JSON.parse(fs.readFileSync(configPath));
  const command = path.join(dir, 'group-fixture.cmd');
  fs.writeFileSync(command, '@echo off\r\n"' + process.execPath + '" "' + fixture + '" "' + dir + '" %*\r\n');
  config.agent_types.general.tools = ['read_file'];
  config.providers.external = { kind: 'codex', command, startup_timeout_ms: 20000, shutdown_timeout_ms: 1000 };
  config.agent_types.external = { provider: 'external', model: 'gpt-6.2-sol', tools: ['read_file'] };
  fs.writeFileSync(configPath, JSON.stringify(config));
  fs.writeFileSync(path.join(dir, 'gateway-private-present.txt'), 'gateway-private-sentinel');
}

let core, browser, rpc, page, groupId;
async function openGroup() {
  page = await browser.newPage();
  await page.setViewport({ width: 1450, height: 900 });
  await page.goto(core.url);
  await page.locator('[data-session-id="' + groupId + '"]').click();
  await page.waitForSelector(timeline);
}
async function snapshot() {
  return page.$$eval(timeline + ' ' + summary + ', ' + timeline + ' [data-testid="timeline-member-message"]', nodes => nodes.map(node =>
    node.dataset.testid === 'timeline-member-message' ? node.innerText.trim().replace(/\n+/g, '\n') :
    [node.dataset.memberId, Number(node.dataset.count), Number(node.dataset.failed)]));
}
async function readingAnchor() {
  return page.$eval(timeline, el => {
    const top = el.getBoundingClientRect().top;
    const row = [...el.querySelectorAll('[data-timeline-key]')].find(e => e.getBoundingClientRect().bottom > top);
    return { key: row.dataset.timelineKey, offset: Math.round(row.getBoundingClientRect().top - top) };
  });
}
async function checkAnchor(before) {
  const current = await readingAnchor();
  assert.equal(current.key, before.key, 'visible row changed');
  assert.ok(Math.abs(current.offset - before.offset) <= 2, 'reading position shifted');
}
async function check(label, expected) {
  const deadline = Date.now() + 20000;
  let actual;
  do {
    if (gatewayError) throw gatewayError;
    actual = await snapshot();
    if (JSON.stringify(actual) === JSON.stringify(expected)) {
      console.log(label, JSON.stringify(actual));
      return;
    }
    await new Promise(resolve => setTimeout(resolve, 100));
  } while (Date.now() < deadline);
  throw new Error(label + ': ' + JSON.stringify(actual) + ' / ' + (await page.$eval(timeline, el => el.innerText)).slice(-500));
}
try {
  await new Promise(resolve => gateway.listen(0, '127.0.0.1', resolve));
  core = await startRealCore({ tempPrefix, prepareConfig: prepare, providerBaseUrl: 'http://127.0.0.1:' + gateway.address().port });
  rpc = await Rpc.connect(core.wsUrl);
  const created = (await rpc.request('group.create', { owner:{name:'主持',templateName:'general'}, title: '工具动态端到端', workspace: core.configDir, parallelEnabled: true })).group;
  groupId = created.id;
  async function add(name, templateName) {
    return (await rpc.request('group.member.add', { name, templateName, groupId })).member.id;
  }
  const owner = created.ownerMemberId;
  const codex = await add('Codex', 'external');
  const builtin = await add('网关', 'general');
  await rpc.request('group.update', { groupId, ownerMemberId: owner });
  const db = await openTempDb(core.dbPath);
  try {
    inTransaction(db, () => {
      for (let seq = 1; seq <= 36; seq++) insertMessageRow(db, { seq, id: 'history-' + seq, sessionId: groupId, role: 'user', content: 'Earlier ' + seq });
    });
  } finally { db.close(); }
  browser = await puppeteer.launch({ executablePath: findEdge(), headless: true });
  await openGroup();
  await page.locator(testId('group-input')).fill('Check both member tools');
  await page.locator(testId('group-send')).click();
  await check('Codex tools in flight', [[codex, 2, 0]]);
  assert.equal(await page.$eval(summary + ' button', e => e.getAttribute('aria-expanded')), 'false');
  await page.setViewport({ width: 720, height: 760 });
  const toggle = summary + ' button';
  await page.focus(toggle);
  await page.keyboard.press('Space');
  await page.waitForSelector(testId('group-member-activity-call'), { visible: true });
  assert.equal(await page.$eval(toggle, e => e.getAttribute('aria-expanded')), 'true');
  assert.ok(await page.$eval(toggle, e => {
    const { left, right } = e.getBoundingClientRect();
    return left >= 0 && right <= window.innerWidth && e.innerText.includes('Codex');
  }), 'member/status summary must be readable at narrow width');
  await page.focus(testId('group-load-earlier'));
  await page.$eval(timeline, el => { el.scrollTop = 185; });
  const beforePaging = await readingAnchor();
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.querySelector('[data-testid="group-timeline"]').innerText.includes('Earlier 1\n'));
  await checkAnchor(beforePaging);
  assert.equal(await page.$eval(summary + ' button', e => e.getAttribute('aria-expanded')), 'true');
  await page.locator(testId('group-tab-members')).click();
  await page.locator(testId('member-select-' + codex)).click();
  const memberTools = testId('member-private-rows');
  const privateCallIds = () => page.$$eval(memberTools + ' ' + testId('tool-card'), nodes => nodes.map(node => node.dataset.toolId));
  await page.locator(memberTools + ' ' + testId('tool-group-toggle')).click();
  assert.deepEqual(await privateCallIds(), ['shared-1', 'shared-2']);
  await page.locator(memberTools + ' ' + testId('tool-card-toggle')).click();
  assert.match(await page.$eval(memberTools + ' ' + testId('tool-card-details'), e => e.innerText), /codex-private-command-/);
  await page.locator(testId('group-tab-chat')).click();
  await checkAnchor(beforePaging);
  ready.resolve();
  const before = [[codex, 2, 0], [builtin, 2, 1], '网关\nGateway public result'];
  await check('Gateway replies while Codex is busy', before);
  await checkAnchor(beforePaging);
  await page.reload();
  await page.locator('[data-session-id="' + groupId + '"]').click();
  await check('Reconnect mid-turn', before);
  fs.writeFileSync(path.join(core.configDir, 'finish-codex-tools'), '');
  const after = [[codex, 2, 1], [builtin, 2, 1], before[2], [codex, 1, 0], 'Codex\nCodex public result'];
  await check('Late results and new tool after public reply', after);
  assert.doesNotMatch(await page.$eval(timeline, el => el.innerHTML), /codex-private-|gateway-private-/);
  for (const memberId of [codex, builtin]) {
    const row = summary + '[data-member-id="' + memberId + '"]';
    await page.locator(row + ' button').click();
    const labels = await page.$eval(row, el => el.innerText);
    assert.match(labels, /read_file/);
  }
  assert.doesNotMatch(await page.$eval(timeline, el => el.innerHTML), /codex-private-|gateway-private-/);
  await page.waitForFunction(() => !document.querySelector('[data-testid="reaction-active"]'));
  await page.close();
  rpc.close();
  rpc = null;
  const restartRoot = core.tempRoot;
  await core.stop({ keepData: true });
  core = await startRealCore({ tempPrefix, restartRoot });
  await openGroup();
  await check('Core restart', after);
  await page.locator(testId('group-tab-members')).click();
  await page.locator(testId('member-select-' + codex)).click();
  const privateRows = await page.$$eval(memberTools + ' ' + testId('member-private-row'), nodes =>
    nodes.map(node => node.querySelector('[data-testid="thinking-card"]') ? 'thinking' : Number(node.dataset.toolCount)));
  assert.deepEqual(privateRows.slice(0, 3), [2, 'thinking', 1], 'starts and private reasoning keep their original positions');
  await page.locator(memberTools + ' ' + testId('tool-group-toggle')).click();
  assert.deepEqual(await privateCallIds(), ['shared-1', 'shared-2']);
  await page.locator(memberTools + ' ' + testId('tool-card-toggle')).click();
  const savedDetails = await page.$eval(memberTools + ' ' + testId('tool-card-details'), e => e.innerText);
  assert.match(savedDetails, /codex-private-output-shared-1/);
  assert.doesNotMatch(savedDetails, /gateway-private-/);
} catch (error) {
  if (rpc && groupId) {
    const state = await rpc.request('group.chain', { groupId }).catch(() => null);
    console.error('Group state:', state?.status, state?.steps, 'gateway calls:', ownerCalls, workerCalls);
    console.error('Observed events:', [...new Set(rpc.events.map(event => event.type))]);
  }
  throw error;
} finally {
  ready.resolve();
  if (core && fs.existsSync(core.configDir)) fs.writeFileSync(path.join(core.configDir, 'finish-codex-tools'), '');
  rpc?.close();
  await browser?.close();
  await core?.stop();
  gateway.closeAllConnections();
  gateway.close();
}
