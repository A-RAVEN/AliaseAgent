import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { assert, findEdge, REPO_ROOT, waitFor } from './real_core.mjs';

// Opt-in development acceptance against a running core with actual providers.
const url = new URL(process.env.SCENARIO_DEV_URL ?? 'http://127.0.0.1:16706');
assert(process.env.SCENARIO_DEV_ACCEPTANCE === '1', 'Set SCENARIO_DEV_ACCEPTANCE=1 to run the live development acceptance');
assert(url.protocol === 'http:' && url.hostname === '127.0.0.1' && url.port !== '16705', 'Use a local development UI URL');
const dest = path.join(REPO_ROOT, 'openspec', 'changes', 'archive', '2026-12-11-add-scenario-prompt-library', 'evidence');
fs.mkdirSync(dest, { recursive: true });
const browserUrl = process.env.SCENARIO_NATIVE_BROWSER_URL ? new URL(process.env.SCENARIO_NATIVE_BROWSER_URL) : null;
assert(!browserUrl || (browserUrl.protocol === 'http:' && browserUrl.hostname === '127.0.0.1'), 'Use a local CDP endpoint');
const browser = browserUrl
  ? await puppeteer.connect({ browserURL: browserUrl.origin, defaultViewport: null })
  : await puppeteer.launch({ executablePath: findEdge(), headless: true, defaultViewport: { width: 1450, height: 1050 } });
const page = browserUrl
  ? (await browser.pages()).find((candidate) => candidate.url().startsWith(url.origin + '/'))
  : await browser.newPage();
if (!page) {
  await browser.disconnect();
  throw new Error('No existing development WebView2 page found');
}
const prefix = 'GUI开发验收 ' + new Date().toISOString();
const cdp = await page.createCDPSession();
await cdp.send('Network.enable');
let profile;
cdp.on('Network.webSocketFrameReceived', ({ response }) => {
  try {
    const result = JSON.parse(response.payloadData).result;
    if (result?.service && result?.profile) profile = result.profile;
  } catch {
    // Frames other than a core.ping result carry no profile information.
  }
});
let stage = '连接';
const id = (value) => `[data-testid="${value}"]`;
const exact = (tag, value) => `::-p-xpath(//${tag}[normalize-space(.)=${JSON.stringify(value)}])`;
const click = async (selector) => { const node = await page.waitForSelector(selector, { visible: true }); await node.click(); };
const button = (value) => click(exact('button', value));
const label = (value, tag) => `::-p-xpath(//label[normalize-space(text())=${JSON.stringify(value)}]/${tag})`;
const fill = async (selector, value) => { await page.locator(selector).fill(value); };
const selectLabel = async (selector, text) => {
  const node = await page.waitForSelector(selector, { visible: true });
  await page.waitForFunction((select, label) => Array.from(select.options).some((option) => option.textContent.trim() === label), {}, node, text);
  const value = await node.evaluate((select, label) => Array.from(select.options).find((option) => option.textContent.trim() === label)?.value, text);
  if (!value) throw new Error('找不到选项 ' + text);
  await node.select(value);
};
const waitText = (selector, value, timeout = 30000) => page.waitForFunction(
  (selector, value) => document.querySelector(selector)?.innerText.includes(value),
  { timeout }, selector, value,
);
const shot = (name) => page.screenshot({ path: path.join(dest, '4.1-' + name + '.png') });
const templatesPage = async () => { await click(id('global-settings-button')); await click(id('global-settings-item-templates')); await page.waitForSelector(id('template-row')); };
const workspace = async (name) => {
  await click(id(name));
  await fill(id('folder-picker-path'), REPO_ROOT);
  await click(id('folder-picker-go'));
  await page.waitForFunction((selector, root) => document.querySelector(selector)?.value === root, {}, id('folder-picker-path'), REPO_ROOT);
  await click(id('folder-picker-confirm'));
  await page.waitForSelector(id('folder-picker-dialog'), { hidden: true });
};
const memberId = async (name) => {
  await waitText(id('group-members-list'), name);
  return page.$$eval('[data-testid^="member-name-"]', (nodes, name) => nodes.find((n) => n.innerText.includes(name))?.dataset.testid.slice('member-name-'.length), name);
};
const waitMemberReply = (member, expectedText, timeout) => page.waitForFunction((member, expectedText) =>
  [...document.querySelectorAll('[data-testid="timeline-member-message"]')].some((row) =>
    row.querySelector('[data-testid="bubble-name"]')?.innerText === member &&
    row.querySelector('[data-testid="bubble"]')?.innerText.includes(expectedText)), { timeout }, member, expectedText);

const prompt = async (systemMarker, screenshot) => {
  await fill(label('本次专属说明', 'textarea'), systemMarker);
  await button('调整本次场景组合');
  await selectLabel(label('组合场景', 'select'), prefix);
  await button('查看');
  await button('选用角色卡');
  await button('预览提示词');
  await page.waitForFunction((marker) => [...document.querySelectorAll('pre')].some((pre) => pre.innerText.includes(marker)), {}, systemMarker);
  await page.evaluate((marker) => {
    Array.from(document.querySelectorAll('pre'))
      .find((pre) => pre.innerText.includes(marker))?.scrollIntoView({ block: 'center' });
  }, systemMarker);
  await shot(screenshot);
};

