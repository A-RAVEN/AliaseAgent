// 命令工具卡的真实渲染 e2e（2026-12-05 GUI 验收的两处问题）：
//   - 摘要的「失败」必须与卡头终态同源：run_command(exit 7) / 超时 / Codex
//     command / 应用桥 mcp:aliasagent/run_command 都不能再显示绿色「完成」；
//   - 干净 stdout/stderr 的两条 0 字节 spill 路径不得出现在正常阅读区，原文只
//     留在显式展开的「原始结果（排查用）」；
//   - 调用中的 run_command 即使正文里已有迟到的退出标记也保持「执行中」，
//     收到 tool.result 后才变成失败；
//   - 运行态只出现一处：有工具组时不再叠独立的 generic「正在生成…」。
//
// 用法（先构建 harness）：
//   cd web
//   npm run build:harness
//   node e2e/tool_command_status.mjs
// 已纳入 `npm run test:all`。
//
// 每条断言都打印实测值（TESTING.md §3.1 可观察性）。
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');
const DIST = path.join(ROOT, 'dist-test');

const results = [];
let failureCount = 0;

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function obs(label, value) {
  console.log(`  [量] ${label} = ${typeof value === 'string' ? value : JSON.stringify(value)}`);
}

async function run(name, fn) {
  const started = Date.now();
  try {
    await fn();
    results.push({ name, ok: true, ms: Date.now() - started });
    console.log(`[PASS] ${name}（${Date.now() - started}ms）`);
  } catch (error) {
    failureCount += 1;
    results.push({ name, ok: false, error: String(error && error.message ? error.message : error) });
    console.log(`[FAIL] ${name}：${error && error.message ? error.message : error}`);
  }
}

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.woff2': 'font/woff2',
  '.map': 'application/json; charset=utf-8',
};

