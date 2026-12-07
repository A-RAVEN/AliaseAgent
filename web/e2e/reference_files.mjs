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
    const text = '[代码第 1800 行](<月报 代码.ts#L1800>) · [核查清单](简报.md) · [缺失文件](moved.txt)';
    insertMessageRow(db,{id:'u',seq:1,sessionId:'ref',role:'user',content:'请复核这份简报'});
    insertMessageRow(db,{id:'a',seq:2,sessionId:'ref',role:'assistant',content:text});
  } finally { db.close(); }

  browser = await puppeteer.launch({executablePath:findEdge(),headless:true,defaultViewport:{width:1280,height:800}});
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  await page.goto(core.url);
  await page.locator('[data-session-id="ref"]').click();
  const message = '[data-testid="assistant-message"]';
  const clickFile = async name => {
    const target = await page.waitForFunction((m, n) =>
      [...document.querySelectorAll(m + ' .file-reference')].find(e => e.textContent === n && !e.disabled),
      {}, message, name);
    await target.asElement().click();
  };
  const panel = '.reference-preview';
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
  assert.deepEqual(errors, []);
  console.log('PASS · 真核心代码行定位、横向滚动、窄屏文档、缺失文件及草稿焦点恢复');
} finally {
  await browser?.close();
  await core.stop();
}
