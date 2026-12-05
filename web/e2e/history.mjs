// 长会话上翻的真实核心 e2e（change `fix-history-tool-card-attribution` 任务 4.1）。
//
// 场景（与 design D1/D2 对应）：
//   - 70 条消息；seq 31..62 是一轮 >pageSize 的长轮次（user + 30 条中间 assistant +
//     1 条聚合最终消息），尾锚页（30 条）正好从轮次中段（seq 41）开始；
//   - 轮次对齐生效时首屏窗口是 seq 11..70（页首补到该轮 user），最终消息处 **0 张**
//     工具卡；未对齐时窗口是 seq 41..70，最终聚合消息处会多出 **9 张**工具卡
//     （seq 32..40 的源中间消息不在窗口里）—— 这就是「工具卡 9→0 跳动」的断言；
//   - 上翻到顶再补更早页（seq 1..10）后：已加载轮次工具卡归属不变、最终消息仍 0 张、
//     距底距离（阅读位置）不跳。
//
// 隔离：真实核心由 `real_core.mjs` 起在临时 USERPROFILE + OS 分配端口；数据库是临时库。
import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';

import {
  assert,
  findEdge,
  inTransaction,
  insertMessageRow,
  insertSessionRow,
  log,
  openTempDb,
  REPO_ROOT,
  startRealCore,
  waitFor,
} from './real_core.mjs';

const SHOT = path.join(REPO_ROOT, 'test', 'live_visual', 'history_turn_alignment.png');
const SHOT_TOP = path.join(REPO_ROOT, 'test', 'live_visual', 'history_turn_alignment_top.png');
const SESSION_ID = 'e2e-history-session';

function tool(id, index) {
  return {
    id,
    toolName: 'read_file',
    input: { path: `file-${String(index).padStart(2, '0')}.txt` },
    status: 'done',
    result: `文件 ${index} 的内容`,
    resultPreview: `文件 ${index} 的内容`,
  };
}

/** 70 条消息：长轮次 seq 31..62；前后各有若干普通轮。 */
function conversationRows() {
  const rows = [];
  let seq = 1;
  const createdAt = Date.now();
  const push = (row) => {
    rows.push({ seq, createdAt: createdAt + seq, ...row });
    seq += 1;
  };
  for (let i = 1; i <= 15; i += 1) {
    push({ role: 'user', content: `早期问题-${String(i).padStart(2, '0')}` });
    push({ role: 'assistant', content: `早期回答-${String(i).padStart(2, '0')}` });
  }
  push({ role: 'user', content: '长轮次问题：把每个文件都读一遍。' });
  const tools = [];
  for (let i = 1; i <= 30; i += 1) {
    const id = `turn-tool-${String(i).padStart(2, '0')}`;
    tools.push(tool(id, i));
    push({
      role: 'assistant',
      content: `中间步骤 ${String(i).padStart(2, '0')}：读了 file-${String(i).padStart(2, '0')}.txt。`,
      toolCalls: [tool(id, i)],
    });
  }
  push({
    role: 'assistant',
    content: '长轮次结论：30 个文件都读完了，结果在上面的工具卡里。',
    // 真实写库形状：最终消息聚合整轮 toolCalls（与中间消息重叠）。
    toolCalls: tools,
  });
  for (let i = 16; i <= 19; i += 1) {
    push({ role: 'user', content: `收尾问题-${String(i).padStart(2, '0')}` });
    push({ role: 'assistant', content: `收尾回答-${String(i).padStart(2, '0')}` });
  }
  return rows;
}

async function seed(dbPath) {
  const db = await openTempDb(dbPath);
  try {
    inTransaction(db, () => {
      insertSessionRow(db, { id: SESSION_ID, title: '长历史对齐验收', kind: 'single' });
      for (const row of conversationRows()) {
        insertMessageRow(db, {
          id: `e2e-msg-${String(row.seq).padStart(3, '0')}`,
          seq: row.seq,
          sessionId: SESSION_ID,
          role: row.role,
          content: row.content,
          toolCalls: row.toolCalls ?? null,
          createdAt: row.createdAt,
        });
      }
    });
  } finally {
    db.close();
  }
}

