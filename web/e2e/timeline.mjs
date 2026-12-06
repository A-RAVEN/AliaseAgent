// Real core, loopback gateways and an isolated test database. Build web/dist first.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';
import { findEdge, log, openTempDb, readText, Rpc, startRealCore } from './real_core.mjs';

const alpha = 'Timeline alpha';
const beta = 'Timeline beta';
const success = 'Timeline succeeded';
const outputDir = process.env.TIMELINE_SCREENSHOTS ??
  fs.mkdtempSync(path.join(os.tmpdir(), 'aliasagent-timeline-shots-'));
fs.mkdirSync(outputDir, { recursive: true });
const fixture = fileURLToPath(new URL('./timeline_codex_fixture.mjs', import.meta.url));
const group = '[data-testid="tool-group"]';
const toggle = '[data-testid="tool-group-toggle"]';
const card = '[data-testid="tool-card"]';
const partSelector = '[data-testid="assistant-message"], [data-testid="streaming-message"], ' + group;
const toolIds = { builtin: ['sse-ok', 'sse-bad'], codex: ['codex-ok', 'codex-bad'] };

function startGateway() {
  let requestIndex = 0;
  const gates = new Map(['tools', 'results', 'beta', 'done']
    .map((step) => [step, Promise.withResolvers()]));
  const wait = (step) => gates.get(step).promise;
  const server = http.createServer(async (req, res) => {
    if (req.method !== 'POST' || req.url !== '/v1/messages') {
      log('Unexpected gateway request', [req.method, req.url]);
      res.writeHead(404).end();
      return;
    }
    for await (const _chunk of req) { /* Drain the JSON request. */ }
    const index = requestIndex++;
    res.writeHead(200, { 'Content-Type': 'text/event-stream' });
    const event = (type, value = {}) =>
      res.write('event: ' + type + '\ndata: ' + JSON.stringify({ type, ...value }) + '\n\n');
    const message = {
      id: 'msg-timeline', type: 'message', role: 'assistant', content: [],
      model: 'e2e-model', stop_reason: null, stop_sequence: null,
      usage: { input_tokens: 10, output_tokens: 0 },
    };
    event('message_start', { message });
    const text = (value) => {
      event('content_block_start', { index: 0, content_block: { type: 'text', text: '' } });
      event('content_block_delta', { index: 0, delta: { type: 'text_delta', text: value } });
      event('content_block_stop', { index: 0 });
    };
    if (index === 0) {
      text(alpha);
      await wait('tools');
    }
    if (index < 2) {
      const ok = index === 0;
      if (!ok) await wait('results');
      const block = ok ? 1 : 0;
      event('content_block_start', {
        index: block, content_block: {
          type: 'tool_use', id: ok ? 'sse-ok' : 'sse-bad', name: 'read_file', input: {},
        },
      });
      event('content_block_delta', {
        index: block, delta: {
          type: 'input_json_delta', partial_json: JSON.stringify({ path: ok ? 'present.txt' : 'absent.txt' }),
        },
      });
      event('content_block_stop', { index: block });
    } else {
      await wait('beta');
      text(beta);
      await wait('done');
    }
    event('message_delta', {
      delta: { stop_reason: index < 2 ? 'tool_use' : 'end_turn', stop_sequence: null },
      usage: { output_tokens: 10 },
    });
    event('message_stop');
    res.end();
  });
  return new Promise((resolve) => server.listen(0, '127.0.0.1', () => resolve({
    url: `http://127.0.0.1:${server.address().port}`,
    release: (step) => gates.get(step).resolve(),
    close: () => {
      for (const gate of gates.values()) gate.resolve();
      server.closeAllConnections();
      return new Promise((done) => server.close(done));
    },
  })));
}

function prepare(mode, configPath) {
  const data = path.dirname(configPath);
  fs.writeFileSync(path.join(data, 'present.txt'), success);
  const config = JSON.parse(fs.readFileSync(configPath, 'utf8'));
  if (mode === 'builtin') {
    config.agent_types.general.tools = ['read_file'];
  } else {
    const command = path.join(data, 'timeline-codex.cmd');
    fs.writeFileSync(command, `@echo off\r\n"${process.execPath}" "${fixture}" "${data}" %*\r\n`);
    config.providers['e2e-provider'] = {
      kind: 'codex', command, startup_timeout_ms: 20000, shutdown_timeout_ms: 1000,
    };
    config.agent_types.general.model = 'gpt-6.2-sol';
  }
  fs.writeFileSync(configPath, JSON.stringify(config));
}

