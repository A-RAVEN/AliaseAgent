// 并行反应 live 的**真实页面**截图脚本（change `group-parallel-reactions` 任务 5.1）。
//
// 用途：在 live 测试发起的并行链运行期间，用无头 Edge 打开真实 web 页面，找到指定的组，
// 等到**至少两名成员同时显示运行中**时截图（视觉验收材料：两张成员卡绿点 + 「正在反应…」
// 可读文本 + 头部点名）。不发送任何消息（只读驱动），不影响被观察的链。
//
// 用法：
//   node e2e/group_parallel_shot.mjs \
//     --coreUrl=http://127.0.0.1:64521 \
//     --groupTitle="并行 live 组" \
//     --shotPath=../test/live_visual/group_parallel_live.png \
//     --waitMs=60000
//
// 末行输出 JSON 摘要（供 live 测试断言 maxRunning / 截图字节数）。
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
const GROUP_TITLE = arg('groupTitle', '并行 live 组');
const SHOT_PATH = path.resolve(
  ROOT,
  arg('shotPath', path.join('..', 'test', 'live_visual', 'group_parallel_live.png')),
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
  // 按标题点开目标组（真实路由：kind=group ⇒ 组视图）。
  const clicked = await page.evaluate((title) => {
    const rows = [...document.querySelectorAll('[data-testid="session-row"]')];
    const target = rows.find((row) => row.textContent?.includes(title));
    if (!target) return false;
    target.click();
    return true;
  }, GROUP_TITLE);
  if (!clicked) throw new Error(`会话列表里找不到组「${GROUP_TITLE}」`);
  await page.waitForSelector('[data-testid="group-view"]', { timeout: 30000 });

  const parallelEnabled = await page.$eval(
    '[data-testid="parallel-toggle"]',
    (element) => element.checked,
  );
  log('并行反应开关', parallelEnabled);

  // 等至少两名成员同时运行（D7 的多成员运行态）；超时也截一张（报告里如实写 maxRunning）。
  let maxRunning = 0;
  let header = '';
  const deadline = Date.now() + WAIT_MS;
  let captured = false;
  while (Date.now() < deadline) {
    const state = await page.evaluate(() => {
      const dots = [...document.querySelectorAll('[data-testid^="member-status-"]')];
      return {
        running: dots.filter((node) => node.getAttribute('data-state') === 'running').length,
        total: dots.length,
        header:
          document.querySelector('[data-testid="reaction-active"]')?.textContent ?? '',
        streamingLabels: [...document.querySelectorAll('[data-testid^="member-streaming-"]')]
          .map((node) => node.textContent ?? ''),
      };
    });
    if (state.running > maxRunning) maxRunning = state.running;
    if (state.header.length > 0) header = state.header;
    if (state.running >= 2) {
      log('运行中的成员数', state.running);
      log('头部反应指示', state.header);
      log('「正在反应…」文本', state.streamingLabels);
      // 等一帧脉冲动画可见再截。
      await new Promise((resolve) => setTimeout(resolve, 400));
      fs.mkdirSync(path.dirname(SHOT_PATH), { recursive: true });
      await page.screenshot({ path: SHOT_PATH, fullPage: false });
      captured = true;
      break;
    }
    await new Promise((resolve) => setTimeout(resolve, 120));
  }
  if (!captured) {
    log('未捕获到两名成员同时在跑，仍截图记录当前状态', { maxRunning });
    fs.mkdirSync(path.dirname(SHOT_PATH), { recursive: true });
    await page.screenshot({ path: SHOT_PATH, fullPage: false });
  }
  const bytes = fs.statSync(SHOT_PATH).size;
  log('截图', `${SHOT_PATH}（${bytes} bytes）`);
  await browser.close();
  console.log(
    `\n[group_parallel_shot] ${JSON.stringify({
      coreUrl: CORE_URL,
      groupTitle: GROUP_TITLE,
      parallelEnabled,
      maxRunning,
      header,
      captured,
      shotPath: SHOT_PATH,
      shotBytes: bytes,
    })}`,
  );
}

main().catch((error) => {
  console.error(`[group_parallel_shot][FAIL] ${error?.message ?? error}`);
  process.exit(1);
});