async function rowInfo(page, needle) {
  return page.evaluate((text) => {
    const list = document.querySelector('[data-testid="message-list"]');
    const rows = [...document.querySelectorAll('[data-testid="message-row"]')];
    const row = rows.find((entry) => entry.innerText.includes(text));
    if (!list || !row) return null;
    const rowRect = row.getBoundingClientRect();
    const listRect = list.getBoundingClientRect();
    return {
      tools: row.querySelectorAll('[data-testid="tool-card"]').length,
      text: row.innerText.slice(0, 80),
      rowTop: Math.round(rowRect.top - listRect.top),
      scrollTop: Math.round(list.scrollTop),
      scrollHeight: list.scrollHeight,
      clientHeight: list.clientHeight,
      distanceFromBottom:
        list.scrollHeight - Math.round(list.scrollTop) - list.clientHeight,
      toolCardsInDom: document.querySelectorAll('[data-testid="tool-card"]').length,
    };
  }, needle);
}

async function scrollList(page, top) {
  await page.evaluate((value) => {
    const list = document.querySelector('[data-testid="message-list"]');
    if (list) list.scrollTop = value;
  }, top);
  await new Promise((resolve) => setTimeout(resolve, 120));
}

/** 从**当前**位置（首屏在底部）向上找目标行；不先滚到 0，避免误触发「加载更早」。 */
async function scrollToRow(page, needle) {
  const max = await page.evaluate(() => {
    const list = document.querySelector('[data-testid="message-list"]');
    return list ? list.scrollHeight - list.clientHeight : 0;
  });
  for (let top = max; top >= 0; top -= 220) {
    await scrollList(page, Math.max(top, 0));
    const info = await rowInfo(page, needle);
    if (info) return info;
  }
  return null;
}

