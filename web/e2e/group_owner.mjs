// 群主与发言路由的**真实渲染**端到端（change `group-smart-routing` 任务 4.4；
// change `persistent-group-owner` 任务 4.5 换轨）。
//
// 形态与 `group_reload.mjs` 一致：**真核心**（真 WebSocket / 真 SQLite / 真 `web/dist`
// 页面）+ 本脚本自带的**假模型端点**（Anthropic 流式 SSE 的最小实现），因此：
//   - 路由轮真的发生（真 Dart Agent 在**群主成员实例**上发请求、解析 `group_route`、
//     记 `routingDecisions`）；
//   - 成员轮真的跑（假模型回 `group_react {pass:true}`）；
//   - 页面上的「群主」徽标 / 「群主路由：甲、丙」/「全员（降级）」都是真实渲染。
//
// **路由请求识别**（任务 4.5）：按**请求的 `tools` 含 `group_route`** 判定，不再匹配
// 系统提示词文本 —— 路由轮的工具面被收窄到恰好 1 个工具（D3），所以该判据充分必要，
// 且不会随指令措辞漂移（`kGroupRouteInstruction` 改文案后本脚本仍应全绿）。
//
// 隔离：`startRealCore` 把 USERPROFILE 指到临时目录（配置 / 数据库 / 日志 / 锁全在临时
// 目录），端口 `--port 0` 交 OS 分配；绝不碰用户真实 `~/.aliasagent` 与正在跑的 16705。
//
// 判据：
//   ① 初始：组设置区「群主：未设置」、无徽标、无路由指示；
//   ② 点「设为群主」⇒ 发的 payload 是 `group.update {groupId, ownerMemberId: 乙}`，
//      页面出现乙的「群主」徽标、组设置区变成「群主：乙」；
//   ③ 发一条消息 ⇒ 路由选中甲丙（乙是群主，写自己会被忽略）⇒ 链活动显示「群主路由：甲、丙」；
//   ④ 让假模型对路由请求返回 500 ⇒ 群主步骤失败，本轮无人接话且无路由决策；
//   ⑤ 点「取消群主」⇒ payload `ownerMemberId: null`，徽标与路由指示消失；
//   ⑥ 链运行中群主入口禁用并显示可读原因。
import fs from 'node:fs';
import http from 'node:http';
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

const SHOT = path.join(REPO_ROOT, 'test', 'live_visual', 'group_owner_e2e.png');
const SHOT_FAILED = path.join(
  REPO_ROOT,
  'test',
  'live_visual',
  'group_owner_e2e_failed.png',
);
const SHOT_REMOVED = path.join(
  REPO_ROOT,
  'test',
  'live_visual',
  'group_owner_e2e_removed.png',
);
const GROUP_ID = 'e2e-owner-group';
const MEMBER_A = 'e2e-owner-a';
const MEMBER_B = 'e2e-owner-b';
const MEMBER_C = 'e2e-owner-c';

// ---------------------------------------------------------------------------
// 假模型端点：Anthropic `/v1/messages` 流式 SSE 的最小实现
// ---------------------------------------------------------------------------

/**
 * 模式：
 *   - `normal`：路由请求回 `group_route {members: ["甲","丙"]}`；成员请求回
 *     `group_react {pass:true}`
 *   - `routerFail`：路由请求回 HTTP 500（验群主失败归属）
 *   - `hold`：所有响应延迟 `delayMs` 才发（验「链运行中禁用」）
 */
