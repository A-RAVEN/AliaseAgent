// 工具结果结构化呈现的真实渲染 e2e（change `improve-chat-tool-experience` 3.2 / 3.3）。
//
// 覆盖：
//   ① 九次调用的单轮归组：live 事件拼出的组与刷新后历史重放同形（计数/顺序/正文位置）；
//   ② 现有 hunks / 安全来源 / 图片受控读取与放大 / 命令退出码与超时 / MCP 解包与原文；
//   ③ 图片缺失时不假装有图、不可信 URL 不生成可点链接。
//
// 用法（先构建 harness）：
//   cd web
//   npm run build:harness
//   node e2e/tool_results.mjs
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
console.log(`[工具结果测试] harness=${staticServer.url} edge=${edgePath} headless=true viewport=1280x900`);

const SESSION = {
  id: 's-tools',
  title: '工具结果用例',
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

async function openPage(scenario, width = 1280, height = 900) {
  const page = await browser.newPage();
  await page.setViewport({ width, height });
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

async function expandAllGroups(page) {
  await page.waitForSelector('[data-testid="tool-group"]', { timeout: 15000 });
  await page.$$eval('[data-testid="tool-group-toggle"]', (nodes) =>
    nodes.forEach((node) => {
      if (node.getAttribute('aria-expanded') !== 'true') node.click();
    }),
  );
  await page.waitForSelector('[data-testid="tool-card"]', { timeout: 5000 });
}

async function expandAllCards(page) {
  await page.$$eval('[data-testid="tool-card-toggle"]', (nodes) =>
    nodes.forEach((node) => {
      if (node.getAttribute('aria-expanded') !== 'true') node.click();
    }),
  );
  await new Promise((resolve) => setTimeout(resolve, 200));
}

const PIXEL_DATA_URL =
  'data:image/png;base64,' +
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8AAAwAB/wD/2y6JAAAAAElFTkSuQmCC';

function tool(id, name, input, status, result, extra = {}) {
  return { id, toolName: name, input, status, result, resultPreview: result, ...extra };
}

// ---------------------------------------------------------------------------
// ① 结构化结果（hunks / 来源 / 图片 / 命令 / MCP）
// ---------------------------------------------------------------------------

const STRUCTURED_SCENARIO = {
  sessions: [SESSION],
  messages: [
    { id: 'u-structured', role: 'user', content: '跑一轮结构化工具' },
    {
      id: 'a-structured',
      role: 'assistant',
      content: '我先处理这些文件。',
      sessionId: 's-tools',
      toolCalls: [
        tool('t-edit', 'edit_file', { path: 'notes.txt' }, 'done', 'Edited notes.txt', {
          hunks: [
            { start_line: 12, old_text: '旧的一行', new_text: '新的一行' },
          ],
        }),
        tool('t-search', 'web_search', { query: '验收' }, 'done', '搜索结果原文', {
          resultSections: [
            {
              label: 'search-prime',
              error: null,
              items: [
                { title: '示例结果', url: 'https://example.test/r1', content: '结果摘要' },
                { title: '危险来源', url: 'javascript:alert(1)', content: null },
              ],
            },
          ],
        }),
        tool('t-image', 'read_image', { path: 'shot.png' }, 'done', '图片已读取', {
          image: { path: '/workspace/shot.png' },
        }),
        tool('t-image-missing', 'read_image', { path: 'gone.png' }, 'done', '图片已读取', {
          image: { path: '/workspace/gone.png' },
        }),
        tool('t-exit', 'run_command', { command: 'exit 7' }, 'done', 'out\n[exit code: 7]'),
        tool('t-timeout', 'run_command', { command: 'sleep' }, 'done', 'oops\n[timed out after 1500ms]'),
        tool('t-mcp', 'mcp__other__search', { query: 'x' }, 'done', JSON.stringify({
          content: [{ type: 'text', text: 'MCP 解包结果' }],
          isError: false,
        })),
      ],
    },
    { id: 'a-structured-final', role: 'assistant', content: '工具都跑完了。' },
  ],
  toolImageReads: { 't-image': PIXEL_DATA_URL },
};

await run('结构化结果：正文在组上方、差异/来源/图片/命令/MCP 都可核对', async () => {
  const page = await openPage(STRUCTURED_SCENARIO);
  try {
    await page.waitForSelector('[data-testid="tool-group"]', { timeout: 15000 });
    const initial = await page.evaluate(() => {
      const body = document.querySelector('[data-testid="assistant-message"]');
      const group = document.querySelector('[data-testid="tool-group"]');
      const bodyRect = body?.getBoundingClientRect();
      const groupRect = group?.getBoundingClientRect();
      return {
        count: Number(group?.dataset.count),
        failed: Number(group?.dataset.failed),
        expanded: group?.dataset.expanded,
        bodyBeforeGroup:
          bodyRect !== undefined && groupRect !== undefined
            ? bodyRect.bottom <= groupRect.top + 1
            : null,
        groupText: group?.innerText ?? '',
      };
    });
    obs('首屏执行过程', initial);
    assert(initial.count === 7, `执行过程计数应为 7，实测 ${initial.count}`);
    assert(initial.failed === 2, `非零退出与超时都必须计入失败数（应 2），实测 ${initial.failed}`);
    assert(initial.expanded === 'false', '完成后默认必须收起');
    assert(initial.bodyBeforeGroup === true, '助手正文必须在执行过程入口上方');
    assert(initial.groupText.includes('7 次调用'), `入口必须露出计数，实测「${initial.groupText}」`);

    await expandAllGroups(page);
    await expandAllCards(page);
    const cards = await page.$$eval('[data-testid="tool-card"]', (nodes) =>
      nodes.map((node) => ({ name: node.dataset.toolName, text: node.innerText })),
    );
    obs('展开后的工具卡', cards.map((card) => card.name));
    assert(cards.length === 7, `展开后应有 7 张工具卡，实测 ${cards.length}`);

    // 差异：行号 + 删除/新增文本 + 卡头摘要。
    const hunk = await page.$eval('[data-testid="edit-hunk"]', (node) => ({
      startLine: node.dataset.startLine,
      oldText: node.querySelector('[data-testid="edit-hunk-old"]')?.textContent ?? '',
      newText: node.querySelector('[data-testid="edit-hunk-new"]')?.textContent ?? '',
    }));
    obs('编辑差异', hunk);
    assert(hunk.startLine === '12', `差异起始行应为 12，实测 ${hunk.startLine}`);
    assert(hunk.oldText.includes('12 | 旧的一行'), `差异必须显示删除行号与原文，实测「${hunk.oldText}」`);
    assert(hunk.newText.includes('12 | 新的一行'), `差异必须显示新增行号与新文，实测「${hunk.newText}」`);

    // 来源：只给 HTTP(S) 生成可点链接；javascript: 只按纯文本显示。
    const links = await page.$$eval('[data-testid="result-item-link"]', (nodes) =>
      nodes.map((node) => ({ href: node.getAttribute('href'), target: node.getAttribute('target'), rel: node.getAttribute('rel') })),
    );
    obs('可点来源', links);
    assert(links.length === 1, `只有 HTTP(S) 来源能生成链接，实测 ${links.length} 个`);
    assert(links[0].href === 'https://example.test/r1', '链接必须指向结构化结果里的 URL');
    assert(links[0].target === '_blank', '来源链接必须新开页');
    assert((links[0].rel ?? '').includes('noopener'), '来源链接必须带 noopener');
    const dangerousText = await page.$eval(
      '[data-testid="result-section"] [data-testid="result-item-text"]',
      (node) => node.textContent ?? '',
    );
    assert(dangerousText.includes('危险来源'), '不可信 URL 仍须以纯文本保留（不静默丢来源）');
    assert(
      (await page.$$eval('a[href^="javascript:"]', (nodes) => nodes.length)) === 0,
      '页面不得存在 javascript: 链接',
    );

    // 图片：受控读取成功 → 缩略图可放大；缺失 → 可归因错误，不假装有图。
    await page.waitForSelector('[data-testid="tool-image-thumbnail"]', { timeout: 5000 });
    const thumb = await page.$eval('[data-testid="tool-image-thumbnail"] img', (node) => ({
      src: node.getAttribute('src') ?? '',
      width: node.getBoundingClientRect().width,
    }));
    obs('工具图片缩略图', { prefix: thumb.src.slice(0, 30), width: thumb.width });
    assert(thumb.src.startsWith('data:image/png;base64,'), '缩略图必须是受控 RPC 回的 PNG data URL');
    assert(thumb.width > 0, '缩略图必须有可见宽度');
    await page.click('[data-testid="tool-image-thumbnail"]');
    await page.waitForSelector('[data-testid="tool-image-zoom"]', { timeout: 3000 });
    obs('放大浮层出现', true);
    await page.click('[data-testid="tool-image-zoom-close"]');
    await page.waitForFunction(
      () => document.querySelector('[data-testid="tool-image-zoom"]') === null,
      { timeout: 3000 },
    );
    const imageError = await page.$eval('[data-testid="tool-image-error"]', (node) => node.innerText);
    obs('缺失图片提示', imageError);
    assert(imageError.includes('图片已丢失'), `缺失图片必须给清晰原因，实测「${imageError}」`);

    // 命令：退出码 / 超时分别可辨；普通完成不显示假告警。
    const commandBadges = await page.$$eval('[data-testid="tool-card-command-status"]', (nodes) =>
      nodes.map((node) => node.innerText),
    );
    obs('命令状态徽标', commandBadges);
    assert(commandBadges.includes('退出码 7'), `必须显示退出码 7，实测 ${JSON.stringify(commandBadges)}`);
    assert(commandBadges.includes('超时 1500ms'), `必须显示超时与毫秒数，实测 ${JSON.stringify(commandBadges)}`);
    const commandDetail = await page.$eval('[data-testid="tool-card-command-detail"]', (node) => node.innerText);
    assert(commandDetail.includes('非零退出'), `命令详情必须区分非零退出，实测「${commandDetail}」`);

    // MCP：默认解包；原文初始不可见，点开后能看到完整 JSON。
    const mcpText = await page.$$eval('[data-testid="tool-card"]', (nodes) => {
      const card = nodes.find((node) => node.dataset.toolName?.startsWith('mcp__'));
      return card?.innerText ?? '';
    });
    obs('MCP 工具卡文本（解包后）', mcpText.slice(0, 120));
    assert(mcpText.includes('MCP 解包结果'), 'MCP 结果默认必须解包成正文');
    assert((await page.$('[data-testid="mcp-raw"]')) === null, '原始响应默认收起');
    await page.click('[data-testid="mcp-raw-toggle"]');
    await page.waitForSelector('[data-testid="mcp-raw"]', { timeout: 3000 });
    const raw = await page.$eval('[data-testid="mcp-raw"]', (node) => node.innerText);
    obs('MCP 原始响应', raw.slice(0, 120));
    assert(raw.includes('"content"'), '原始响应必须可查（含原始 content 字段）');
  } finally {
    await page.close();
  }
});

// ---------------------------------------------------------------------------
// ② 九次调用：live 拼出的组 vs 刷新后的历史重放
// ---------------------------------------------------------------------------

const nineCalls = Array.from({ length: 9 }, (_, index) =>
  tool(`t-${index}`, 'read_file', { path: `file-${index}.txt` }, 'done', `内容 ${index}`),
);

const NINE_HISTORY = {
  sessions: [SESSION],
  messages: [
    { id: 'u-nine', role: 'user', content: '读九个文件' },
    {
      id: 'a-nine',
      role: 'assistant',
      content: '九份都读完了。',
      toolCalls: nineCalls,
    },
  ],
};

const NINE_LIVE = {
  sessions: [SESSION],
  messages: [{ id: 'u-nine', role: 'user', content: '读九个文件' }],
  isStreaming: true,
};

async function groupSnapshot(page) {
  return page.evaluate(() => {
    const groups = [...document.querySelectorAll('[data-testid="tool-group"]')];
    const body = document.querySelector('[data-testid="assistant-message"]');
    const bodyRect = body?.getBoundingClientRect();
    return {
      groups: groups.map((node) => {
        const rect = node.getBoundingClientRect();
        return {
          count: Number(node.dataset.count),
          running: node.dataset.running,
          text: node.innerText,
          top: rect.top,
        };
      }),
      bodyBottom: bodyRect?.bottom ?? null,
    };
  });
}

let liveNineText = '';

await run('九次调用：live 事件拼出的执行过程与刷新后历史重放一致', async () => {
  const live = await openPage(NINE_LIVE);
  try {
    await live.waitForSelector('[data-testid="user-message"]', { timeout: 15000 });
    await live.evaluate((calls) => {
      window.__harness.setStreaming(true);
      for (const call of calls) {
        window.__harness.pushEvent({ type: 'tool.call', data: { ...call, status: 'executing' } });
      }
      for (const call of calls) {
        window.__harness.pushEvent({ type: 'tool.result', data: call });
      }
      window.__harness.pushMessage({
        id: 'a-nine',
        role: 'assistant',
        content: '九份都读完了。',
        toolCalls: calls,
      });
      window.__harness.setStreaming(false);
    }, nineCalls);
    await live.waitForFunction(
      () => {
        const group = document.querySelector('[data-testid="tool-group"]');
        return group?.dataset.count === '9' && group?.dataset.running === 'false';
      },
      { timeout: 5000 },
    );
    const liveSnap = await groupSnapshot(live);
    liveNineText = liveSnap.groups[0]?.text ?? '';
    obs('live 九调用现场', liveSnap);
    assert(liveSnap.groups.length === 1, `live 只应有一个执行过程入口，实测 ${liveSnap.groups.length}`);
    assert(liveSnap.groups[0].count === 9, `live 计数应为 9，实测 ${liveSnap.groups[0].count}`);
    assert(liveSnap.groups[0].running === 'false', '整轮结束后 running 必须为 false');
    assert(liveSnap.bodyBottom !== null && liveSnap.bodyBottom <= liveSnap.groups[0].top + 1,
      'live 完成后正文也必须在执行过程上方');

    // 放大展示前：组入口默认收起。
    await live.click('[data-testid="tool-group-toggle"]');
    await live.waitForSelector('[data-testid="tool-card"]', { timeout: 5000 });
    const liveCards = await live.$$eval('[data-testid="tool-card"]', (nodes) =>
      nodes.map((node) => node.dataset.toolName),
    );
    obs('live 展开后的九项', liveCards);
    assert(liveCards.length === 9, `展开后应逐项列出 9 个工具，实测 ${liveCards.length}`);
  } finally {
    await live.close();
  }

  const refreshed = await openPage(NINE_HISTORY);
  try {
    await refreshed.waitForSelector('[data-testid="tool-group"]', { timeout: 15000 });
    const refreshSnap = await groupSnapshot(refreshed);
    obs('刷新后九调用现场', refreshSnap);
    assert(refreshSnap.groups.length === 1, `刷新后只应有一个执行过程入口，实测 ${refreshSnap.groups.length}`);
    assert(refreshSnap.groups[0].count === 9, `刷新后计数应为 9，实测 ${refreshSnap.groups[0].count}`);
    assert(refreshSnap.groups[0].running === 'false', '历史重放不得显示运行中');
    assert(refreshSnap.bodyBottom !== null && refreshSnap.bodyBottom <= refreshSnap.groups[0].top + 1,
      '刷新后正文也必须在执行过程上方');
    assert(
      refreshSnap.groups[0].text === liveNineText,
      `刷新前后入口文案必须一致：live「${liveNineText}」/ 刷新「${refreshSnap.groups[0].text}」`,
    );
  } finally {
    await refreshed.close();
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
