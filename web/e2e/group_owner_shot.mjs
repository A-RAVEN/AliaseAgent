// 群主路由 live 的**真实页面**截图脚本（change `group-smart-routing` 任务 5.1 / 5.2）。
//
// 用途：在 live 测试跑完一条真实路由链之后，用无头 Edge 打开真实 web 页面，找到指定的组，
// 等**群主路由指示**出现（「群主路由：…」）再截图；同时核对群主徽标是否在该成员卡上。
// 只读驱动（不发送任何消息），不影响被观察的状态。
//
// 用法：
//   node e2e/group_owner_shot.mjs \
//     --coreUrl=http://127.0.0.1:64521 \
//     --groupTitle="群主 live 组" \
//     --ownerMemberId=<成员 id> \
//     --expectRouting="群主路由：" \
//     --shotPath=../test/live_visual/group_owner_live.png \
//     --waitMs=60000
//
// 末行输出 JSON 摘要（供 live 测试断言截图字节数与徽标/路由文本）。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');

function arg(name, fallback) {
  const prefix = `--${name}=`;
  const hit = process.argv.find((entry) => entry.startsWith(prefix));
  if (hit) return hit.slice(prefix.length);
  return process.env[name.toUpperCase()] ?? fallback;
}

const CORE_URL = arg('coreUrl', 'http://127.0.0.1:64521').replace(/\/+$/, '');
const GROUP_TITLE = arg('groupTitle', '群主 live 组');
const OWNER_MEMBER_ID = arg('ownerMemberId', '');
const EXPECT_ROUTING = arg('expectRouting', '群主路由：');
const SHOT_PATH = path.resolve(
  ROOT,
  arg('shotPath', path.join('..', 'test', 'live_visual', 'group_owner_live.png')),
);
const WAIT_MS = Number.parseInt(arg('waitMs', '60000'), 10);

function log(label, value) {
  console.log(`  [${label}] ${typeof value === 'string' ? value : JSON.stringify(value)}`);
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

async function main() {
  const edge = findEdge();
  if (!edge) throw new Error('找不到 msedge.exe：设置 EDGE_PATH');
  const browser = await puppeteer.launch({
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
  await page.setViewport({ width: 1440, height: 960 });
  await page.goto(`${CORE_URL}/`, { waitUntil: 'domcontentloaded', timeout: 30000 });
  await page.waitForSelector('[data-testid="session-list"]', { timeout: 30000 });
  // 会话行是**异步**渲染的（`session.list` 回来后才出现）：轮询等目标行，不假定
  // `session-list` 一出现行就在。
  let clicked = false;
  const rowDeadline = Date.now() + 20000;
  while (!clicked && Date.now() < rowDeadline) {
    clicked = await page.evaluate((title) => {
      const rows = [...document.querySelectorAll('[data-testid="session-row"]')];
      const target = rows.find((row) => row.textContent?.includes(title));
      if (!target) return false;
      target.click();
      return true;
    }, GROUP_TITLE);
    if (!clicked) await new Promise((resolve) => setTimeout(resolve, 150));
  }
  if (!clicked) {
    const titles = await page.evaluate(() =>
      [...document.querySelectorAll('[data-testid="session-row"]')].map((row) =>
        (row.textContent ?? '').trim(),
      ),
    );
    throw new Error(
      `会话列表里找不到组「${GROUP_TITLE}」；实际行=${JSON.stringify(titles)}`,
    );
  }
  // 可能本来就已经停在组视图（单会话自动打开）：两种路径都等到 group-view 出现。
  await page.waitForSelector('[data-testid="group-view"]', { timeout: 30000 });

  const ownerText = await page
    .$eval('[data-testid="group-owner"]', (element) => element.textContent?.trim() ?? '')
    .catch(() => '');
  const badgeSelector = OWNER_MEMBER_ID
    ? `[data-testid="member-owner-badge-${OWNER_MEMBER_ID}"]`
    : null;
  const hasBadge =
    badgeSelector === null ? null : (await page.$(badgeSelector)) !== null;

  let routingText = '';
  const deadline = Date.now() + WAIT_MS;
  while (Date.now() < deadline) {
    routingText = await page
      .$eval(
        '[data-testid="group-owner-routing"]',
        (element) => element.textContent?.trim() ?? '',
      )
      .catch(() => '');
    if (routingText.includes(EXPECT_ROUTING)) break;
    await new Promise((resolve) => setTimeout(resolve, 150));
  }
  log('组设置区群主', ownerText);
  log('群主徽标存在', hasBadge);
  log('群主路由指示', routingText);
  if (!routingText.includes(EXPECT_ROUTING)) {
    throw new Error(`群主路由指示没有出现「${EXPECT_ROUTING}」：实测「${routingText}」`);
  }
  // 等一帧动画 / 字体落定再截。
  await new Promise((resolve) => setTimeout(resolve, 300));
  fs.mkdirSync(path.dirname(SHOT_PATH), { recursive: true });
  await page.screenshot({ path: SHOT_PATH, fullPage: false });
  const bytes = fs.statSync(SHOT_PATH).size;
  log('截图', `${SHOT_PATH}（${bytes} bytes）`);
  await browser.close();
  console.log(
    `\n[group_owner_shot] ${JSON.stringify({
      coreUrl: CORE_URL,
      groupTitle: GROUP_TITLE,
      ownerText,
      hasBadge,
      routingText,
      shotPath: SHOT_PATH,
      shotBytes: bytes,
    })}`,
  );
}

main().catch((error) => {
  console.error(`[group_owner_shot][FAIL] ${error?.message ?? error}`);
  process.exit(1);
});
