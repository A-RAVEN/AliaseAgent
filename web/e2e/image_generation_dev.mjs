// Live GUI acceptance. Use a dedicated dev data root and a local Magpie gateway.
import fs from 'node:fs/promises';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { assert, findEdge, REPO_ROOT } from './real_core.mjs';

const url = new URL(process.env.IMAGE_DEV_URL ?? '');
assert(process.env.IMAGE_DEV_ACCEPTANCE === '1' && url.protocol === 'http:' &&
  url.hostname === '127.0.0.1' && !['16705', '16706'].includes(url.port),
  'Start a dedicated development core on a separate loopback port before running paid acceptance');
const stage = process.argv[2];
const dest = process.env.IMAGE_EVIDENCE_DIR ?? path.join(REPO_ROOT, 'build/image-generation-evidence');
const imageModel = 'qwen-token-plan/qwen-image-3.0-pro';
const gateway = '生图验收·网关';
const external = '生图验收·Codex';
const browser = await puppeteer.launch({ executablePath: findEdge(), headless: true,
  defaultViewport: { width: 1520, height: 1050 } });
const page = await browser.newPage();
const id = name => `[data-testid="${name}"]`;
const exact = (tag, text) => `::-p-xpath(//${tag}[normalize-space(.)=${JSON.stringify(text)}])`;
const label = text => `::-p-xpath(//label[normalize-space(text())=${JSON.stringify(text)}]/select)`;
const click = selector => page.locator(selector).click();
const fill = (selector, value) => page.locator(selector).fill(value);
const shown = selector => page.waitForSelector(selector, { visible: true });
const gone = selector => page.waitForSelector(selector, { hidden: true });
const shot = name => page.screenshot({ path: path.join(dest, name + '.png') });
const select = async (selector, text) => {
  const node = await shown(selector);
  await page.waitForFunction((n,t) => [...n.options].some(o => o.label === t), {}, node, text);
  await node.select(await node.evaluate((n,t) => [...n.options].find(o => o.label === t).value, text));
};
async function setup() {
  await shown(id('wizard'));
  await fill(id('wizard-provider-name'), 'magpie');
  await fill(id('wizard-base-url'), 'http://127.0.0.1:3425');
  // This local test gateway accepts a placeholder key.
  await fill(id('wizard-api-key'), 'local');
  await click(id('wizard-next'));
  await select(id('wizard-model-select'), await page.waitForSelector(id('wizard-model-select')).then(n =>
    n.evaluate(s => [...s.options].find(o => o.value === 'deepseek/deepseek-v4-pro')?.label ?? s.options[0].label)));
  await click(id('wizard-start'));
  await gone(id('wizard'));
  await click(id('global-settings-button'));
  await click(id('global-settings-item-providers'));
  await click(id('provider-probe'));
  await page.waitForFunction(() => document.querySelector('[data-testid="provider-row"]')?.innerText.includes('个模型'));
  await click(exact('summary','全局工具设置 · 图片生成'));
  await select(label('生图模型'), imageModel + ' · magpie');
  await click(exact('button','保存默认模型'));
  await page.waitForFunction(model => document.body.innerText.includes('当前：magpie / ' + model), {}, imageModel);
  await shot('01-provider');
  await click(id('providers-close'));
  await click(id('global-settings-button'));
  await click(id('global-settings-item-templates'));
  for (const [name, provider] of [[gateway,'magpie'],[external,'本地 Codex']]) {
    await click(id('template-add'));
    await fill(id('template-form-name'), name);
    await select(id('template-form-provider'), provider);
    await fill(id('template-form-model'), provider === 'magpie' ? 'deepseek/deepseek-v4-pro' : '');
    await fill(id('template-form-system-prompt'), '需要制作图片时请调用 AliasAgent 的 generate_image 工具。根据用户要求用工具返回的 attachment_id 分享图片，勿编造 ID。');
    await fill('[aria-label="搜索工具名称或用途"]','generate_image');
    const toggle = await shown(id('template-tool-generate_image'));
    if (!await toggle.evaluate(e => e.checked)) await toggle.click();
    if (provider === '本地 Codex') {
      await select(label('生图模型'), imageModel + ' · magpie');
      await shot('02-codex-template');
    }
    await click(id('template-form-save'));
    await gone(id('template-form-save'));
  }
  await click(id('templates-close'));
}

