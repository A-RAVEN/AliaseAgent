import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { assert, REPO_ROOT, waitFor } from './real_core.mjs';

assert(process.env.REFERENCE_DEV_ACCEPTANCE === '1', 'Explicit opt-in to real dev providers required');
const endpoint = new URL(process.env.REFERENCE_DEV_CDP ?? 'http://127.0.0.1:19176');
assert(endpoint.protocol === 'http:' && endpoint.hostname === '127.0.0.1', 'Use a loopback CDP endpoint');
const browser = await puppeteer.connect({browserURL: endpoint.origin, defaultViewport: null});
const page = (await browser.pages()).find((page) => page.url() === 'http://127.0.0.1:16706/');
assert(page, 'Open the dev shell on port 16706 before running');
assert(process.env.REFERENCE_DEV_REPLAY !== '1' || process.env.REFERENCE_DEV_GROUP, 'Replay requires an existing test group ID');
const profile = await page.evaluate(() => new Promise((resolve, reject) => {
  const socket = new WebSocket('ws://127.0.0.1:16706/ws');
  socket.onerror = reject;
  socket.onopen = () => socket.send(JSON.stringify({jsonrpc:'2.0', id:1, method:'core.ping'}));
  socket.onmessage = ({data}) => {
    const message = JSON.parse(data);
    if (message.id === 1) { socket.close(); resolve(message.result?.profile); }
  };
}));
assert(profile === 'dev', 'Development profile required');

const evidence = path.join(REPO_ROOT, 'openspec', 'changes', 'archive', '2026-12-07-add-chat-reference-preview', 'evidence');
const fixture = path.join(REPO_ROOT, 'web', 'e2e', 'fixtures', 'reference-dev');
fs.mkdirSync(evidence, {recursive:true});
fs.mkdirSync(fixture, {recursive: true});
const md = '验收 摘要.md';
const html = '月度 图表.html';
const missing = '缺失 报告.md';
const relative = (file) => './' + path.relative(REPO_ROOT, path.join(fixture, file)).replaceAll('\\', '/');
const target = (file) => relative(file).split('/').map(encodeURIComponent).join('/');
const mark = '引用预览开发验收';
const url = 'https://example.com/research/%E5%BC%95%E7%94%A8/%E5%8F%82%E8%80%83?period=2026-12';
const body = [
  '**引用预览验收 · 月度调研**',
  '[来源说明](https://example.com/reference) · ' + url,
  '[' + md + '](' + target(md) + ') · [' + html + '](' + target(html) + ') · [' + missing + '](' + target(missing) + ')',
].join('\n\n');
fs.writeFileSync(path.join(fixture, md), '# 月度调研摘要\n\n**有效样本** 30 条。\n\n- 一月 12 条\n- 二月 18 条\n');
fs.writeFileSync(path.join(fixture, html), `<!doctype html><meta charset="utf-8"><style>body{font:18px system-ui;color:#162735;margin:2rem}button{padding:.45em .8em}svg{max-width:100%;height:auto}rect{fill:#23856d}output{display:block;margin:1rem 0}</style><h1>月度调研 · 有效样本</h1><button type="button" id="jan">一月</button> <button type="button" id="feb">二月</button><p id="summary">一月 · 12 条</p><svg aria-label="有效样本条形图" viewBox="0 0 250 85"><rect id="bar" x="0" y="10" width="120" height="52" rx="6"/></svg><script>const show=(name,count)=>{document.getElementById('summary').textContent=name+' · '+count+' 条';document.getElementById('bar').setAttribute('width',count*10)};document.getElementById('jan').onclick=()=>show('一月',12);document.getElementById('feb').onclick=()=>show('二月',18)</script>`);

