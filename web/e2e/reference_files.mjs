// Exercise real file reads, long code positioning and narrow-screen chat history.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { findEdge, insertMessageRow, insertSessionRow, openTempDb, startRealCore } from './real_core.mjs';

const core = await startRealCore({tempPrefix:'aliasagent-reference-e2e-'});
let browser;
try {
  const workspace = path.join(core.configDir, 'workspace');
  fs.mkdirSync(workspace, {recursive:true});
  fs.writeFileSync(path.join(workspace, '月报 代码.ts'), Array.from({length:2200}, (_, i) =>
    'const metric' + i + ' = ' + JSON.stringify('月度统计'.repeat(50)) + ';').join('\n'));
  fs.writeFileSync(path.join(workspace, '简报.md'), '# 核查清单\n\n- 核实发布日期\n- 复查来源');
  const db = await openTempDb(core.dbPath);
  try {
    insertSessionRow(db,{id:'ref',title:'交付复核'});
    insertSessionRow(db,{id:'group',title:'面板验收',kind:'group'});
    insertMessageRow(db,{id:'group-file',seq:1,sessionId:'group',role:'user',content:'[核查清单](简报.md)'});
    insertSessionRow(db,{id:'history',title:'长会话'});
    for (let seq = 1; seq <= 60; seq++) {
      insertMessageRow(db,{id:'history-' + seq, seq,sessionId:'history',role:seq % 2 ? 'user' : 'assistant',
        content:'历史 ' + seq + ' ' + '布局测试文字。'.repeat(90)});
    }
    const text = '[代码第 1800 行](<月报 代码.ts#L1800>) · [核查清单](简报.md) · [缺失文件](moved.txt)';
    insertMessageRow(db,{id:'u',seq:1,sessionId:'ref',role:'user',content:'请复核这份简报'});
    insertMessageRow(db,{id:'a',seq:2,sessionId:'ref',role:'assistant',content:text});
  } finally { db.close(); }

  browser = process.env.PANEL_TEST_WEBVIEW_CDP
    ? await puppeteer.connect({browserURL:process.env.PANEL_TEST_WEBVIEW_CDP})
    : await puppeteer.launch({executablePath:findEdge(),headless:true,ignoreDefaultArgs:['--hide-scrollbars'],defaultViewport:{width:1280,height:800}});
  const page = process.env.PANEL_TEST_WEBVIEW_CDP ? (await browser.pages())[0] : await browser.newPage();
  await page.setViewport({width:1280,height:800});
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  await page.goto(core.url);
  await page.locator('[data-session-id="history"]').click();
  const message = '[data-testid="assistant-message"]';
  const clickFile = async name => {
    await page.locator(message + ' .file-reference::-p-text(' + name + ')').click();
  };
  const panel = '.reference-preview';

  const handle = name => '[data-testid="resize-' + name + '"]';
  const width = selector => page.$eval(selector, el => el.getBoundingClientRect().width);
  const key = async (name, direction) => {
    await page.focus(handle(name));
    await page.keyboard.press(direction);
  };
  const list = '[data-testid="message-list"]';
  await page.waitForFunction(s => document.querySelector(s)?.scrollTop > 1000, {}, list);
  await page.$eval(list, el => { el.scrollTop -= 1800; });
  const visibleRow = () => page.$eval(list, el => {
    const top = el.getBoundingClientRect().top + 48;
    return [...el.querySelectorAll('[data-index]')].find(row =>
      row.getBoundingClientRect().top <= top && row.getBoundingClientRect().bottom > top)?.dataset.index;
  });
  const anchor = await visibleRow();
  assert.ok(anchor);
  const sidebar = '[data-testid="session-sidebar"]';
  const original = await width(sidebar);
  await key('sessions','ArrowRight');
  assert.equal(await width(sidebar), original + 16);
  await page.waitForFunction(() => document.querySelector('[data-testid="resize-sessions"]').getAttribute('aria-valuenow') ===
    String(document.querySelector('[data-testid="session-sidebar"]').offsetWidth));
  assert.equal(await visibleRow(), anchor, '调整宽度应保留当前阅读的发言');
  await page.locator('[data-session-id="ref"]').click();
  await page.locator('[data-testid="composer"]').fill('待办：稍后继续');
  await clickFile('代码第 1800 行');
  assert(await page.evaluate(() => {
    const layout = document.querySelector('.reference-layout');
    return layout.firstElementChild.getBoundingClientRect().right <=
      layout.querySelector('.reference-preview').getBoundingClientRect().left + 1;
  }), '宽屏预览应与聊天并排');
  await page.waitForFunction(() => {
    const line = document.querySelector('.code-line[data-selected="true"]');
    const viewport = document.querySelector('.reference-code');
    if (!line || !viewport) return false;
    const r = line.getBoundingClientRect(), clip = viewport.getBoundingClientRect();
    return line.textContent.includes('metric1799') && r.top >= clip.top && r.bottom <= clip.bottom
      && viewport.scrollWidth > viewport.clientWidth && document.querySelectorAll('.code-line').length < 200;
  });
  const previewWidth = await width(panel);
  await key('preview','ArrowLeft');
  assert.ok(Math.abs(await width(panel) - (previewWidth + 16)) < 1);
  const code = '.reference-code';
  assert.notEqual(await page.$eval(code, el => getComputedStyle(el).scrollbarColor), 'auto');
  const rail = await page.$eval(code, el => {
    const rect = el.getBoundingClientRect();
    const thickness = el.offsetHeight - el.clientHeight;
    return {x:rect.left + thickness + 12, y:rect.bottom - thickness / 2, thickness};
  });
  assert.ok(rail.thickness > 0, '横向滚动条占用可操作的轨道');
  const beforeScroll = await width(panel);
  await page.mouse.move(rail.x, rail.y);
  await page.mouse.down();
  await page.mouse.move(rail.x + 60, rail.y,{steps:6});
  await page.mouse.up();
  await page.waitForFunction(() => document.querySelector('.reference-code').scrollLeft > 0);
  assert.equal(await width(panel),beforeScroll);
  const media = await page.createCDPSession();
  await media.send('Emulation.setEmulatedMedia', {features:[{name:'forced-colors',value:'active'}]});
  assert.equal(await page.$eval(code, el => getComputedStyle(el).scrollbarColor), 'auto');
  await media.send('Emulation.setEmulatedMedia', {features:[]});
  assert.ok(await page.$eval('.code-line[data-selected=true]', row => {
    const scroll = row.closest('.reference-code').getBoundingClientRect();
    const rect = row.getBoundingClientRect();
    return rect.top >= scroll.top && rect.bottom <= scroll.bottom;
  }));
  await page.setViewport({width:970,height:800});
  for (let i = 0; i < 9; i++) await key('sessions','ArrowRight');
  await page.waitForSelector('.reference-layout[data-preview-overlay]');
  assert.equal(await width(handle('preview')),0);
  await page.setViewport({width:1280,height:800});
  await page.waitForSelector(handle('preview'),{visible:true});
  await page.click(handle('sessions'), {count:2});
  await key('sessions','ArrowRight');
  await page.keyboard.press('Escape');
  await page.waitForSelector(panel,{hidden:true});
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), '代码第 1800 行');
  await page.setViewport({width:680,height:800});
  await clickFile('核查清单');
  await page.waitForSelector(panel + ' h1');
  assert.equal(await page.$eval(panel, el => el.offsetWidth), 680);
  if (process.env.REFERENCE_SCREENSHOTS) {
    fs.mkdirSync(process.env.REFERENCE_SCREENSHOTS, {recursive:true});
    await page.screenshot({path:path.join(process.env.REFERENCE_SCREENSHOTS, 'narrow-markdown.png')});
  }
  await page.locator('[aria-label="关闭预览"]').click();
  await clickFile('缺失文件');
  await page.waitForSelector(panel + ' [role="alert"]');
  assert.match(await page.$eval(panel, el => el.innerText), /不存在|已移动|找不到/);
  await page.keyboard.press('Escape');
  assert.equal(await page.$eval('[data-testid="composer"]', el => el.value), '待办：稍后继续');
  await page.setViewport({width:1400,height:800});
  await page.locator('[data-session-id="group"]').click();
  const members = '#group-members';
  await page.waitForSelector(members,{visible:true});
  const initialMembers = await width(members);
  await key('members','ArrowLeft');
  assert.equal(await width(members), initialMembers + 16);
  await page.locator('.file-reference::-p-text(核查清单)').click();
  await page.waitForSelector(panel + ' h1');
  assert.equal(await width(members),0);
  assert.equal(await width(handle('members')),0);
  const previousPreview = await width(panel);
  await key('preview','ArrowRight');
  assert.equal(await width(panel),previousPreview - 16);
  await page.keyboard.press('Escape');
  await page.waitForSelector(members,{visible:true});
  assert.equal(await width(members),initialMembers + 16);
  await page.reload();
  await page.locator('[data-session-id="group"]').click();
  await page.waitForSelector(members,{visible:true});
  assert.equal(await width(sidebar), original + 16);
  assert.equal(await width(members), initialMembers + 16);
  await page.click(handle('sessions'), {count:2});
  assert.equal(await width(sidebar),original);
  assert.equal(await width(members),initialMembers + 16);
  const divider = await (await page.$(handle('members'))).boundingBox();
  await page.mouse.move(divider.x + divider.width / 2, divider.y + 40);
  await page.mouse.down();
  await page.mouse.move(10, divider.y + 40, {steps:5});
  await page.mouse.up();
  const largest = await width(members);
  assert.equal(largest, Number(await page.$eval(handle('members'),el => el.getAttribute('aria-valuemax'))));
  await page.setViewport({width:960,height:800});
  assert.equal(await width(handle('members')),0);
  await page.setViewport({width:1400,height:800});
  assert.equal(await width(members),largest);
  assert.deepEqual(errors, []);
  console.log('PASS · 真核心长会话、独立栏宽与窄屏恢复、代码行定位、实际滚动条与强制颜色、草稿与焦点恢复');
} finally {
  if (process.env.PANEL_TEST_WEBVIEW_CDP) browser?.disconnect();
  else await browser?.close();
  await core.stop();
}