async function single() {
  await click(id('session-create'));
  await shown(id('composer-template-select'));
  await page.select(id('composer-template-select'), gateway);
  await page.waitForFunction((s, value) => document.querySelector(s)?.value === value, {}, id('composer-template-select'), gateway);
  await fill(id('composer'), '请用 generate_image 生成一张单聊验收用的小插画：一只戴黄围巾的企鹅，蓝色背景。不需要第二张。');
  await click(id('send'));
  await page.waitForSelector('img[alt="生成的图片"]', { timeout: 300000 });
  await shot('03-single');
}

const memberId = name => page.$$eval('[data-testid^="member-name-"]', (nodes,n) =>
  nodes.find(e => e.innerText.includes(n))?.dataset.testid.slice('member-name-'.length), name);
async function group() {
  await click(id('group-create'));
  await shown(id('group-view'));
  if (await page.$eval(id('group-members-toggle'),e=>e.getClientRects().length>0)) await click(id('group-members-toggle'));
  for (const [name,template] of [['主编','general'],['美术',external]]) {
    await click(id('member-add-open'));
    await fill(id('member-name-input'), name);
    await select(id('member-template-select'),template);
    await click(id('member-add'));
    await page.waitForFunction(n=>[...document.querySelectorAll('[data-testid^="member-name-"]')].some(e=>e.innerText.includes(n)),{},name);
  }
  const owner = await memberId('主编');
  await click(id('member-edit-'+owner));
  await click(id('member-set-owner-'+owner));
  await page.waitForFunction(()=>document.querySelector('[data-testid="group-owner"]')?.innerText.includes('主编'));
  await submitTwoImages();
}
async function sendGroupText(text) {
  await shown(id('group-input'));
  await click(id('group-input'));
  await page.keyboard.sendCharacter(text);
  await page.waitForFunction((selector,text) => document.querySelector(selector)?.value === text, {}, id('group-input'),text);
  await page.keyboard.press('Enter');
  await page.waitForFunction((s, expected) => [...document.querySelectorAll(s)].some(
    bubble => bubble.textContent.includes(expected)), {timeout:20000}, id('timeline-user-message'), text);
}
async function submitTwoImages() {
  await page.select(id('speaker-select'), await memberId('美术'));
  await sendGroupText('请用 AliasAgent 的 generate_image 制作两张简单的海报草图。先生成 A 黄色太阳，取得它的 ID 后再生成 B 蓝色月亮。用 group_react 只发这两张图片，message 设为空，attachment_ids 填两个真实 ID。不要额外生成图片。');
  await page.waitForFunction(s => [...document.querySelectorAll(s)].some(row=>row.querySelector('[data-testid="bubble-name"]')?.textContent==='美术' && row.querySelectorAll('button[title="打开图片"] img').length===2),
    {timeout:540000},id('timeline-member-message'));
  await shot('04-group-images');
}
async function inline() {
  await click('[data-testid="session-row"][data-kind="group"]');
  await shown(id('group-view'));
  const artist = await memberId('美术');
  await page.waitForFunction(selector => document.querySelector(selector)?.disabled, { timeout: 180000 }, id('group-cancel'));
  await page.select(id('speaker-select'), artist);
  await sendGroupText('复用你刚才生成的两张图，不要再次调用生图。请按“方案 A”→太阳图→“方案 B”→月亮图→“对比结论”的顺序写一条公开点评。在 message 中用 ![太阳](attachment:实际ID) 和 ![月亮](attachment:实际ID) 把图放到对应文字后，并把这两个 ID 都列入 attachment_ids。');
  await verifyLayout();
}
async function verifyLayout() {
  const artist = await memberId('美术');
  const actualOrder = (selector) => {
    return [...document.querySelectorAll(selector)].some(row => {
      const author = row.querySelector('[data-testid="bubble-name"]');
      if (author && author.textContent !== '美术') return false;
      const root = row.querySelector('.markdown-body') ?? row;
      const pieces = [];
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
      while (walker.nextNode()) {
        const n = walker.currentNode;
        if (n.nodeType === Node.TEXT_NODE) pieces.push(n.textContent);
        else if (n.tagName === 'IMG' && n.closest('button[title="打开图片"]')) pieces.push('§');
      }
      return /方案\s*A[^§]*§[^§]*方案\s*B[^§]*§[^§]*(对比|结论)/s.test(pieces.join(''));
    });
  };
  await page.waitForFunction(actualOrder,{timeout:240000},id('timeline-member-message'));
  await page.$$eval(id('timeline-member-message'),rows => rows.findLast(row=>
    row.querySelector('[data-testid="bubble-name"]')?.textContent==='美术' &&
    row.querySelectorAll('button[title="打开图片"] img').length===2 && row.textContent.includes('方案'))?.scrollIntoView({block:'center'}));
  await shot('05-group-inline');
  await page.reload();
  if (!await page.$(id('group-view'))) await click('[data-testid="session-row"][data-kind="group"]');
  await click(id('group-tab-members'));
  await click(id('member-select-'+artist));
  await page.waitForFunction(actualOrder,{timeout:60000},'[aria-label="已分享的图片"] > .markdown-body');
  await page.$$eval('[aria-label="已分享的图片"] > .markdown-body', rows=>rows.at(-1)?.scrollIntoView({block:'center'}));
  await shot('06-member-replay');
}
try {
  await fs.mkdir(dest,{recursive:true});
  const cdp = await page.createCDPSession();
  await cdp.send('Network.enable');
  let profile;
  cdp.on('Network.webSocketFrameReceived',({response})=>{
    try { const r=JSON.parse(response.payloadData).result; if(r?.service && r.profile) profile=r.profile; } catch { /* not JSON */ }
  });
  await page.goto(url.href);
  await new Promise((resolve,reject)=>{
    const timer=setInterval(()=>{if(profile){clearInterval(timer); clearTimeout(deadline);resolve();}},100);
    const deadline=setTimeout(()=>{clearInterval(timer);reject(Error('core.ping not received'));},30000);
  });
  assert(profile==='dev','Development profile required');
  async function readSharedImage() {
    const groupId = process.env.IMAGE_READ_GROUP;
    const ref = process.env.IMAGE_READ_ID;
    assert(/^[a-f0-9-]{36}$/.test(groupId) && /^img_[a-f0-9-]{36}$/.test(ref), 'Expected existing group and attachment IDs');
    await click(`[data-testid="session-row"][data-session-id="${groupId}"]`);
    await shown(id('group-view'));
    await page.select(id('speaker-select'), await memberId('美术'));
    const rows = id('timeline-member-message');
    const before = await page.$$eval(rows, nodes => nodes.length);
    await sendGroupText(`请美术显式调用 AliasAgent 的 read_image，path 填 attachment:${ref}。根据实际读到的图片，用一句话描述其构图和色彩。不要调用生图。其他成员请 pass。`);
    await page.waitForFunction((s,n) => [...document.querySelectorAll(s)].slice(n).some(row =>
      row.querySelector('[data-testid="bubble-name"]')?.textContent === '美术'), {timeout:180000}, rows, before);
    await page.$$eval(rows, nodes => nodes.at(-1)?.scrollIntoView({block:'center'}));
    await shot('10-group-read-image');
  }
  const stages = {setup,single,group,inline,'read-shared':readSharedImage,replay:async()=>{
    await click('[data-testid="session-row"][data-kind="group"]');
    await shown(id('group-view'));
    await verifyLayout();
  },private:async()=>{
    await click('[data-testid="session-row"][data-kind="group"]');
    await shown(id('group-view'));
    const artist = await memberId('美术');
    await click(id('group-tab-members'));
    await click(id('member-select-'+artist));
    const image = await page.waitForSelector('[data-testid="member-private-section"] img[alt="生成的图片"]',{timeout:90000});
    await image.evaluate(el=>el.scrollIntoView({block:'center'}));
    await shot('04-member-private');
  },'empty-group':async()=>{
    await click('[data-testid="session-row"][data-kind="group"]');
    await shown(id('timeline-empty'));
    await submitTwoImages();
  },reuse: async () => {
    await click('[data-testid="session-row"][data-kind="single"][title*="generate_image"]');
    await click('button[title="打开图片"]');
    await click(exact('button','添加到下一条消息'));
    await shown(id('pending-image'));
    await shot('07-single-reuse');
  }};
  assert(Object.hasOwn(stages,stage),'Specify an acceptance stage');
  await stages[stage]();
  console.log('通过',stage);
} catch (error) {
  // Snapshot the current error; never dump transport frames or credentials.
  await shot('debug-'+stage);
  console.error('阶段失败',stage, error.message, (await page.$eval('body',e=>e.innerText)).slice(-1250));
  process.exitCode=1;
} finally { await browser.close(); }
