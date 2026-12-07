// Codex provider / 模板 / 外部成员的真实渲染端到端（change
// `add-external-harness-agent` 任务 9.4）。
//
// 形态与 `group_owner.mjs` 一致：真核心（真 WebSocket / 真 SQLite / 真 `web/dist`）
// + 真 Edge 渲染；Codex provider 的 `command` 指向不存在的路径，因此探测会快速失败，
// 模板页退回「模型自由文本 + 可见提示」，**不启动真实 Codex**、不联网。
//
// 判据（DOM 与截图同时成立）：
//   ① Providers 页新建 Codex provider：类型选择、无网关/密钥控件、列表显示 Codex；
//   ② Templates 页用它建模板：探测失败有可见提示、模型自由文本可用、保存成功；
//   ③ 建组并加入该模板成员：成员卡有「外部」徽标、**没有**紧凑占用环；
//   ④ 成员视图显示核心给的外部说明（不是「没发过言」）；
//   ⑤ 截图落 `test/live_visual/external_group_e2e.png`。
import fs from 'node:fs';
import path from 'node:path';

import puppeteer from 'puppeteer-core';

import {
  assert,
  findEdge,
  log,
  REPO_ROOT,
  startRealCore,
  waitFor,
} from './real_core.mjs';

const SHOT = path.join(
  REPO_ROOT,
  'test',
  'live_visual',
  'external_group_e2e.png',
);
const SHOT_CARD = path.join(
  REPO_ROOT,
  'test',
  'live_visual',
  'external_member_card_e2e.png',
);
const PROVIDER = 'codex-e2e';
const TEMPLATE = 'codex-e2e-template';
const MEMBER_NAME = '外部成员';

async function click(page, testId) {
  await page.locator(`[data-testid="${testId}"]`).setTimeout(20000).click();
}

async function typeInto(page, testId, text) {
  await page.waitForSelector(`[data-testid="${testId}"]`, { timeout: 20000 });
  await page.click(`[data-testid="${testId}"]`, { clickCount: 3 });
  await page.type(`[data-testid="${testId}"]`, text);
}