function startFakeModel() {
  const state = { mode: 'normal', delayMs: 0, routerCalls: 0, memberCalls: 0 };
  const server = http.createServer((request, response) => {
    let body = '';
    request.on('data', (chunk) => {
      body += chunk;
    });
    request.on('end', () => {
      let parsed = {};
      try {
        parsed = JSON.parse(body || '{}');
      } catch {
        parsed = {};
      }
      // 路由请求判据：请求的工具清单含 `group_route`（路由轮的 toolsJson 只含它）。
      const tools = Array.isArray(parsed.tools) ? parsed.tools : [];
      const isRouter = tools.some((tool) => tool && tool.name === 'group_route');
      if (isRouter) state.routerCalls += 1;
      else state.memberCalls += 1;

      const write = () => {
        if (isRouter && state.mode === 'routerFail') {
          response.writeHead(500, { 'content-type': 'application/json' });
          response.end(JSON.stringify({ error: { message: 'e2e fake: router boom' } }));
          return;
        }
        response.writeHead(200, {
          'content-type': 'text/event-stream',
          'cache-control': 'no-cache',
          connection: 'keep-alive',
        });
        const send = (event) => response.write(`data: ${JSON.stringify(event)}\n\n`);
        send({ type: 'message_start', message: { usage: { input_tokens: 12, output_tokens: 1 } } });
        if (isRouter) {
          // 路由轮：结构化终态工具 `group_route`（结论只来自它的参数，绝不解析正文）。
          send({
            type: 'content_block_start',
            index: 0,
            content_block: { type: 'tool_use', id: 'toolu_e2e_route', name: 'group_route', input: {} },
          });
          send({
            type: 'content_block_delta',
            index: 0,
            delta: {
              type: 'input_json_delta',
              // 合并轮三必填：pass / message / members（群主这一轮不发言，只点名）。
              partial_json: '{"pass":true,"message":"","members":["甲","丙"]}',
            },
          });
        } else {
          send({
            type: 'content_block_start',
            index: 0,
            content_block: { type: 'tool_use', id: 'toolu_e2e', name: 'group_react', input: {} },
          });
          send({
            type: 'content_block_delta',
            index: 0,
            delta: { type: 'input_json_delta', partial_json: '{"pass":true,"message":""}' },
          });
        }
        send({ type: 'content_block_stop', index: 0 });
        send({
          type: 'message_delta',
          delta: { stop_reason: 'end_turn' },
          usage: { output_tokens: 9 },
        });
        send({ type: 'message_stop' });
        response.end();
      };

      if (state.delayMs > 0) {
        setTimeout(write, state.delayMs);
        return;
      }
      write();
    });
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      resolve({
        url: `http://127.0.0.1:${port}`,
        state,
        setMode: (mode) => {
          state.mode = mode;
        },
        setDelay: (delayMs) => {
          state.delayMs = delayMs;
        },
        close: () => new Promise((done) => server.close(done)),
      });
    });
  });
}

// ---------------------------------------------------------------------------
// 播种：一个组 + 三名成员 + 一条用户消息（全部走产品真实表结构）
// ---------------------------------------------------------------------------

async function seed(dbPath) {
  const db = await openTempDb(dbPath);
  try {
    inTransaction(db, () => {
      insertSessionRow(db, {
        id: GROUP_ID,
        title: '群主路由验收组',
        kind: 'group',
        reactionsEnabled: true,
        updatedAt: Date.now(),
      });
      const createdAt = Date.now() - 60_000;
      insertMemberRow(db, { id: MEMBER_A, groupId: GROUP_ID, name: '甲', createdAt });
      insertMemberRow(db, {
        id: MEMBER_B,
        groupId: GROUP_ID,
        name: '乙',
        createdAt: createdAt + 1,
      });
      insertMemberRow(db, {
        id: MEMBER_C,
        groupId: GROUP_ID,
        name: '丙',
        createdAt: createdAt + 2,
      });
      insertMessageRow(db, {
        id: 'e2e-owner-msg-1',
        seq: 1,
        sessionId: GROUP_ID,
        role: 'user',
        content: '大家好，先各自说一下分工。',
        createdAt: createdAt + 10,
      });
    });
  } finally {
    db.close();
  }
}

// ---------------------------------------------------------------------------
// 页面断言小工具
// ---------------------------------------------------------------------------

async function textOf(page, selector) {
  return page.$eval(selector, (element) => element.textContent?.trim() ?? '').catch(
    () => null,
  );
}

async function waitForText(page, selector, expected, timeoutMs = 20000) {
  await waitFor(
    async () => {
      const text = await textOf(page, selector);
      return typeof text === 'string' && text.includes(expected);
    },
    `等待 ${selector} 含「${expected}」`,
    timeoutMs,
    100,
  );
}

async function openMemberPanel(page, memberId) {
  // 齿轮面板是**单个** `editing` 状态：已经打开的那张卡再点一次会收起。
  const already = await page.$(`[data-testid="override-editor-${memberId}"]`);
  if (already !== null) return;
  await page.click(`[data-testid="member-edit-${memberId}"]`);
  await page.waitForSelector(`[data-testid="override-editor-${memberId}"]`, {
    timeout: 10000,
  });
}