const id = (value) => '[data-testid="' + value + '"]';
const click = (selector) => page.locator(selector).click();
const fill = async (selector, text) => {
  await page.locator(selector).fill(text);
  await page.evaluate((selector) => {
    const el = document.querySelector(selector);
    // WebView2 insertion updates the DOM but can miss React's textarea change.
    if (el instanceof HTMLTextAreaElement) {
      el._valueTracker?.setValue('');
      el.dispatchEvent(new Event('input', {bubbles:true}));
    }
  }, selector);
  await page.waitForFunction((selector, text) => {
    const el = document.querySelector(selector);
    return el && Object.keys(el).some((key) => key.startsWith('__reactProps') && el[key].value === text);
  }, {timeout:5000}, selector, text);
};
const shot = (name) => page.screenshot({path: path.join(evidence, name + '.png')});
const close = async () => { await click('[aria-label="关闭预览"]'); await page.waitForSelector('.reference-preview', {hidden:true}); };
const visible = (selector) => page.$eval(selector, (element) => !!element.getClientRects().length).catch(() => false);
const select = async (selector, value) => {
  const node = await page.waitForSelector(selector, {visible:true});
  const match = await node.evaluate((element, value) => [...element.options].find((option) =>
    option.value === value || option.textContent.trim() === value)?.value, value);
  assert(match, 'Missing option ' + value);
  await node.select(match);
};
async function workspace(testId) {
  await click(id(testId));
  await page.waitForSelector(id('folder-picker-loading'), {hidden:true});
  await fill(id('folder-picker-path'), REPO_ROOT);
  await click(id('folder-picker-go'));
  await page.waitForFunction((selector, root) => document.querySelector(selector)?.title === root, {}, id('folder-picker-path'), REPO_ROOT);
  await click(id('folder-picker-confirm'));
  await page.waitForSelector(id('folder-picker-dialog'), {hidden:true});
}
const fileSelector = (file) => '.file-reference[title=' + JSON.stringify(relative(file)) + ']';
const activeSession = () => page.$eval(id('session-row') + '[aria-current=true]', (node) => node.dataset.sessionId).catch(() => null);
const newActiveSession = async (previous) => {
  await waitFor(async () => {
    const active = await activeSession();
    return active && active !== previous;
  }, 'Newly created session selected');
  return activeSession();
};
const openSession = (session) => click(id('session-row') + '[data-session-id=' + JSON.stringify(session) + ']');
const groupReply = (author) => page.waitForFunction((author, md) => [...document.querySelectorAll('[data-testid="timeline-member-message"]')].some((row) =>
  row.querySelector('[data-testid="bubble-name"]')?.textContent === author &&
  [...row.querySelectorAll('button.file-reference')].some((button) => button.textContent === md && !button.disabled)), {timeout:150000}, author, md);
const reference = async (file, root = '') => {
  const selector = root + fileSelector(file) + ':enabled';
  await page.waitForSelector(selector, {visible:true});
  const handle = await page.evaluateHandle((selector) => {
    const nodes = [...document.querySelectorAll(selector)].filter(el => el.getClientRects().length > 0);
    const node = nodes.at(-1);
    node.scrollIntoView({block:'center'});
    return node;
  }, selector);
  const node = handle.asElement();
  const before = await node.evaluate((el) => el.getBoundingClientRect().top);
  await page.evaluate(selector => [...document.querySelectorAll(selector)].filter(el => el.getClientRects().length > 0).at(-1).click(), selector);
  await page.waitForSelector('.reference-preview', {visible:true});
  return {node, before};
};
const openMarkdown = async (name, root) => {
  const {node, before} = await reference(md, root);
  await page.waitForSelector('.reference-preview h1', {visible:true});
  assert(await page.$eval('.reference-preview h1', (el) => el.textContent) === '月度调研摘要', 'Markdown heading missing');
  await shot(name);
  await close();
  const after = await node.evaluate((el) => ({top:el.getBoundingClientRect().top, focused:el === document.activeElement}));
  assert(after.focused && Math.abs(after.top - before) < 2, 'Preview did not restore reading position and focus');
};
async function chartFrame() {
  const report = await (await page.waitForSelector('iframe[title="HTML 交互预览"]')).contentFrame();
  await report.waitForSelector('#summary', {visible:true});
  return report;
}
const chartText = (report) => report.$eval('#summary', (node) => node.textContent);
const prompt = (run) => mark + ' ' + run + '。请直接逐字回复下面三段 Markdown（从粗体标题开始，保留完整链接，勿加代码围栏，勿读取或修改文件）。\n\n' + body;