async function main() {
  const core = await startRealCore({ tempPrefix: 'aliasagent-e2e-external-' });
  let browser;
  try {
    browser = await puppeteer.launch({
      executablePath: findEdge(),
      headless: true,
      args: ['--no-sandbox', '--disable-gpu', '--window-size=1440,1000'],
    });
    const page = await browser.newPage();
    await page.setViewport({ width: 1440, height: 1000 });
    page.on('console', (message) => {
      if (message.type() === 'error') log('页面错误', message.text());
    });
    await page.goto(core.url, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('[data-testid="group-create"]', {
      timeout: 30000,
    });
    log('核心地址', core.url);

    // ① Providers：新建 Codex provider（类型选择 + 可选 command）。
    await click(page, 'global-settings-button');
    await click(page, 'global-settings-item-providers');
    await page.waitForSelector('[data-testid="providers-page"]');
    await click(page, 'provider-add');
    await page.select('[data-testid="provider-form-kind"]', 'codex');
    await typeInto(page, 'provider-form-name', PROVIDER);
    await typeInto(
      page,
      'provider-form-command',
      'C:\\definitely-missing\\codex-e2e.exe',
    );
    // Codex 形态下不得出现 HTTP 的网关/密钥控件。
    assert(
      (await page.$('[data-testid="provider-form-base-url"]')) === null,
      'Codex provider 表单不应显示网关地址',
    );
    assert(
      (await page.$('[data-testid="provider-form-api-key"]')) === null,
      'Codex provider 表单不应显示密钥',
    );
    await click(page, 'provider-form-save');
    await waitFor(
      async () =>
        (await page.$$eval('[data-testid="provider-row"]', (rows) =>
          rows.map((row) => row.textContent ?? ''),
        )).some((text) => text.includes('Codex')),
      'provider 列表出现 Codex 行',
    );
    const providerRows = await page.$$eval(
      '[data-testid="provider-row"]',
      (rows) => rows.map((row) => row.textContent ?? ''),
    );
    log('provider 行', providerRows);
    assert(
      providerRows.some((text) => text.includes(PROVIDER) && text.includes('Codex')),
      'provider 行必须显示 Codex 类型',
    );
    await click(page, 'providers-close');

    // ② Templates：用 Codex provider 建模板（探测失败 ⇒ 自由文本 + 可见提示）。
    await click(page, 'global-settings-button');
    await click(page, 'global-settings-item-templates');
    await page.waitForSelector('[data-testid="templates-page"]');
    await click(page, 'template-add');
    await typeInto(page, 'template-form-name', TEMPLATE);
    await page.select('[data-testid="template-form-provider"]', PROVIDER);
    await page.waitForSelector(
      '[data-testid="template-form-model"][data-free-text="true"]',
      { timeout: 30000 },
    );
    const fallback = await page.$('[data-testid="template-codex-model-fallback"]');
    assert(fallback !== null, '模型目录不可用时应显示可见提示');
    log('模型失败提示', await page.$eval(
      '[data-testid="template-codex-model-fallback"]',
      (node) => node.textContent ?? '',
    ));
    await typeInto(page, 'template-form-model', 'gpt-6.2-sol');
    await typeInto(page, 'template-form-system-prompt', '你是外部成员。');
    // 2026-12-05 用户裁定：工具勾选与内置同语义，Codex 模板必须保留控件；
    // 输入模态 / 窗口 / 压缩控件仍隐藏（Codex 自管）。
    assert(
      (await page.$('[data-testid="template-form-tools"]')) !== null,
      'Codex 模板必须显示工具勾选控件（工具经 MCP 桥暴露）',
    );
    await click(page, 'template-tool-read_file');
    for (const hidden of [
      'template-form-modalities',
      'template-form-max-context',
      'template-form-compaction',
    ]) {
      assert(
        (await page.$(`[data-testid="${hidden}"]`)) === null,
        `Codex 模板不应显示 ${hidden}`,
      );
    }
    await click(page, 'template-form-save');
    await waitFor(
      async () =>
        (await page.$$eval('[data-testid="template-row"]', (rows) =>
          rows.map((row) => row.textContent ?? ''),
        )).some((text) => text.includes(TEMPLATE)),
      '模板列表出现新模板',
    );
    log('模板已保存', TEMPLATE);
    await click(page, 'templates-close');

    // ③ 建组 + 加入外部模板成员。
    await click(page, 'group-create');
    await page.waitForSelector('[data-testid="group-view"]');
    // xl 宽度下成员名单常驻，没有抽屉；窄屏才需要点「成员」。
    if (await page.$eval('[data-testid="group-members-toggle"]', node => node.checkVisibility())) {
      await click(page, 'group-members-toggle');
    }
    await page.waitForSelector('[data-testid="group-members"]');
    await click(page, 'member-add-open');
    await typeInto(page, 'member-name-input', MEMBER_NAME);
    await page.select('[data-testid="member-template-select"]', TEMPLATE);
    await click(page, 'member-add');
    const badgeSelector = '[data-testid^="member-external-badge-"]';
    await page.waitForSelector(badgeSelector, { timeout: 30000 });
    const memberId = await page.$eval(badgeSelector, (node) => {
      const value = node.getAttribute('data-testid') ?? '';
      return value.slice('member-external-badge-'.length);
    });
    log('外部成员', { memberId, badge: MEMBER_NAME });
    const ring = await page.$(`[data-testid="member-ring-${memberId}"]`);
    assert(ring === null, '外部成员卡不得画占用环');
    const cardText = await page.$eval(
      `[data-testid="member-name-${memberId}"]`,
      (node) => node.closest('li')?.textContent ?? '',
    );
    assert(cardText.includes('外部'), '成员卡必须有可读的「外部」徽标');
    // 2026-12-05 裁定：外部成员可担任群主（入口不得禁用）。
    await click(page, `member-edit-${memberId}`);
    const ownerButtonDisabled = await page.$eval(
      `[data-testid="member-set-owner-${memberId}"]`,
      (node) => node.disabled,
    );
    assert(!ownerButtonDisabled, '外部成员的「设为群主」入口不得禁用');
    await click(page, `member-edit-${memberId}`);
    // 成员卡截图（群聊标签 + 常驻成员名单）。
    await click(page, 'group-tab-chat');
    await page.waitForSelector('[data-testid="group-members"]');
    fs.mkdirSync(path.dirname(SHOT_CARD), { recursive: true });
    await page.screenshot({ path: SHOT_CARD, fullPage: true });
    log('成员卡截图', SHOT_CARD);

    // ④ 成员视图：外部说明（不是「没发过言」）。
    await click(page, 'group-tab-members');
    await click(page, `member-select-${memberId}`);
    await page.waitForSelector('[data-testid="member-external-note"]', {
      timeout: 20000,
    });
    const note = await page.$eval(
      '[data-testid="member-external-note"]',
      (node) => node.textContent ?? '',
    );
    log('成员视图说明', note);
    assert(note.includes('Codex 原生 thread'), '成员视图必须显示核心给的外部说明');
    assert(
      (await page.$('[data-testid="member-no-snapshot"]')) === null,
      '外部成员视图不得显示「没发过言」占位',
    );

    fs.mkdirSync(path.dirname(SHOT), { recursive: true });
    await page.screenshot({ path: SHOT, fullPage: true });
    log('截图', SHOT);
    console.log('外部成员 e2e：全部判据通过');
  } finally {
    try {
      await browser?.close();
    } catch {
      // 已关闭。
    }
    await core.stop();
  }
}

main().catch((error) => {
  console.error(error.stack ?? String(error));
  process.exit(1);
});