async function main() {
  fs.mkdirSync(path.dirname(SHOT), { recursive: true });
  const edge = findEdge();
  // 假模型必须先起来：临时配置里的 provider base_url 在**核心启动时**读入，启动后
  // 改文件对运行中的核心无效（这里不假装能热改）。
  const fakeModel = await startFakeModel();
  const core = await startRealCore({
    tempPrefix: 'aliasagent-e2e-owner-',
    providerBaseUrl: fakeModel.url,
  });
  let browser = null;
  let rpc = null;
  const pageErrors = [];
  const updates = [];
  try {
    await seed(core.dbPath);
    log('真实核心', { url: core.url, db: core.dbPath });
    log('假模型端点', fakeModel.url);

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
    await page.setViewport({ width: 1440, height: 960 });
    // 页面发出的 `group.update` payload 必须抓到（判据以 payload 为准，不靠界面猜）。
    const cdp = await page.target().createCDPSession();
    await cdp.send('Network.enable');
    const sentFrames = [];
    cdp.on('Network.webSocketFrameSent', ({ response }) => {
      try {
        const message = JSON.parse(response.payloadData);
        if (message?.method) sentFrames.push(message);
        if (message?.method === 'group.update') updates.push(message.params);
      } catch {
        // 非 JSON 帧忽略。
      }
    });
    page.on('console', (message) => {
      if (message.type() === 'error') pageErrors.push(`console: ${message.text()}`);
    });

    rpc = await Rpc.connect(core.wsUrl);

    await page.goto(core.url, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await page.waitForSelector('[data-testid="group-view"]', { timeout: 30000 });

    // ① 初始：未设置群主、无徽标、无路由指示。
    await waitForText(page, '[data-testid="group-owner"]', '群主：未设置');
    await page.click('[data-testid="group-settings"]');
    assert(
      (await page.$('[data-testid="group-owner-meaning"]')) !== null,
      '组设置区必须显示群主含义说明',
    );
    const meaning = await textOf(page, '[data-testid="group-owner-meaning"]');
    assert(meaning.includes('指定即开启发言路由'), `含义说明不对：${meaning}`);
    await page.click('[data-testid="group-settings-close"]');
    assert(
      (await page.$(`[data-testid="member-owner-badge-${MEMBER_B}"]`)) === null,
      '初始不应有群主徽标',
    );
    assert(
      (await page.$('[data-testid="group-owner-routing"]')) === null,
      '初始不应有群主路由指示',
    );
    log('初始状态', { owner: await textOf(page, '[data-testid="group-owner"]') });

    // ② 设为群主（乙）：payload + 徽标 + 组设置区。
    await openMemberPanel(page, MEMBER_B);
    const setDisabled = await page.$eval(
      `[data-testid="member-set-owner-${MEMBER_B}"]`,
      (element) => element.disabled,
    );
    assert(setDisabled === false, '空闲时「设为群主」必须可用');
    await page.click(`[data-testid="member-set-owner-${MEMBER_B}"]`);
    await waitFor(
      () => Promise.resolve(updates.some((entry) => entry?.ownerMemberId === MEMBER_B)),
      '页面发出 group.update {ownerMemberId: 乙}',
      15000,
    );
    const setPayload = updates.find((entry) => entry?.ownerMemberId === MEMBER_B);
    log('设为群主 payload', setPayload);
    assert(setPayload.groupId === GROUP_ID, `payload 的 groupId 不对：${setPayload.groupId}`);
    await waitForText(page, '[data-testid="group-owner"]', '群主：乙');
    await page.waitForSelector(`[data-testid="member-owner-badge-${MEMBER_B}"]`, {
      timeout: 15000,
    });
    const badgeText = await textOf(
      page,
      `[data-testid="member-owner-badge-${MEMBER_B}"]`,
    );
    log('徽标文本', badgeText);
    assert(badgeText === '群主', `徽标必须可读「群主」：${badgeText}`);
    assert(
      (await page.$(`[data-testid="member-owner-badge-${MEMBER_A}"]`)) === null,
      '非群主成员卡不得有徽标',
    );
    const ownerAfterSet = (await rpc.request('group.list')).groups.find(
      (entry) => entry.id === GROUP_ID,
    );
    assert(
      ownerAfterSet.ownerMemberId === MEMBER_B,
      `group.list 的 ownerMemberId 必须是乙：${ownerAfterSet.ownerMemberId}`,
    );

    // ③ 发一条消息 ⇒ 真实路由（假模型回 group_route）⇒ 路由指示。
    await page.click('[data-testid="speaker-select"]');
    await page.select('[data-testid="speaker-select"]', '');
    await page.type('[data-testid="group-input"]', '只与乙丙负责的模块相关');
    await page.click('[data-testid="group-send"]');
    // 先等链终态并打印归因：路由指示等不到时，这里有可归因现场。
    const chainDeadline = Date.now() + 30000;
    let chainAfterSend = await rpc.request('group.chain', { groupId: GROUP_ID });
    while (
      (chainAfterSend.status === 'running' || chainAfterSend.status === 'idle') &&
      Date.now() < chainDeadline
    ) {
      await new Promise((resolve) => setTimeout(resolve, 100));
      chainAfterSend = await rpc.request('group.chain', { groupId: GROUP_ID });
    }
    log('链终态', {
      status: chainAfterSend.status,
      stopReason: chainAfterSend.stopReason,
      error: chainAfterSend.error,
    });
    log('链决策', chainAfterSend.routingDecisions);
    log('链步骤', chainAfterSend.steps);
    log('页面发出的 RPC 帧（末 5 条）', sentFrames.slice(-5));
    log('页面错误', pageErrors);
    await waitForText(page, '[data-testid="group-owner-routing"]', '群主路由：甲、丙');
    const routingText = await textOf(page, '[data-testid="group-owner-routing"]');
    log('路由指示', routingText);
    const chainAfterRoute = await rpc.request('group.chain', { groupId: GROUP_ID });
    const decision = (chainAfterRoute.routingDecisions ?? []).at(-1);
    log('chain.routingDecisions 末条', decision);
    assert(decision, 'group.chain 必须带 routingDecisions');
    assert(decision.fallback === false, `这条决策不应降级：${JSON.stringify(decision)}`);
    assert(
      decision.selectedMemberIds.length === 2,
      `必须选中 2 名成员：${JSON.stringify(decision.selectedMemberIds)}`,
    );
    assert(fakeModel.state.routerCalls >= 1, '假模型必须真的收到路由调用');
    await page.screenshot({ path: SHOT });
    log('截图（群主路由显示）', SHOT);

    // ④ 群主失败留在该成员的步骤，本轮无路由决策且不启动其他成员。
    fakeModel.setMode('routerFail');
    const memberCallsBeforeFailure = fakeModel.state.memberCalls;
    await page.type('[data-testid="group-input"]', '再发一条，这次路由会失败');
    await page.click('[data-testid="group-send"]');
    await waitForText(page, '[aria-label="成员交卷状态"] [role="status"]', '乙 · 失败', 30000);
    const failedChain = await rpc.request('group.chain', { groupId: GROUP_ID });
    log('失败归属', failedChain.steps);
    assert(
      failedChain.status === 'completed' && failedChain.stopReason === 'no_members',
      '群主失败后链应结束为 completed/no_members',
    );
    assert(failedChain.steps.some(step => step.memberId === MEMBER_B && step.status === 'failed'),
      '失败步骤应属于群主');
    assert((failedChain.routingDecisions ?? []).length === 0, '失败链不产生路由决策');
    assert(fakeModel.state.memberCalls === memberCallsBeforeFailure, '群主失败后本轮无人接话');
    assert((await page.$('[data-testid="group-owner-routing"]')) === null, '失败链不保留上一次的路由指示');
    await page.screenshot({ path: SHOT_FAILED });
    fakeModel.setMode('normal');

    // ⑤ 取消群主：payload 显式 null，徽标与路由指示消失。
    await openMemberPanel(page, MEMBER_B);
    await page.click(`[data-testid="member-clear-owner-${MEMBER_B}"]`);
    await waitFor(
      () =>
        Promise.resolve(
          updates.some(
            (entry) =>
              Object.prototype.hasOwnProperty.call(entry ?? {}, 'ownerMemberId') &&
              entry.ownerMemberId === null,
          ),
        ),
      '页面发出 group.update {ownerMemberId: null}',
      15000,
    );
    await waitForText(page, '[data-testid="group-owner"]', '群主：未设置');
    assert(
      (await page.$(`[data-testid="member-owner-badge-${MEMBER_B}"]`)) === null,
      '取消群主后徽标必须消失',
    );
    assert(
      (await page.$('[data-testid="group-owner-routing"]')) === null,
      '无群主时不显示群主路由指示',
    );

    // ⑥ 链运行中禁用：把假模型拖慢，复选「设为群主」入口必须禁用且给可读原因。
    await rpc.request('group.update', { groupId: GROUP_ID, ownerMemberId: MEMBER_B });
    await page.reload({ waitUntil: 'domcontentloaded' });
    await page.waitForSelector('[data-testid="group-view"]', { timeout: 30000 });
    fakeModel.setDelay(4000);
    await page.type('[data-testid="group-input"]', '慢链，用来验禁用态');
    await page.click('[data-testid="group-send"]');
    await openMemberPanel(page, MEMBER_A);
    await waitFor(
      async () => {
        const disabled = await page
          .$eval(`[data-testid="member-set-owner-${MEMBER_A}"]`, (element) => element.disabled)
          .catch(() => false);
        return disabled === true;
      },
      '链运行中「设为群主」必须禁用',
      15000,
    );
    const reason = await textOf(page, `[data-testid="owner-disabled-reason-${MEMBER_A}"]`);
    log('链中禁用原因', reason);
    assert(String(reason).includes('链运行中'), `禁用原因必须可读：${reason}`);
    fakeModel.setDelay(0);
    // 等链终态（不删临时目录时也要让链跑完；清理路径另有兜底）。
    await waitFor(
      async () => {
        const chain = await rpc.request('group.chain', { groupId: GROUP_ID });
        return chain.status !== 'running' && chain.status !== 'idle';
      },
      '链进入终态',
      120000,
      200,
    );

    assert(pageErrors.length === 0, `页面抛错：${pageErrors.join(' | ')}`);

    // ⑦ 移除群主成员：核心同事务清空 owner，界面给可见提示（D6 ①）。
    await rpc.request('group.update', { groupId: GROUP_ID, ownerMemberId: MEMBER_B });
    await page.reload({ waitUntil: 'domcontentloaded' });
    await page.waitForSelector('[data-testid="group-view"]', { timeout: 30000 });
    await waitForText(page, '[data-testid="group-owner"]', '群主：乙');
    await openMemberPanel(page, MEMBER_B);
    await page.click(`[data-testid="member-remove-${MEMBER_B}"]`);
    await page.waitForSelector('[data-testid="group-owner-removed"]', { timeout: 15000 });
    const removedNotice = await textOf(page, '[data-testid="group-owner-removed"]');
    log('移除群主后的提示', removedNotice);
    assert(
      removedNotice.includes('群主已被移除，编排已关闭'),
      `移除群主后的提示不对：${removedNotice}`,
    );
    await waitForText(page, '[data-testid="group-owner"]', '群主：未设置');
    assert(
      (await page.$(`[data-testid="member-owner-badge-${MEMBER_B}"]`)) === null,
      '移除群主后徽标必须消失',
    );
    const afterRemoval = (await rpc.request('group.list')).groups.find(
      (entry) => entry.id === GROUP_ID,
    );
    assert(
      afterRemoval.ownerMemberId === null,
      `移除群主后 group.list.ownerMemberId 必须是 null：${afterRemoval.ownerMemberId}`,
    );
    await page.screenshot({ path: SHOT_REMOVED });
    log('截图（移除群主后的提示）', SHOT_REMOVED);

    const summary = {
      url: core.url,
      group: GROUP_ID,
      owner: await textOf(page, '[data-testid="group-owner"]'),
      setPayload,
      routingText,
      removedNotice,
      decisions: { routed: decision, failedSteps: failedChain.steps },
      fakeModel: {
        routerCalls: fakeModel.state.routerCalls,
        memberCalls: fakeModel.state.memberCalls,
      },
      screenshots: [SHOT, SHOT_FAILED, SHOT_REMOVED],
    };
    console.log(`\n== 4.4 摘要 ==\n${JSON.stringify(summary, null, 2)}`);
  } finally {
    fakeModel.setDelay(0);
    if (rpc !== null) rpc.close();
    if (browser !== null) await browser.close();
    await core.stop();
    await fakeModel.close();
  }
}

main().catch((error) => {
  console.error(`\n✗ 4.4 失败：${error?.message ?? error}`);
  process.exitCode = 1;
});
