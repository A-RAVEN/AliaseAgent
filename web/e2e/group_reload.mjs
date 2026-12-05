// 群聊事件重载窗口稳定的真实核心 e2e（change `fix-history-tool-card-attribution` 4.2）。
//
// 场景（design D5 / ADDED「群聊事件重载保留已加载消息窗口」）：
//   - 真实核心 + 临时库：1 个群会话、70 条公开消息、「加载更早的消息」入口存在；
//   - 先点「加载更早」把窗口从 41..70 扩到 11..70（入口仍在，游标 11）；
//   - 再经 WS 触发一条新用户消息（真实核心的 `group.send` 写入并广播 `user.message`，
//     页面收到后走 `loadGroup` 重载成功路径 = 合并）；
//   - 断言：已加载的最早消息（seq 11）仍在原处、窗口变成 11..71、新消息在、
//     「加载更早」入口不后退（再点一次还能补到 seq 1..10 并消失）、滚动位置不跳。
//
// 群成员是**已软删**的行：组视图里仍有名字归属，但执行器没有可运行成员，
// `group.send` 只写用户消息、不发任何模型请求（真实核心、零外部 API 依赖）。
import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';

import {
  assert,
  findEdge,
  inTransaction,
  insertMemberRow,
  insertMessageRow,
  insertSessionRow,
  log,
  openTempDb,
  REPO_ROOT,
  Rpc,
  startRealCore,
  waitFor,
} from './real_core.mjs';

const SHOT = path.join(REPO_ROOT, 'test', 'live_visual', 'group_reload_window.png');
const SHOT_NEW = path.join(REPO_ROOT, 'test', 'live_visual', 'group_reload_new_message.png');
const SHOT_EARLIER = path.join(REPO_ROOT, 'test', 'live_visual', 'group_reload_earlier.png');
const GROUP_ID = 'e2e-group-session';
const NEW_MESSAGE = '事件重载触发消息';
const MEMBER_A = 'e2e-member-a';
const MEMBER_B = 'e2e-member-b';

async function seed(dbPath) {
  const db = await openTempDb(dbPath);
  try {
    inTransaction(db, () => {
      insertSessionRow(db, {
        id: GROUP_ID,
        title: '群聊重载验收',
        kind: 'group',
        updatedAt: Date.now(),
      });
      const createdAt = Date.now() - 60_000;
      // 软删成员：历史行有名字归属；执行器没有可运行成员（不触发模型请求）。
      insertMemberRow(db, {
        id: MEMBER_A,
        groupId: GROUP_ID,
        name: '甲',
        removedAt: Date.now() - 30_000,
        createdAt,
      });
      insertMemberRow(db, {
        id: MEMBER_B,
        groupId: GROUP_ID,
        name: '乙',
        removedAt: Date.now() - 30_000,
        createdAt: createdAt + 1,
      });
      for (let seq = 1; seq <= 70; seq += 1) {
        const isUser = seq % 2 === 1;
        insertMessageRow(db, {
          id: `e2e-group-msg-${String(seq).padStart(3, '0')}`,
          seq,
          sessionId: GROUP_ID,
          role: isUser ? 'user' : 'assistant',
          content: `群消息-${String(seq).padStart(2, '0')}`,
          author: isUser ? null : seq % 4 === 0 ? MEMBER_B : MEMBER_A,
          visibility: 'public',
          createdAt: createdAt + seq,
        });
      }
    });
  } finally {
    db.close();
  }
}

async function timelineInfo(page) {
  return page.evaluate(() => {
    const timeline = document.querySelector('[data-testid="group-timeline"]');
    const items = [...document.querySelectorAll('[data-testid="timeline-item"]')];
    return {
      count: items.length,
      firstSeq: items[0]?.dataset.seq ?? null,
      firstText: items[0]?.innerText.slice(0, 40) ?? null,
      lastSeq: items[items.length - 1]?.dataset.seq ?? null,
      lastText: items[items.length - 1]?.innerText.slice(0, 60) ?? null,
      hasLoadEarlier: document.querySelector('[data-testid="group-load-earlier"]') !== null,
      hasNewMessage: items.some((item) => item.innerText.includes('事件重载触发消息')),
      scrollTop: timeline?.scrollTop ?? null,
    };
  });
}

async function clickLoadEarlier(page) {
  const clicked = await page.evaluate(() => {
    const button = document.querySelector('[data-testid="group-load-earlier"]');
    if (!button) return false;
    button.click();
    return true;
  });
  assert(clicked, '找不到「加载更早的消息」按钮');
}