const rows = {};
let stage = '创建群聊';
try {
  await page.reload({waitUntil:'domcontentloaded'});
  const viewport = await page.createCDPSession();
  await viewport.send('Emulation.setDeviceMetricsOverride', {width:1380,height:900,deviceScaleFactor:1,mobile:false});
  let gateway;
  let codex;
  if (!process.env.REFERENCE_DEV_GROUP) {
    const previous = await activeSession();
    await click(id('group-create'));
    await page.waitForSelector(id('group-view'), {visible:true});
    rows.group = await newActiveSession(previous);
    if (await visible(id('group-members-toggle'))) await click(id('group-members-toggle'));
    await workspace('group-workspace-edit');
    async function add(name, template) {
      await click(id('member-add-open'));
      await fill(id('member-name-input'), name);
      await select(id('member-template-select'), template);
      await click(id('member-add'));
      await page.waitForFunction((name) => [...document.querySelectorAll('[data-testid^="member-name-"]')].some(el => el.textContent === name), {}, name);
      return page.$$eval('[data-testid^="member-name-"]', (nodes, name) => nodes.find(el => el.textContent === name).dataset.testid.slice('member-name-'.length), name);
    }
    gateway = await add('验收网关', process.env.REFERENCE_GATEWAY_TEMPLATE ?? 'general');
    codex = await add('验收 Codex', process.env.REFERENCE_CODEX_TEMPLATE ?? 'Codex读稿员·工具库');
    if (await visible(id('group-members-close'))) await click(id('group-members-close'));
  } else {
    rows.group = process.env.REFERENCE_DEV_GROUP;
    await openSession(rows.group);
    await page.waitForSelector(id('group-input'), {visible:true});
    const speakers = await page.$$eval(id('speaker-select') + ' option', options => Object.fromEntries(options.map(el => [el.text, el.value])));
    gateway = speakers['验收网关'];
    codex = speakers['验收 Codex'];
  }
  const reply = async (member, author, run) => {
    await select(id('speaker-select'), member);
    await fill(id('group-input'), prompt(run));
    await click(id('group-send'));
    await groupReply(author);
    await page.waitForFunction((selector) => document.querySelector(selector)?.disabled, {timeout:150000}, id('group-cancel'));
  };

  stage = '真实网关群回复与预览';
  if (!process.env.REFERENCE_DEV_GROUP) await reply(gateway, '验收网关', '群网关');
  await groupReply('验收网关');
  const groupRoot = id('timeline-member-message') + ':not(:has(button[title="打开图片"] img)) ';
  const anchors = await page.$$eval(groupRoot + '.chat-markdown a', (nodes) => nodes.map((el) => [el.textContent, el.href]));
  assert(anchors.some(([label, href]) => label === '来源说明' && href === 'https://example.com/reference') &&
    anchors.some(([label, href]) => label === 'example.com' && href === url), 'Short URL did not preserve href');
  await page.evaluate((selector) => [...document.querySelectorAll(selector)].at(-1).scrollIntoView({block:'center'}), groupRoot + fileSelector(md));
  await shot('4.2-group-short-labels');
  await openMarkdown('4.2-group-markdown', groupRoot);
  await reference(missing, groupRoot);
  const failure = await page.waitForSelector('.reference-preview [role=alert]', {visible:true});
  assert((await failure.evaluate(el => el.textContent)).includes('文件不存在'), 'Missing file feedback changed');
  await shot('4.2-group-failure');
  await close();

  stage = '独立 HTML 月份切换和重置';
  await reference(html, groupRoot);
  let chart = await chartFrame();
  assert(await chartText(chart) === '一月 · 12 条', 'Initial month did not render');
  await shot('4.3-html-january');
  await chart.click('#feb');
  await waitFor(async () => await chartText(chart) === '二月 · 18 条', 'February chart');
  await shot('4.3-html-february');
  await close();
  await reference(html, groupRoot);
  chart = await chartFrame();
  assert(await chartText(chart) === '一月 · 12 条', 'Reopened HTML did not reset');
  await shot('4.3-html-reset');
  await close();

  if (process.env.REFERENCE_DEV_REPLAY !== '1') {
    stage = '真实 Codex 群回复及成员历史';
    await reply(codex, '验收 Codex', '群 Codex');
    await click(id('group-tab-members'));
    await click(id('member-select-' + codex));
    await openMarkdown('4.1-group-member-view', id('member-view') + ' ');
    await click(id('group-tab-chat'));

    for (const [provider, template] of [
      ['gateway', process.env.REFERENCE_GATEWAY_TEMPLATE ?? 'general'],
      ['codex', process.env.REFERENCE_CODEX_TEMPLATE ?? 'Codex读稿员·工具库'],
    ]) {
      stage = '单聊 ' + provider;
      const previous = await activeSession();
      await click(id('session-create'));
      await page.waitForSelector(id('composer'), {visible:true});
      rows[provider] = await newActiveSession(previous);
      await select(id('composer-template-select'), template);
      await workspace('workspace-edit');
      await fill(id('composer'), prompt(provider));
      await click(id('send'));
      await page.waitForSelector(id('composer-stop'), {hidden:true,timeout:150000});
      const answers = id('assistant-message') + ' ';
      await page.waitForSelector(answers + fileSelector(md) + ':enabled', {timeout:150000});
      await openMarkdown('4.1-single-' + provider, answers);
    }
    stage = '重新载入已保存的历史';
    await page.reload({waitUntil:'domcontentloaded'});
    await openSession(rows.group);
    await groupReply('验收 Codex');
    await openMarkdown('4.1-group-history', id('timeline-member-message') + ' ');
  }
  console.log(JSON.stringify(rows));
} catch (error) {
  console.error('Stopped at', stage, JSON.stringify(rows));
  throw error;
} finally {
  await browser.disconnect();
}
