// This fixture forwards only between loopback sockets. The parent owns the
// temporary core, its database and the simulated cpolar endpoint.
import tls from 'node:tls';
import net from 'node:net';
import { readFileSync, existsSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createInterface } from 'node:readline';
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer-core';
import { findEdge } from './real_core.mjs';

const [desktop, fixtureRoot, group, member] = process.argv.slice(2);
const root = path.normalize(fixtureRoot);
const bundledOpenSSL = path.join(process.env.ProgramFiles ?? '', 'Git/usr/bin/openssl.exe');
const ssl = existsSync(bundledOpenSSL) ? bundledOpenSSL : 'openssl';
execFileSync(ssl, ['req','-x509','-newkey','rsa:2048','-nodes','-days','1',
  '-subj','/CN=localhost','-keyout','fixture.key','-out','fixture.crt'], { cwd:root,stdio:'ignore' });
const upstreamPort = new Promise(resolve => {
  const lines = createInterface({input:process.stdin});
  lines.once('line', line => { resolve(Number(line)); lines.close(); });
});
const front = tls.createServer({
  key:readFileSync(path.join(root,'fixture.key')),cert:readFileSync(path.join(root,'fixture.crt')),
}, async client => {
  const upstream = net.connect(await upstreamPort,'127.0.0.1');
  client.on('error',()=>upstream.destroy()); upstream.on('error',()=>client.destroy());
  client.on('close',()=>upstream.destroy()); upstream.on('close',()=>client.destroy());
  client.pipe(upstream).pipe(client);
});
await new Promise(resolve=>front.listen(0,'127.0.0.1',resolve));
const origin = 'https://127.0.0.1:'+front.address().port;
console.log(origin);
const browser = await puppeteer.launch({executablePath:findEdge(),headless:true,
  acceptInsecureCerts:true,args:['--no-proxy-server']});