async function runNativeFollowups() {
  stage = 'WebView2 单聊只读复核';
  await click(`${id('session-row')}[title^="请使用 read_file"]`);
  await page.waitForSelector(id('tool-group-toggle'));
  const previousSingleTools = (await page.$$(id('tool-group-toggle'))).length;
  await fill(id('composer'), '请再次调用 read_file 读取 README.md 第 1 行，只在聊天里回复“一次复查完成”和原始标题，不创建或修改文件。');
  await click(id('send'));
  await page.waitForFunction((count) => document.querySelectorAll('[data-testid="tool-group-toggle"]').length > count,
    { timeout: 120000 }, previousSingleTools);
  await page.waitForSelector(id('composer-stop'), { hidden: true, timeout: 120000 });
  const groups = await page.$$(id('tool-group-toggle'));
  await groups.at(-1).click();
  await page.waitForFunction(() => {
    const recent = [...document.querySelectorAll('[data-testid="tool-group"]')].at(-1);
    return [...(recent?.querySelectorAll('[data-testid="tool-card"]') ?? [])]
      .some((card) => card.innerText.includes('read_file') && card.innerText.includes('完成'));
  }, { timeout: 30000 });
  await waitText('main', '一次复查完成');
  await shot('native-single');

  stage = 'WebView2 群聊只读复核';
  await click(`${id('session-row')}[title^="请和我修订一句样稿初稿"]`);
  await page.waitForSelector(id('group-input'));
  await page.select(id('speaker-select'), '');
  const marker = '原生复核';
  const workers = await page.$$eval(id('speaker-select') + ' option',
    (nodes) => nodes.find((option) => option.textContent === 'Codex 执行者')?.value);
  assert(workers, 'Codex member missing');
  const workerActivity = `${id('group-member-activity')}[data-member-id="${workers}"]`;
  const previousGroupTools = (await page.$$(workerActivity)).length;
  await fill(id('group-input'), '继续按主编的公开分工。Codex 执行者，请用 read_file 只读复查根目录 README.md 第 1 行并在群里回复“原生复核”和原始标题。不要创建或修改文件。');
  await click(id('group-send'));
  await waitMemberReply('Codex 执行者', marker, 140000);
  await page.waitForFunction((selector, count) => document.querySelectorAll(selector).length > count,
    { timeout: 30000 }, workerActivity, previousGroupTools);
  const recent = (await page.$$(workerActivity)).at(-1);
  await (await recent.$(id('group-member-activity-toggle'))).click();
  const result = await recent.$eval('[data-testid="group-member-activity-call"][data-status="done"]', (el) => el.innerText);
  assert(result.includes('read_file'), 'Codex follow-up did not complete read_file');
  await recent.evaluate((el) => el.scrollIntoView({ block: 'center' }));
  await shot('native-group');
}