async function main() {
  fs.mkdirSync(path.dirname(SHOT), { recursive: true });
  const edge = findEdge();
  const core = await startRealCore({ tempPrefix: 'aliasagent-e2e-group-' });
  let browser = null;
  const pageErrors = [];
  let rpc = null;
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
    await page.goto(core.url, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await page.waitForSelector('[data-testid="group-view"]', { timeout: 20000 });
    await page.waitForFunction(
      () =>
        document.querySelector('[data-testid="group-timeline"]') !== null &&
        document.querySelectorAll('[data-testid="timeline-item"]').length >= 30,
      { timeout: 20000 },
    );
    const initial = await timelineInfo(page);
    log('首屏群窗口', initial);
    assert(initial.firstSeq === '41', `首屏群窗口应从 seq 41 开始；实测 ${initial.firstSeq}`);
    assert(initial.count === 30, `首屏群窗口应为 30 条；实测 ${initial.count}`);
    assert(initial.hasLoadEarlier, '首屏应有「加载更早的消息」入口');

    // ① 上翻加载更早一页：窗口 11..70，入口仍在（游标 11）。
    await clickLoadEarlier(page);
    await waitFor(
      async () => {
        const info = await timelineInfo(page);
        return info.count >= 60 && info.firstSeq === '11';
      },
      '群聊上翻加载更早一页（窗口扩到 seq 11）',
      15000,
      100,
    );
    const loaded = await timelineInfo(page);
    log('上翻后的群窗口', loaded);
    assert(loaded.hasLoadEarlier, '上翻后仍应有更早消息（seq 1..10），入口不得消失');

    // ② 真实事件重载：WS group.send 写入并广播 user.message（无成员可跑，不发模型请求）。
    rpc = await Rpc.connect(core.wsUrl);
    const sent = await rpc.request('group.send', { groupId: GROUP_ID, text: NEW_MESSAGE });
    log('group.send 响应', sent);
    assert(sent.status === 'started', `group.send 应返回 started；实测 ${JSON.stringify(sent)}`);
    await waitFor(
      async () => {
        const info = await timelineInfo(page);
        return info.hasNewMessage;
      },
      '事件重载成功后新消息并入窗口',
      15000,
      100,
    );
    // group.chain.completed 还会触发一次重载（合并幂等）；等它落定再断言。
    await new Promise((resolve) => setTimeout(resolve, 800));
    const afterEvent = await timelineInfo(page);
    log('事件重载后的群窗口', afterEvent);
    assert(
      afterEvent.firstSeq === '11' && afterEvent.firstText.includes('群消息-11'),
      `事件重载后已加载的更早消息必须保留在原处（seq 11 / 群消息-11）；实测 ${JSON.stringify(afterEvent)}`,
    );
    assert(
      afterEvent.count === 61,
      `事件重载后窗口应为 61 条（11..70 + 新消息）；实测 ${afterEvent.count}`,
    );
    assert(afterEvent.lastSeq === '71', `新消息应追加为 seq 71；实测 ${afterEvent.lastSeq}`);
    assert(afterEvent.hasNewMessage, '新消息没有出现在时间线');
    assert(afterEvent.hasLoadEarlier, '事件重载后「加载更早的消息」入口后退/消失了');
    const scrollDelta = Math.abs(
      Number(afterEvent.scrollTop ?? 0) - Number(loaded.scrollTop ?? 0),
    );
    log('重载前后 scrollTop 位移（px）', scrollDelta);
    assert(scrollDelta <= 4, `事件重载后滚动位置跳了 ${scrollDelta}px`);
    await page.screenshot({ path: SHOT });
    log('截图（事件重载后，窗口顶部仍是最早加载边界）', SHOT);

    // 视觉验收第二张：滚到底，确认新消息确实追加在窗口末尾。
    await page.evaluate(() => {
      const timeline = document.querySelector('[data-testid="group-timeline"]');
      if (timeline) timeline.scrollTop = timeline.scrollHeight;
    });
    await new Promise((resolve) => setTimeout(resolve, 300));
    await page.screenshot({ path: SHOT_NEW });
    log('截图（事件重载后，窗口末尾的新消息）', SHOT_NEW);
    await page.evaluate(() => {
      const timeline = document.querySelector('[data-testid="group-timeline"]');
      if (timeline) timeline.scrollTop = 0;
    });
    await new Promise((resolve) => setTimeout(resolve, 200));

    // ③ 游标不后退：再点一次必然补到 seq 1..10，入口随之消失。
    //    若成功路径退回「整体替换 + 游标取最新页」，此刻窗口最早是 seq 42，
    //    再点只会补 12..41（全部已存在），seq 1 永远到不了。
    await clickLoadEarlier(page);
    await waitFor(
      async () => {
        const info = await timelineInfo(page);
        return info.firstSeq === '1' && !info.hasLoadEarlier;
      },
      '第二次上翻补到 seq 1 且入口消失（游标未后退）',
      15000,
      100,
    );
    const allLoaded = await timelineInfo(page);
    log('补到最早的群窗口', allLoaded);
    assert(allLoaded.count === 71, `全部加载后应为 71 条；实测 ${allLoaded.count}`);
    await page.screenshot({ path: SHOT_EARLIER });
    log('截图（补到最早）', SHOT_EARLIER);
    assert(pageErrors.length === 0, `页面抛错：${pageErrors.join(' | ')}`);

    const summary = {
      url: core.url,
      group: GROUP_ID,
      initialWindow: { firstSeq: initial.firstSeq, count: initial.count },
      loadedWindow: { firstSeq: loaded.firstSeq, count: loaded.count },
      afterEventWindow: {
        firstSeq: afterEvent.firstSeq,
        count: afterEvent.count,
        lastSeq: afterEvent.lastSeq,
        hasNewMessage: afterEvent.hasNewMessage,
        hasLoadEarlier: afterEvent.hasLoadEarlier,
      },
      scrollTopDeltaPx: scrollDelta,
      allLoadedWindow: { firstSeq: allLoaded.firstSeq, count: allLoaded.count },
      screenshots: [SHOT, SHOT_NEW, SHOT_EARLIER],
    };
    console.log(`\n== 4.2 摘要 ==\n${JSON.stringify(summary, null, 2)}`);
  } finally {
    if (rpc !== null) rpc.close();
    if (browser !== null) await browser.close();
    await core.stop();
  }
}

main().catch((error) => {
  console.error(`\n✗ 4.2 失败：${error.message}`);
  process.exitCode = 1;
});