async function openChat(browser, core, title) {
  const page = await browser.newPage();
  await page.setViewport({ width: 1280, height: 900 });
  await page.goto(core.url);
  await page.waitForFunction((title) =>
    [...document.querySelectorAll('[data-testid="session-row"]')]
      .find((row) => row.textContent.includes(title)), { timeout: 20000 }, title);
  await page.$$eval('[data-testid="session-row"]', (rows, title) =>
    rows.find((row) => row.textContent.includes(title)).click(), title);
  return page;
}

async function expectView(page, stage, order, count, failed, running) {
  await page.waitForFunction((selector, group, order, count, failed, running) => {
    const groups = document.querySelectorAll(group);
    const rows = [...document.querySelectorAll(selector)].map((node) => {
      if (node.matches(group)) return 'tools';
      return node.textContent.includes('Timeline alpha') ? 'alpha' :
        node.textContent.includes('Timeline beta') ? 'beta' : null;
    }).filter(Boolean);
    return JSON.stringify(rows) === JSON.stringify(order) &&
      groups.length === Number(count > 0) &&
      (!count || (groups[0].dataset.count === String(count) &&
        groups[0].dataset.failed === String(failed) &&
        groups[0].dataset.running === String(running)));
  }, { timeout: 15000 }, partSelector, group, order, count, failed, running).catch(async (error) => {
    const actual = await page.$$eval(partSelector, (nodes) =>
      nodes.map((node) => [node.dataset.testid, node.dataset.count, node.dataset.failed, node.dataset.running, node.innerText]));
    throw new Error(`${stage}: ${JSON.stringify(actual)}`, { cause: error });
  });
  log(stage, { order, count, failed, running });
}

async function details(page, mode) {
  await page.waitForSelector(card);
  const cards = await page.$$eval(card, (nodes) => nodes.map((node) => ({
    id: node.dataset.toolId,
    status: node.querySelector('[data-testid="tool-card-status"]').textContent,
  })));
  assert.deepEqual(cards.map(({ id }) => id), toolIds[mode]);
  assert.deepEqual(cards.map(({ status }) => status), ['完成', '失败']);
  await page.$$eval('[data-testid="tool-card-toggle"]', (nodes) =>
    nodes.forEach((node) => { if (node.getAttribute('aria-expanded') !== 'true') node.click(); }));
  const results = await page.$$eval('[data-testid="tool-result-text"]', (nodes) =>
    nodes.map((node) => node.textContent));
  assert.ok(results[0]?.includes(success), JSON.stringify(results));
  assert.match(results[1] ?? '', mode === 'codex' ? /Timeline failed/ : /absent\.txt|not found|does not exist|不存在/i);
  log(`${mode} details`, { cards, results });
}

function assertParts(parts, mode) {
  const ordered = [...parts].sort((a, b) => a.order - b.order);
  assert.deepEqual(ordered.map(({ order }) => order), [0, 1, 2, 3]);
  assert.equal(new Set(ordered.map(({ id }) => id)).size, 4);
  assert.equal(new Set(ordered.map(({ turnId }) => turnId)).size, 1);
  assert.deepEqual(ordered.map(({ kind, text, toolId }) => [kind, text ?? toolId]), [
    ['text', alpha], ...toolIds[mode].map((id) => ['tool', id]), ['text', beta],
  ]);
  return ordered;
}