async function main() {
  fs.mkdirSync(path.dirname(SHOT), { recursive: true });
  const edge = findEdge();
  const core = await startRealCore({ tempPrefix: 'aliasagent-e2e-history-' });
  let browser = null;
  const pageErrors = [];
  try {
    await seed(core.dbPath);
    log('真实核心', { url: core.url, db: core.dbPath, dataRoot: core.configDir });

    browser = await puppeteer.launch({
      executablePath: edge,
      headless: true,
      args: [
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-gpu',
        '--hide-scrollbars',
        '--force-device-scale-factor=1',
      ],
    });
    const page = await browser.newPage();
    page.on('pageerror', (error) => pageErrors.push(String(error)));
    await page.setViewport({ width: 1280, height: 900 });
    // 记录页面**发出**的 JSON-RPC（CDP WS 帧）：首屏 pageSize + 轮次对齐补页的
    // 请求形状是 design D1 的机器判据，不靠界面文字推断。
    const cdp = await page.target().createCDPSession();
    await cdp.send('Network.enable');
    const sentRpc = [];
    cdp.on('Network.webSocketFrameSent', ({ response }) => {
      try {
        const message = JSON.parse(response.payloadData);
        if (message && typeof message.method === 'string') sentRpc.push(message);
      } catch {
        // 非 JSON 帧（控制帧）忽略。
      }
    });
    const messageQueries = () =>
      sentRpc
        .filter((message) => message.method === 'message.query')
        .map((message) => message.params ?? {});

    await page.goto(core.url, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await page.waitForFunction(
      () =>
        document
          .querySelector('[data-testid="current-session-title"]')
          ?.textContent?.includes('长历史对齐验收') === true,
      { timeout: 20000 },
    );
    await page.waitForSelector('[data-testid="message-row"]', { timeout: 15000 });
    await waitFor(() => messageQueries().length >= 1, '首屏 message.query', 10000, 100);
    // 补页请求紧随尾锚响应之后（本地核心）；给足 1.2s 再断言请求次数，失败时能报出实测。
    await new Promise((resolve) => setTimeout(resolve, 1200));

    // ① 首屏：先尾锚取最新一页（41..70，页首是轮次中段），再 before=41 补页到
    //    seq 11（该轮 user）。只允许这两个请求，第三次（before=11）要等用户上翻。
    const initialQueries = messageQueries();
    log('首屏 message.query 请求', initialQueries);
    assert(
      initialQueries.length === 2,
      `首屏应恰好发两次 message.query（尾锚 + 补页），实测 ${initialQueries.length} 次：${JSON.stringify(initialQueries)}`,
    );
    assert(
      initialQueries[0].anchor === 'tail' && initialQueries[0].pageSize === 30,
      `首屏第一请求必须是 anchor=tail/pageSize=30；实测 ${JSON.stringify(initialQueries[0])}`,
    );
    assert(
      initialQueries[1].before === 41 && initialQueries[1].pageSize === 30,
      `轮次对齐必须用 before=41 补更早页（尾锚页首条 seq）；实测 ${JSON.stringify(initialQueries[1])}`,
    );

    const finalInfo = await scrollToRow(page, '长轮次结论');
    log('最终聚合消息处的工具卡', finalInfo);
    assert(finalInfo !== null, '找不到「长轮次结论」消息');
    assert(
      finalInfo.tools === 0,
      `轮次对齐后最终聚合消息处必须是 0 张工具卡（工具卡归属源中间消息）；实测 ${finalInfo.tools} 张`,
    );

    // ② 上翻到顶：自动补 seq 1..10；距底距离（阅读位置）不跳。
    //    在同一 evaluate 里先滚到顶并读旧高度（roll 事件异步派发，读到的还是补页前值）。
    const beforeTop = await page.evaluate(() => {
      const list = document.querySelector('[data-testid="message-list"]');
      list.scrollTop = 0;
      return {
        scrollHeight: list.scrollHeight,
        clientHeight: list.clientHeight,
        distanceFromBottom: list.scrollHeight - list.clientHeight,
      };
    });
    log('上翻前（scrollTop=0）', beforeTop);
    await waitFor(() => messageQueries().length >= 3, '上翻补页请求', 10000, 100);
    await waitFor(
      async () => {
        const height = await page.evaluate(
          () => document.querySelector('[data-testid="message-list"]')?.scrollHeight ?? 0,
        );
        return height > beforeTop.scrollHeight + 100;
      },
      '上翻补页（scrollHeight 增长）',
      10000,
      100,
    );
    await new Promise((resolve) => setTimeout(resolve, 600));
    const afterQueries = messageQueries();
    log('上翻后的 message.query 请求', afterQueries);
    assert(
      afterQueries.length === 3 && afterQueries[2].before === 11,
      `上翻应发第三个请求 before=11（更早页边界）；实测 ${JSON.stringify(afterQueries)}`,
    );
    const markerAfter = await rowInfo(page, '早期问题-06');
    const scrollAfter = await page.evaluate(() => {
      const list = document.querySelector('[data-testid="message-list"]');
      return {
        scrollTop: Math.round(list.scrollTop),
        distanceFromBottom: list.scrollHeight - Math.round(list.scrollTop) - list.clientHeight,
      };
    });
    log('上翻后标记行 / 滚动状态', { markerAfter, scrollAfter });
    assert(markerAfter !== null, '上翻后「早期问题-06」被滚出/丢失');
    assert(
      markerAfter.rowTop > -320 && markerAfter.rowTop < 320,
      `上翻后阅读位置跳动过大：「早期问题-06」距列表顶 ${markerAfter.rowTop}px`,
    );
    assert(
      Math.abs(scrollAfter.distanceFromBottom - beforeTop.distanceFromBottom) <= 200,
      `上翻后距底距离跳变过大：前 ${beforeTop.distanceFromBottom} → 后 ${scrollAfter.distanceFromBottom}`,
    );

    // ③ 上翻后最终消息仍只渲染正文（归属不随 prepend 漂移）。
    const finalAfter = await scrollToRow(page, '长轮次结论');
    log('上翻后最终消息处的工具卡', finalAfter);
    assert(finalAfter !== null, '上翻后找不到「长轮次结论」消息');
    assert(
      finalAfter.tools === 0,
      `上翻加载更早轮次后最终消息处仍须是 0 张工具卡；实测 ${finalAfter.tools} 张`,
    );
    await page.screenshot({ path: SHOT });
    log('截图（最终消息处）', SHOT);

    // ④ 再回到顶部：seq 1..10 已经补进来（「早期问题-01」可见）。
    await scrollList(page, 0);
    await new Promise((resolve) => setTimeout(resolve, 400));
    const earliest = await rowInfo(page, '早期问题-01');
    log('最早消息', earliest);
    assert(earliest !== null, '上翻后看不到「早期问题-01」：更早页没有补进来');
    await page.screenshot({ path: SHOT_TOP });
    log('截图（最早一页）', SHOT_TOP);
    assert(pageErrors.length === 0, `页面抛错：${pageErrors.join(' | ')}`);

    const summary = {
      url: core.url,
      session: SESSION_ID,
      initialMessageQueries: messageQueries(),
      initialFinalToolCards: finalInfo.tools,
      afterScrollFinalToolCards: finalAfter.tools,
      markerTopAfterScrollPx: markerAfter.rowTop,
      distanceFromBottom: {
        beforeScroll: beforeTop.distanceFromBottom,
        afterScroll: scrollAfter.distanceFromBottom,
      },
      earliestLoaded: earliest.text,
      screenshots: [SHOT, SHOT_TOP],
    };
    console.log(`\n== 4.1 摘要 ==\n${JSON.stringify(summary, null, 2)}`);
  } finally {
    if (browser !== null) await browser.close();
    await core.stop();
  }
}

main().catch((error) => {
  console.error(`\n✗ 4.1 失败：${error.message}`);
  process.exitCode = 1;
});