try {
  const pc = await browser.newPage();
  await pc.setViewport({width:1366,height:850});
  await pc.goto(desktop);
  await pc.locator('::-p-text(移动访问)').click();
  await pc.locator('::-p-text(开启远程访问)').click();
  await pc.locator('::-p-text(生成二维码)').click();
  await pc.waitForSelector('figure svg');
  const invitation = await pc.$eval('figure a', a=>a.href);
  await pc.locator('::-p-text(关闭面板)').click();
  await pc.locator(`[data-session-id="${group}"]`).click();
  await pc.locator('[data-testid=group-input]').fill('Unsent desktop draft');
  const phone = await browser.createBrowserContext();
  const page = await phone.newPage();
  const debug = [];
  const cdp=await page.createCDPSession();
  await cdp.send('Network.enable');
  cdp.on('Network.webSocketFrameSent',({response})=>{
    const m=JSON.parse(response.payloadData);if(m.method)debug.push(m.method);
  });
  cdp.on('Network.webSocketFrameReceived',({response})=>{
    const m=JSON.parse(response.payloadData);if(m.error)debug.push(m.error.message);
  });
  await page.setViewport({width:390,height:844,isMobile:true,hasTouch:true});
  const blocked = await page.goto(origin+'/generated-image');
  assert.equal(blocked.status(),401);
  await page.goto(origin+'/pair');
  await page.goto(invitation);
  await page.waitForSelector('[data-testid=session-create]');
  assert.equal(page.url(),origin+'/');
  assert.equal(await page.$('[data-testid=global-settings-button]'),null);
  await page.locator('[data-testid=session-create]').click();
  await page.waitForSelector('[data-testid=composer]:enabled',{visible:true});
  const created = await pc.waitForSelector('[data-session-id][data-kind=single]',{timeout:5000});
  const singleId = await created.evaluate(row => row.dataset.sessionId);
  const selector = await page.$('[data-testid=composer-template-select]');
  if (selector && (await selector.evaluate(s=>s.value))!=='general') {
    await selector.select('general');
    await page.waitForFunction(()=>document.querySelector('[data-testid=composer-template-select]')?.value==='general');
  }
  await page.locator('[data-testid=composer]').fill('Mobile browser acceptance');
  await page.waitForFunction(()=>!document.querySelector('[data-testid=send]')?.disabled);
  await page.click('[data-testid=send]');
  try { await page.waitForFunction(()=>document.body.innerText.includes('Mobile browser reply'),{timeout:12000}); }
  catch {throw new Error('Fixture chat did not finish: '+debug.slice(-35).join(', ')+'; '+(await page.$eval('body',body=>body.innerText)).slice(-1200));}
  await page.waitForFunction(()=>document.body.innerText.includes('read_file') || document.body.innerText.includes('调用'));
  await page.waitForSelector('[data-testid=phone-context-button]', {visible:true, timeout:6000});
  assert.equal(await page.$('[data-testid=context-snapshot]'), null);
  const draft = '留在输入框里的草稿';
  await page.locator('[data-testid=composer]').fill(draft);
  for (const [width,height] of [[360,520],[390,844]]) {
    await page.setViewport({width,height,isMobile:true,hasTouch:true});
    const bounds = await page.evaluate(() => {
      const rect = name => document.querySelector(`[data-testid="${name}"]`).getBoundingClientRect();
      return { messages:rect('message-list').height, end:rect('message-list').bottom,
        composer:rect('composer').top, button:rect('phone-context-button').height };
    });
    assert.ok(bounds.messages > 100 && bounds.end <= bounds.composer && bounds.button >= 40, JSON.stringify(bounds));
    await page.locator('[data-testid=phone-context-button]').click();
    await page.waitForSelector('[aria-label="上下文用量"] [data-testid=context-snapshot]',{visible:true});
    assert.equal(await page.$eval('[data-testid=composer]',field=>!!field.closest('[inert]')),true);
    if (width===360) await page.goBack();
    else await page.locator('.phone-back').click();
    await page.waitForFunction(()=>!document.querySelector('[data-testid=context-snapshot]'));
    assert.equal(await page.$eval('[data-testid=composer]',field=>field.value),draft);
  }
  await page.setViewport({width:800,height:700,isMobile:true,hasTouch:true});
  await page.waitForSelector('[data-testid=context-snapshot]',{visible:true});
  assert.equal(await page.$('[data-testid=phone-context-button]'),null);
  await page.setViewport({width:390,height:844,isMobile:true,hasTouch:true});
  await page.waitForSelector('[data-testid=phone-context-button]',{visible:true});
  assert.equal(await page.$('[data-testid=context-snapshot]'),null);
  await pc.waitForFunction(id => document.querySelector(`[data-session-id="${id}"]`)?.textContent.includes('Mobile browser acceptance'), {timeout:5000}, singleId);
  assert.equal(await pc.$eval('[aria-current=true][data-session-id]', row => row.dataset.sessionId), group);
  assert.equal(await pc.$eval('[data-testid=group-input]', field => field.value), 'Unsent desktop draft');
  await page.reload();
  await page.waitForSelector('[data-session-id]');
  await pc.locator('[data-testid=group-create]').click();
  await page.waitForFunction(first => [...document.querySelectorAll('[data-kind=group]')].some(row => row.dataset.sessionId !== first), {timeout:5000}, group);
  await page.locator(`[data-session-id="${group}"]`).click();
  await page.waitForSelector('[data-testid=speaker-select]',{visible:true});
  await pc.locator(`[data-session-id="${group}"]`).click();
  await page.locator('[data-testid=phone-group-details]').click();
  const owner = '[data-testid=group-owner-select]';
  const workspace = '[data-testid=group-workspace-path]';
  await page.waitForSelector(owner,{visible:true});
  await page.select(owner,member);
  await pc.waitForFunction((selector,id)=>document.querySelector(selector)?.value===id,{},owner,member);
  const evidence = process.env.ALIASAGENT_GROUP_GUI_EVIDENCE;
  if (evidence) {
    mkdirSync(evidence,{recursive:true});
    await pc.screenshot({path:path.join(evidence,'group-details-desktop.png')});
    await page.screenshot({path:path.join(evidence,'group-details-phone.png')});
  }
  await pc.select(owner,'');
  await page.waitForFunction(selector=>document.querySelector(selector)?.value==='',{},owner);
  const project = path.join(root,'group-project');
  await page.locator('[data-testid=group-workspace-edit]').click();
  await page.locator('[data-testid=folder-picker-entry][data-name=group-project]').click();
  await page.waitForFunction(dir=>document.querySelector('[data-testid=folder-picker-path]')?.value===dir,{},project);
  await page.locator('[data-testid=folder-picker-confirm]').click();
  await pc.waitForFunction((selector,dir)=>document.querySelector(selector)?.title===dir,{},workspace,project);
  await pc.reload();
  await pc.locator(`[data-session-id="${group}"]`).click();
  await pc.waitForFunction((selector,dir)=>document.querySelector(selector)?.title===dir,{},workspace,project);
  await pc.locator('[data-testid=group-workspace-edit]').click();
  await pc.locator('[data-testid=folder-picker-up]').click();
  await pc.waitForFunction(dir=>document.querySelector('[data-testid=folder-picker-path]')?.value===dir,{},root);
  await pc.locator('[data-testid=folder-picker-confirm]').click();
  await page.waitForFunction((selector,dir)=>document.querySelector(selector)?.title===dir,{},workspace,root);
  await page.locator('[data-testid=group-members-close]').click();
  await page.waitForSelector('[data-testid=group-input]',{visible:true});
  await page.select('[data-testid=speaker-select]',member);
  await page.locator('[data-testid=group-input]').fill('Group mobile acceptance');
  await page.locator('[data-testid=group-send]').click();
  try {await page.locator('::-p-text(测试报告)').setTimeout(12000).click();}
  catch {throw new Error('Fixture group did not render report: '+debug.slice(-25).join(', ')+'; '+(await page.$eval('body',body=>body.innerText)).slice(-1200));}
  await page.waitForFunction(()=>document.body.innerText.includes('MOBILE_PREVIEW_OK'));
  await cdp.send('Network.deleteCookies',{name:'__Host-aa_session',url:origin+'/'});
  await page.setOfflineMode(true);
  await page.setOfflineMode(false);
  await page.goto(origin);
  try { await page.waitForSelector('[data-session-id]',{timeout:15000}); }
  catch { throw new Error('Bookmark recovery failed: '+new URL(page.url()).pathname+' '+(await page.$eval('body',body=>body.innerText)).slice(0,350)+' '+debug.slice(-12).join(', ')); }
  await pc.locator('::-p-text(移动访问)').click();
  await (await pc.waitForSelector('::-p-text(撤销)')).click();
  await page.waitForFunction(()=>location.pathname==='/pair' && document.body.innerText.includes('重新') ||
    location.pathname==='/pair' && document.body.innerText.includes('新二维码'));
  console.log('PASS desktop QR, phone pairing, desktop and mobile group owner and workspace changes, single and group sends, tool and file preview, bookmark, renewal, network return, live revocation');
} finally {
  await browser.close();
  front.close();
  process.stdin.destroy();
}