async function run(browser, mode) {
  const gateway = mode === 'builtin' ? await startGateway() : null;
  const tempPrefix = `aliasagent-timeline-${mode}-`;
  let core;
  let page;
  let rpc;
  try {
    core = await startRealCore({
      tempPrefix, providerBaseUrl: gateway?.url, prepareConfig: (configPath) => prepare(mode, configPath),
    });
    rpc = await Rpc.connect(core.wsUrl);
    const title = `Timeline ${mode}`;
    const { session } = await rpc.request('session.create', { title, workspace: core.configDir });
    page = await openChat(browser, core, title);
    const release = (step) => gateway ? gateway.release(step) :
      fs.writeFileSync(path.join(core.configDir, `release-${step}`), '');
    // Use the real composer so the client enters streaming as on a normal turn.
    await page.waitForSelector('[data-testid="composer"]');
    await page.type('[data-testid="composer"]', 'Exercise the timeline');
    await page.keyboard.press('Enter');
    await expectView(page, `${mode} A`, ['alpha'], 0, 0, true);
    release('tools');
    await expectView(page, `${mode} tools`, ['alpha', 'tools'], mode === 'builtin' ? 1 : 2, 0, true);
    assert.equal(await page.$eval(toggle, (node) => node.getAttribute('aria-expanded')), 'false');
    await page.click(toggle);
    await page.screenshot({ path: path.join(outputDir, `${mode}-tools.png`) });
    release('results');
    await expectView(page, `${mode} results`, ['alpha', 'tools'], 2, 1, true);
    release('beta');
    await expectView(page, `${mode} B streaming`, ['alpha', 'tools', 'beta'], 2, 1, true);
    await details(page, mode);
    await page.screenshot({ path: path.join(outputDir, `${mode}-streaming.png`) });
    release('done');
    await expectView(page, `${mode} completed`, ['alpha', 'tools', 'beta'], 2, 1, false);
    await details(page, mode);
    await page.screenshot({ path: path.join(outputDir, `${mode}-completed.png`) });

    const db = await openTempDb(core.dbPath);
    try {
      const rows = db.prepare('SELECT * FROM messages WHERE session_id = ? ORDER BY seq').all(session.id);
      const assistants = rows.filter(({ role }) => role === 'assistant');
      const text = assistants.map(({ content }) => content).join('');
      assert.equal(text, mode === 'codex' ? beta : alpha + beta);
      const parts = assertParts(assistants.flatMap(({ display_parts }) => JSON.parse(display_parts ?? '[]')), mode);
      const live = rpc.events.filter(({ sessionId }) => sessionId === session.id);
      const streamed = new Map(live.flatMap(({ data }) => {
        const part = data?.displayPart;
        return part ? [[part.id, part]] : [];
      }));
      assert.deepEqual(assertParts(streamed.values(), mode), parts);
      const terminalTools = JSON.parse(assistants.at(-1).tool_calls);
      assert.equal(terminalTools.length, 2);
      assert.deepEqual(Object.fromEntries(terminalTools.map(({ id, status }) => [id, status])), {
        [toolIds[mode][0]]: 'done', [toolIds[mode][1]]: 'error',
      });
      log(`${mode} matching WS and SQLite display parts`, parts);
    } finally {
      db.close();
    }

    await page.close();
    rpc.close();
    const restartRoot = core.tempRoot;
    await core.stop({ keepData: true });
    core = await startRealCore({ tempPrefix, restartRoot });
    page = await openChat(browser, core, title);
    await expectView(page, `${mode} restarted`, ['alpha', 'tools', 'beta'], 2, 1, false);
    assert.equal(await page.$eval(toggle, (node) => node.getAttribute('aria-expanded')), 'false');
    await page.screenshot({ path: path.join(outputDir, `${mode}-restarted-collapsed.png`) });
    await page.click(toggle);
    await details(page, mode);
    await page.screenshot({ path: path.join(outputDir, `${mode}-restarted.png`) });
  } catch (error) {
    if (core) log(`${mode} core log`, readText(core.logPath).slice(-6000));
    if (page && !page.isClosed()) await page.screenshot({ path: path.join(outputDir, `${mode}-failure.png`) });
    throw error;
  } finally {
    rpc?.close();
    if (page && !page.isClosed()) await page.close();
    await core?.stop();
    await gateway?.close();
  }
}

const browser = await puppeteer.launch({ executablePath: findEdge(), headless: true });
try {
  for (const mode of process.argv.slice(2).length ? process.argv.slice(2) : Object.keys(toolIds)) {
    try {
      assert.ok(Object.hasOwn(toolIds, mode), `Unknown provider ${mode}`);
      await run(browser, mode);
    } catch (error) {
      console.error(error);
      process.exitCode = 1;
    }
  }
} finally {
  await browser.close();
  log('Screenshots', outputDir);
}