function startStaticServer(root) {
  const server = http.createServer((request, response) => {
    const requestPath = decodeURIComponent((request.url ?? '/').split('?')[0]);
    const relative = requestPath === '/' ? 'index.html' : requestPath.replace(/^\/+/, '');
    const target = path.join(root, relative);
    if (!target.startsWith(root)) {
      response.writeHead(403).end('forbidden');
      return;
    }
    fs.readFile(target, (error, data) => {
      if (error) {
        if (relative === 'favicon.ico') {
          response.writeHead(204).end();
          return;
        }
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
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      resolve({
        server,
        url: `http://127.0.0.1:${address.port}/`,
        close: () => new Promise((done) => server.close(done)),
      });
    });
  });
}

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

if (!fs.existsSync(path.join(DIST, 'index.html'))) {
  console.error('缺少 web/dist-test/index.html：先跑 `npm run build:harness`。');
  process.exit(2);
}
const edgePath = findEdge();
if (!edgePath) {
  console.error('找不到 msedge.exe：设置 EDGE_PATH 指向本机 Edge。');
  process.exit(2);
}

const staticServer = await startStaticServer(DIST);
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
console.log(
  `[命令状态测试] harness=${staticServer.url} edge=${edgePath} headless=true viewport=1280x900`,
);

const SESSION = {
  id: 's-command-status',
  title: '命令状态用例',
  agentType: 'general',
  parentSessionId: null,
  createdAt: 1,
  updatedAt: 1,
  kind: 'single',
  overrides: null,
  reactionsEnabled: true,
  maxRounds: null,
  parallelEnabled: true,
  workspace: null,
  ownerMemberId: null,
};

const OUT_REF = String.raw`C:\Users\tester\.aliasagent\spill\s-command\000001-stdout.txt`;
const ERR_REF = String.raw`C:\Users\tester\.aliasagent\spill\s-command\000002-stderr.txt`;

/** `composeCommandResultText` 真实形状：干净 stdout/stderr + exit 7。 */
const CLEAN_EXIT_7 = [
  '(no output)',
  `[spill refs: stdout=${OUT_REF} (0 bytes, 0 omitted); stderr=${ERR_REF} (0 bytes, 0 omitted) — read any byte range back with read_spill(ref, offset, limit)]`,
  '[exit code: 7]',
].join('\n');

function tool(id, name, input, status, result, extra = {}) {
  return { id, toolName: name, input, status, result, resultPreview: result, ...extra };
}

const COMMAND_TURN = {
  sessions: [SESSION],
  messages: [
    { id: 'u-command', role: 'user', content: '跑一次退出码 7 的命令' },
    {
      id: 'a-command',
      role: 'assistant',
      content: '命令已返回，下面逐项核对。',
      sessionId: 's-command-status',
      toolCalls: [
        // 内置 Agent：工具协议 done，命令进程退出 7（真实 GUI 里曾显示绿色完成）。
        tool('t-builtin-exit', 'run_command', { command: 'exit 7' }, 'done', CLEAN_EXIT_7),
        // 内置超时。
        tool(
          't-builtin-timeout',
          'run_command',
          { command: 'Start-Sleep' },
          'done',
          'oops\n[timed out after 1500ms]',
        ),
        // Codex 应用桥：结果包在 MCP content 里，工具状态 error。
        tool(
          't-codex-bridge',
          'mcp:aliasagent/run_command',
          { command: 'exit 7' },
          'error',
          JSON.stringify({
            content: [{ type: 'text', text: CLEAN_EXIT_7 }],
            isError: false,
          }),
        ),
        // Codex 直接 command：aggregatedOutput，Codex 把非零退出标成 error。
        tool('t-codex-command', 'command', { command: 'exit 7' }, 'error', 'boom'),
        tool('t-ok', 'read_file', { path: 'note.txt' }, 'done', 'BLUE-314'),
      ],
    },
    { id: 'a-command-final', role: 'assistant', content: '四个失败、一个成功。' },
  ],
};

async function openPage(scenario) {
  const page = await browser.newPage();
  await page.setViewport({ width: 1280, height: 900 });
  await page.evaluateOnNewDocument((data) => {
    window.__HARNESS_SCENARIO__ = data;
  }, scenario);
  page.on('console', (message) => {
    if (message.type() === 'error') console.log(`  [页面错误] ${message.text()}`);
  });
  page.on('pageerror', (error) => console.log(`  [页面异常] ${error.message}`));
  await page.goto(staticServer.url, { waitUntil: 'domcontentloaded', timeout: 30000 });
  return page;
}

async function expandAll(page) {
  await page.waitForSelector('[data-testid="tool-group"]', { timeout: 15000 });
  await page.$$eval('[data-testid="tool-group-toggle"]', (nodes) =>
    nodes.forEach((node) => {
      if (node.getAttribute('aria-expanded') !== 'true') node.click();
    }),
  );
  await page.waitForSelector('[data-testid="tool-card"]', { timeout: 5000 });
  await page.$$eval('[data-testid="tool-card-toggle"]', (nodes) =>
    nodes.forEach((node) => {
      if (node.getAttribute('aria-expanded') !== 'true') node.click();
    }),
  );
  await new Promise((resolve) => setTimeout(resolve, 200));
}

await run('命令终态与摘要一致；空流路径只在显式展开的原文里', async () => {
  const page = await openPage(COMMAND_TURN);
  try {
    await page.waitForSelector('[data-testid="tool-group"]', { timeout: 15000 });
    const initial = await page.evaluate(() => {
      const group = document.querySelector('[data-testid="tool-group"]');
      return {
        count: Number(group?.dataset.count),
        failed: Number(group?.dataset.failed),
        text: group?.innerText ?? '',
      };
    });
    obs('首屏执行过程', initial);
    assert(initial.count === 5, `执行过程计数应为 5，实测 ${initial.count}`);
    assert(initial.failed === 4, `摘要失败数应为 4（exit7/超时/Codex 两路），实测 ${initial.failed}`);
    assert(initial.text.includes('5 次调用'), `入口必须露出 5 次调用，实测「${initial.text}」`);
    assert(initial.text.includes('4 次未成功'), `入口必须露出 4 次未成功，实测「${initial.text}」`);

    await expandAll(page);
    const cards = await page.$$eval('[data-testid="tool-card"]', (nodes) =>
      nodes.map((node) => ({
        id: node.dataset.toolId,
        name: node.dataset.toolName,
        status: node.querySelector('[data-testid="tool-card-status"]')?.textContent ?? '',
        commandStatus:
          node.querySelector('[data-testid="tool-card-command-status"]')?.textContent ?? '',
        result: node.querySelector('[data-testid="tool-result-text"]')?.textContent ?? '',
        rawKind:
          node.querySelector('[data-testid="tool-raw-result"]')?.dataset.rawKind ?? null,
        raw: node.querySelector('[data-testid="tool-raw-result"]')?.textContent ?? '',
        mcpRaw: node.querySelector('[data-testid="tool-mcp-raw"]')?.textContent ?? '',
        rawOpen:
          node.querySelector('[data-testid="tool-raw-result"]') instanceof HTMLDetailsElement
            ? node.querySelector('[data-testid="tool-raw-result"]').open
            : null,
      })),
    );
    const byId = new Map(cards.map((card) => [card.id, card]));
    obs('展开后的卡片终态', cards.map((card) => ({
      id: card.id,
      name: card.name,
      status: card.status,
      commandStatus: card.commandStatus,
    })));
    assert(cards.length === 5, `展开后应有 5 张工具卡，实测 ${cards.length}`);

    const builtin = byId.get('t-builtin-exit');
    assert(builtin?.status === '失败', `内置 exit7 必须显示失败而不是完成，实测「${builtin?.status}」`);
    assert(builtin?.commandStatus === '退出码 7', `内置 exit7 必须标退出码 7，实测「${builtin?.commandStatus}」`);
    assert(
      builtin?.result === '(no output)\n[exit code: 7]',
      `内置 exit7 正常阅读区应为「(no output) + 退出码」，实测「${builtin?.result}」`,
    );
    assert(!builtin?.result.includes('spill refs'), '正常阅读区不得出现 spill refs');
    assert(!builtin?.result.includes(ERR_REF), '正常阅读区不得出现空 stderr 路径');
    assert(builtin?.rawKind === 'command', '原文排查区应标 command');
    assert(builtin?.rawOpen === false, '原文排查区必须默认收起');
    assert(builtin?.raw.includes(OUT_REF), '原文排查区必须保留空 stdout 路径');
    assert(builtin?.raw.includes(ERR_REF), '原文排查区必须保留空 stderr 路径');

    const timeout = byId.get('t-builtin-timeout');
    assert(timeout?.status === '失败', `超时卡必须显示失败，实测「${timeout?.status}」`);
    assert(
      timeout?.commandStatus === '超时 1500ms',
      `超时卡必须标出毫秒数，实测「${timeout?.commandStatus}」`,
    );

    const bridge = byId.get('t-codex-bridge');
    assert(bridge?.status === '失败', `Codex 应用桥命令必须显示失败，实测「${bridge?.status}」`);
    assert(
      bridge?.commandStatus === '退出码 7',
      `Codex 应用桥必须从解包后的正文读出退出码 7，实测「${bridge?.commandStatus}」`,
    );
    assert(
      bridge?.result === '(no output)\n[exit code: 7]',
      `Codex 应用桥正常阅读区应为解包并过滤后的正文，实测「${bridge?.result}」`,
    );
    assert(!bridge?.result.includes('spill refs'), 'Codex 应用桥正常阅读区不得出现 spill refs');
    assert(bridge?.raw.includes(ERR_REF), 'Codex 应用桥原文排查区必须保留空路径');
    assert(bridge?.raw.includes('spill refs'), 'Codex 应用桥原文排查区必须是解包后的完整命令正文');
    assert(bridge?.mcpRaw.includes('"content"'), 'Codex 应用桥仍须可查 MCP 协议原文');
    assert(bridge?.mcpRaw.includes('000002-stderr.txt'), 'MCP 协议原文里必须保留完整命令结果');

    const codexCommand = byId.get('t-codex-command');
    assert(codexCommand?.status === '失败', `Codex 直接 command 非零必须显示失败，实测「${codexCommand?.status}」`);
    assert(
      codexCommand?.commandStatus === '命令失败',
      `Codex 直接 command 没有退出码标记时必须给出可归因的「命令失败」，实测「${codexCommand?.commandStatus}」`,
    );

    const ok = byId.get('t-ok');
    assert(ok?.status === '完成', `成功读文件必须仍是完成，实测「${ok?.status}」`);

    // 正常阅读区（所有工具的结果 pre）都不许出现空流路径或 spill refs。
    const normalTexts = await page.$$eval('[data-testid="tool-result-text"]', (nodes) =>
      nodes.map((node) => node.textContent ?? ''),
    );
    obs('全部正常阅读区', normalTexts);
    assert(
      normalTexts.every((text) => !text.includes('spill refs') && !text.includes(ERR_REF)),
      `正常阅读区不得出现空流路径：${JSON.stringify(normalTexts)}`,
    );

    // 显式展开原文后能看到被过滤的路径（不是丢弃）。
    const details = await page.$('[data-tool-id="t-builtin-exit"] [data-testid="tool-raw-result"]');
    assert(details !== null, '内置 exit7 必须有可展开的原文排查区');
    await details.$eval('summary', (node) => node.click());
    await new Promise((resolve) => setTimeout(resolve, 100));
    const rawOpen = await details.evaluate((node) => node.open);
    const rawText = await details.evaluate((node) => node.innerText);
    obs('展开后的原文排查区', { rawOpen, hasStdout: rawText.includes(OUT_REF), hasStderr: rawText.includes(ERR_REF) });
    assert(rawOpen === true, '点开后原文排查区必须真的展开');
    assert(rawText.includes(OUT_REF) && rawText.includes(ERR_REF), '展开后必须能看到两条空流路径');
  } finally {
    await page.close();
  }
});

await run('调用中维持运行态：迟到的退出标记不提前改判，tool.result 后才失败', async () => {
  const liveScenario = {
    sessions: [SESSION],
    messages: [{ id: 'u-live-command', role: 'user', content: '跑一个会失败的命令' }],
    isStreaming: true,
  };
  const page = await openPage(liveScenario);
  try {
    await page.waitForSelector('[data-testid="user-message"]', { timeout: 15000 });
    await page.evaluate((resultText) => {
      window.__harness.pushEvent({
        type: 'tool.call',
        data: {
          id: 't-live-command',
          toolName: 'run_command',
          input: { command: 'exit 7' },
          status: 'executing',
          result: resultText,
          resultPreview: resultText,
        },
      });
    }, CLEAN_EXIT_7);
    await page.waitForSelector('[data-testid="tool-group"]', { timeout: 5000 });
    // 组行只许有一处运行状态；有工具组时不得再出现独立的 generic「正在生成…」。
    const runningRow = await page.evaluate(() => {
      const group = document.querySelector('[data-testid="tool-group"]');
      const toggle = group?.querySelector('[data-testid="tool-group-toggle"]');
      return {
        indicator: document.querySelector('[data-testid="streaming-indicator"]') !== null,
        rowText: toggle?.innerText ?? '',
      };
    });
    obs('live 执行中的组行（收起态）', runningRow);
    assert(!runningRow.indicator, '有工具组时不得再出现独立的 generic 生成指示');
    assert(
      runningRow.rowText.includes('正在执行：run_command'),
      `组行必须报告当前动作，实测「${runningRow.rowText}」`,
    );
    assert(runningRow.rowText.includes('1 次调用'), `组行必须带调用数，实测「${runningRow.rowText}」`);
    assert(
      (runningRow.rowText.match(/执行中/g) ?? []).length === 0,
      `组行已用「正在执行：…」表达运行态，不得再叠独立的「执行中」，实测「${runningRow.rowText}」`,
    );

    // 摘要之外还要看卡头：先展开执行过程（卡片默认不渲染）。
    await page.click('[data-testid="tool-group-toggle"]');
    await page.waitForSelector('[data-testid="tool-card"]', { timeout: 5000 });
    const running = await page.evaluate(() => {
      const group = document.querySelector('[data-testid="tool-group"]');
      const card = document.querySelector('[data-testid="tool-card"]');
      return {
        failed: Number(group?.dataset.failed),
        running: group?.dataset.running,
        groupText: group?.innerText ?? '',
        status: card?.querySelector('[data-testid="tool-card-status"]')?.textContent ?? '',
        badge: card?.querySelector('[data-testid="tool-card-command-status"]')?.textContent ?? '',
      };
    });
    obs('live 执行中现场', running);
    assert(running.failed === 0, `执行中不得计入失败，实测 failed=${running.failed}`);
    assert(running.running === 'true', `整轮必须仍是运行中，实测 running=${running.running}`);
    assert(running.status === '执行中', `调用中的卡（已展开）必须显示执行中，实测「${running.status}」`);
    assert(running.badge === '', '执行中不得提前显示退出码徽标');
    assert(
      running.groupText.includes('正在执行：run_command'),
      `入口必须报告当前动作，实测「${running.groupText}」`,
    );

    // 工具已经结束、但整轮还在等答复：组行报「正在生成答复 / N 次调用」，仍无 generic 指示。
    await page.evaluate((resultText) => {
      window.__harness.pushEvent({
        type: 'tool.result',
        data: {
          id: 't-live-command',
          toolName: 'run_command',
          input: { command: 'exit 7' },
          status: 'done',
          result: resultText,
          resultPreview: resultText,
        },
      });
    }, CLEAN_EXIT_7);
    await page.waitForFunction(
      () => {
        const group = document.querySelector('[data-testid="tool-group"]');
        return group?.dataset.failed === '1' && group?.dataset.running === 'true';
      },
      { timeout: 5000 },
    );
    const waiting = await page.evaluate(() => {
      const group = document.querySelector('[data-testid="tool-group"]');
      const toggle = group?.querySelector('[data-testid="tool-group-toggle"]');
      const card = document.querySelector('[data-testid="tool-card"]');
      return {
        indicator: document.querySelector('[data-testid="streaming-indicator"]') !== null,
        rowText: toggle?.innerText ?? '',
        status: card?.querySelector('[data-testid="tool-card-status"]')?.textContent ?? '',
      };
    });
    obs('live 工具已结束、等待答复的组行', waiting);
    assert(!waiting.indicator, '等待答复时不得再叠 generic 生成指示');
    assert(
      waiting.rowText.includes('正在生成答复'),
      `工具结束后组行必须报「正在生成答复」，实测「${waiting.rowText}」`,
    );
    assert(waiting.rowText.includes('1 次调用'), `等待答复的组行必须带调用数，实测「${waiting.rowText}」`);
    assert(!waiting.rowText.includes('正在执行：'), `工具结束后不得仍报正在执行，实测「${waiting.rowText}」`);
    assert(
      (waiting.rowText.match(/执行中/g) ?? []).length === 0,
      `等待答复的组行不得出现「执行中」，实测「${waiting.rowText}」`,
    );
    assert(waiting.status === '失败', `工具结束后单卡仍须显示失败，实测「${waiting.status}」`);

    await page.evaluate(() => {
      window.__harness.setStreaming(false);
    });
    await page.waitForFunction(
      () => {
        const group = document.querySelector('[data-testid="tool-group"]');
        return group?.dataset.failed === '1' && group?.dataset.running === 'false';
      },
      { timeout: 5000 },
    );
    const terminal = await page.evaluate(() => {
      const group = document.querySelector('[data-testid="tool-group"]');
      const card = document.querySelector('[data-testid="tool-card"]');
      return {
        failed: Number(group?.dataset.failed),
        groupText: group?.innerText ?? '',
        status: card?.querySelector('[data-testid="tool-card-status"]')?.textContent ?? '',
        badge: card?.querySelector('[data-testid="tool-card-command-status"]')?.textContent ?? '',
      };
    });
    obs('live 终态现场', terminal);
    assert(terminal.failed === 1, `收到 tool.result 后必须计入 1 次失败，实测 ${terminal.failed}`);
    assert(terminal.groupText.includes('1 次未成功'), `摘要必须显示 1 次未成功，实测「${terminal.groupText}」`);
    assert(terminal.status === '失败', `终态卡必须显示失败，实测「${terminal.status}」`);
    assert(terminal.badge === '退出码 7', `终态卡必须显示退出码 7，实测「${terminal.badge}」`);
  } finally {
    await page.close();
  }
});

await browser.close();
await staticServer.close();

const summary = {
  total: results.length,
  passed: results.length - failureCount,
  failed: failureCount,
  results,
};
console.log(`\n${JSON.stringify(summary, null, 2)}`);
if (failureCount > 0) process.exitCode = 1;