async function run() {
  if (!browserUrl) await page.goto(url.href, { waitUntil: 'domcontentloaded' });
  await waitFor(() => profile !== undefined, 'observed the UI core.ping profile', 40000);
  assert(profile === 'dev', 'Development profile required, received: ' + profile);
  await page.waitForFunction(() => [...document.querySelectorAll('button')].some((el) => el.innerText === '配置新建' && !el.disabled));
  if (browserUrl) return runNativeFollowups();
  stage = '发现实际模板';
  await templatesPage();
  const available = await page.$$eval(id('template-row'), (rows) => rows.map((r) => ({ name: r.dataset.name, info: r.innerText })));
  const gateway = process.env.SCENARIO_GATEWAY_TEMPLATE ?? available.find((row) => row.name === 'general' && !row.info.includes('本地 Codex'))?.name;
  const codex = process.env.SCENARIO_CODEX_TEMPLATE ?? available.find((row) => row.name === 'Codex读稿员·工具库')?.name
    ?? available.find((row) => row.info.includes('本地 Codex'))?.name;
  if (!gateway || !codex) throw new Error('找不到实际网关或本地 Codex 模板');
  stage = '创建场景和角色卡';
  await button('场景素材库');
  await fill(label('新场景名称', 'input'), prefix);
  await button('创建场景');
  await button('新建素材');
  await fill(label('名称', 'textarea'), '稿件验收角色');
  await fill(label('用途摘要', 'textarea'), '核对真实文件和交付记录');
  await fill(label('Markdown 正文', 'textarea'), '阅读 README.md 获取标题。引用文件中的真实标题，提交一条可核对的中文记录。');
  await fill(label('所需能力（每行一项）', 'textarea'), 'read_file');
  await button('保存素材');
  await waitText('section[aria-label="场景素材库"]', '稿件验收角色');
  await shot('role');
  await button('关闭');
  await click(id('templates-close'));

  stage = '单聊配置与工具调用';
  await button('配置新建');
  await selectLabel(label('Agent 模板', 'select'), gateway);
  await fill(label('本次共用说明', 'textarea'), '交付请引用原文中的实际标题。');
  await prompt('单聊专属要求：确认工具读取后，回复标题和简短摘要。', 'single-preview');
  await button('创建');
  await page.waitForSelector('section[aria-label="配置新会话"]', { hidden: true, timeout: 15000 });
  await workspace('workspace-edit');
  await fill(id('composer'), '请使用 read_file 读取当前仓库的 README.md，核对第一行标题并说明项目用途。');
  await click(id('send'));
  await click(id('tool-group-toggle'));
  await page.waitForFunction(() => [...document.querySelectorAll('[data-testid="tool-card"]')]
    .some((card) => card.innerText.includes('read_file') && card.innerText.includes('完成')), { timeout: 90000 });
  await page.waitForSelector(id('composer-stop'), { hidden: true, timeout: 90000 });
  await shot('single-tool');

  stage = '群组、成员逐人预览与群主';
  await button('配置新建');
  await selectLabel(label('会话类型', 'select'), '群聊');
  await fill(label('群公告', 'textarea'), '交付约定：引用 README.md 原文标题，在群里公开提交。只读文件，不修改。');
  await button('创建');
  await page.waitForSelector(id('group-view'), { visible: true });
  if (await page.$eval(id('group-members-toggle'), (el) => el.getClientRects().length > 0)) await click(id('group-members-toggle'));
  await workspace('group-workspace-edit');
  const add = async (name, template, note, screenshot) => {
    await click(id('member-add-open'));
    await fill(id('member-name-input'), name);
    await selectLabel(id('member-template-select'), template);
    await button('配置成员提示词');
    await prompt(note, screenshot);
    await click(id('member-add'));
    return memberId(name);
  };
  const owner = await add('网关主编', gateway, '主编专属要求：和用户修订样稿。请明确写出 Codex 执行者的公开分工。仅使用只读工具。', 'owner-preview');
  const worker = await add('Codex 执行者', codex, '执行者专属要求：按主编公开分工读取 README.md，并通过群聊提交核对记录。', 'worker-preview');
  await click(id('member-edit-' + owner));
  await click(id('member-set-owner-' + owner));
  await waitText(id('group-owner'), '网关主编');
  if (await page.$eval(id('group-members-close'), (el) => el.getClientRects().length > 0)) await click(id('group-members-close'));
  if (!await page.$eval(id('reactions-toggle'), (field) => field.checked)) await click(id('reactions-toggle'));
  await shot('appointed-owner');

  stage = '群聊真实工作';
  await page.select(id('speaker-select'), owner);
  await fill(id('group-input'), '请和我修订样稿“这是一个聊天项目”。只用只读工具核对 README.md，公开提交修订句、实际标题，并在群里交代 Codex 执行者独立复核的分工。不创建或修改文件。');
  await click(id('group-send'));
  await waitMemberReply('网关主编', 'AliasAgent', 140000);
  await page.waitForFunction((selector) => document.querySelector(selector)?.disabled, {}, id('group-cancel'));

  await page.select(id('speaker-select'), '');
  await fill(id('group-input'), '请按主编的公开分工继续。Codex 执行者，请使用 read_file 独立读取仓库根目录 README.md 并公开提交第 1 行原文。只在群里回复，不创建或修改文件。');
  await click(id('group-send'));
  await waitText(id('group-owner-routing'), 'Codex 执行者', 90000);
  await shot('group-routing');
  await waitMemberReply('Codex 执行者', '# AliasAgent', 180000);
  const workerTools = `[data-member-id="${worker}"] ${id('group-member-activity-toggle')}`;
  await click(workerTools);
  await waitText(`[data-member-id="${worker}"]`, 'read_file');
  await shot('group-conversation');

  await click(id('group-tab-members'));
  for (const [memberId, marker, otherMarker, screenshot] of [
    [owner, '主编专属要求', '执行者专属要求', 'owner-saved'],
    [worker, '执行者专属要求', '主编专属要求', 'worker-saved'],
  ]) {
    await click(id('member-select-' + memberId));
    await click(exact('summary', '已保存的提示词'));
    await waitText(id('member-view'), marker);
    await waitText(id('member-view'), '交付约定');
    assert(!(await page.$eval(id('member-view'), (view, other) => view.innerText.includes(other), otherMarker)), 'Private instructions appeared under the wrong recipient');
    await shot(screenshot);
  }
}

try {
  await run();
} catch (error) {
  console.error('失败阶段', stage, error.message);
  if (profile === 'dev') {
    console.error('界面末尾', await page.evaluate(() => document.body.innerText.slice(-1600)));
    await shot('error');
  }
  process.exitCode = 1;
} finally {
  if (browserUrl) await browser.disconnect();
  else await browser.close();
}
