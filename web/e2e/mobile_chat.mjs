// Production web bundle, an isolated PC core, and a real loopback WebSocket.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import puppeteer from 'puppeteer-core';
import { findEdge, insertSessionRow, insertMemberRow, insertMessageRow, openTempDb, REPO_ROOT, Rpc, startRealCore } from './real_core.mjs';

const core = await startRealCore({ tempPrefix: 'aliasagent-mobile-chat-' });
const evidence = process.env.MOBILE_CHAT_EVIDENCE;
const data = id => '[data-testid="' + id + '"]';
const longResult = '路线记录。'.repeat(12000) + '结束标志';
const toolCall = {id:'coast-read', toolName:'read_file', status:'done', input:{path:'采风记录.txt'}, result:longResult};
const imageId = 'img_12345678-1234-4234-a234-123456789012';
const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aOc8AAAAASUVORK5CYII=','base64');
// GeneratedImageStore names its owner folder with UUID v5 (URL namespace).
const hash = createHash('sha1').update(Buffer.from('6ba7b8119dad11d180b400c04fd430c8','hex')).update(JSON.stringify(['group','lin'])).digest();
hash[6]=(hash[6]&15)|80; hash[8]=(hash[8]&63)|128;
const owner = hash.subarray(0,16).toString('hex').replace(/^(........)(....)(....)(....)(............)$/, '$1-$2-$3-$4-$5');
const imageDir = path.join(core.configDir,'generated-images',owner);
const uploadedImage = path.join(core.configDir, 'attachments', '路线照片.png');
let browser, rpc;
try {
  const ws = path.join(core.configDir, 'workspace');
  fs.mkdirSync(ws, {recursive:true});
  fs.mkdirSync(path.dirname(uploadedImage), {recursive:true});
  fs.writeFileSync(uploadedImage, pixel);
  fs.writeFileSync(path.join(ws, '海岸采风简报.md'), '# 海岸采风简报\n\n从潮间带出发，沿旧栈桥步行到白色灯塔。\n\n## 沿途观察点\n\n1. 潮间带，观察退潮后的小型潮池。\n2. 旧栈桥，记录港湾与海岸的交界。\n3. 日落前到达灯塔，留出返程时间。');
  const db = await openTempDb(core.dbPath);
  try {
    insertSessionRow(db,{id:'single',title:'沿途笔记'});
    insertSessionRow(db,{id:'group',title:'海岸采风组',kind:'group'});
    for(const [id,name] of [['lin','林舟'],['lan','小岚'],['qing','青禾']]) insertMemberRow(db,{id,groupId:'group',name});
    db.prepare('UPDATE sessions SET owner_member_id = ? WHERE id = ?').run('lin','group');
    const groupRow = (seq,role,content,extra={}) => insertMessageRow(db,{id:'g'+seq,seq,sessionId:'group',role,content,...extra});
    groupRow(1,'user','把这次海岸采风的路线整理成简报。');
    groupRow(2,'assistant','我来汇总路线，小岚核对观察点。',{author:'lin'});
    groupRow(3,'assistant','',{author:'lan',visibility:'private-to-author',toolCalls:[{...toolCall,runId:'coast-run'}]});
    db.prepare('INSERT INTO group_activities (id, group_id, member_id, run_id, process_id, call_id, tool_name, position, after_seq, status, control) VALUES (?,?,?,?,?,?,?,?,?,?,?)')
      .run('coast','group','lan','coast-run','test','coast-read','read_file',2,2,'done',0);
    groupRow(4,'assistant','三个观察点都核对好了，最后一段留给日落。',{author:'lan'});
    groupRow(5,'assistant','[海岸采风简报](海岸采风简报.md)',{author:'lin'});
    db.prepare('UPDATE messages SET attachments = ? WHERE id = ?').run(JSON.stringify([{id:imageId}]),'g5');
    insertMessageRow(db,{id:'s1',seq:1,sessionId:'single',role:'user',content:'帮我读一下路线记录。'});
    db.prepare('UPDATE messages SET attachments = ? WHERE id = ?').run(JSON.stringify([{path: uploadedImage}]), 's1');
    insertMessageRow(db,{id:'s2',seq:2,sessionId:'single',role:'assistant',content:'路线已核对。',toolCalls:[toolCall]});
  } finally { db.close(); }

  rpc = await Rpc.connect(core.wsUrl);
  const history = compact => rpc.request('message.query',{sessionId:'group',pageSize:30,compact});
  const full = await history(false), compact = await history(true);
  const bytes = value => Buffer.byteLength(JSON.stringify(value));
  assert.ok(bytes(compact) < bytes(full) / 5);
  const reduced = compact.messages.find(m=>m.id==='g3').toolCalls[0];
  const detailParams = {sessionId:'group',memberId:'lan',toolCallId:reduced.id,messageId:'g3',detailRef:reduced.detailRef};
  assert.equal((await rpc.request('tool.detail',detailParams)).result, longResult);
  await assert.rejects(rpc.request('tool.detail',{...detailParams,memberId:'lin'}));
  await assert.rejects(rpc.request('tool.detail',{...detailParams,memberId:undefined}));

  const edge = await puppeteer.launch({executablePath:findEdge(),headless:true});
  browser = edge;
  const errors = [];
  for(const width of [360,390,720,1280]) {
    const page = await browser.newPage();
    page.on('pageerror', e=>errors.push(String(e)));
    await page.setViewport({width,height:800,isMobile:width<640,hasTouch:width<640});
    const cdp = await page.createCDPSession();
    await cdp.send('Network.enable');
    const requests = [];
    const imageRequests = [];
    page.on('request', request => { if (new URL(request.url()).pathname==='/generated-image') imageRequests.push(request.url()); });
    cdp.on('Network.webSocketFrameSent',({response})=>{
      if(response.opcode===1) requests.push(JSON.parse(response.payloadData));
    });
    const shot = async name=>{
      if (!evidence) return;
      const dir = path.resolve(REPO_ROOT,evidence);
      fs.mkdirSync(dir,{recursive:true});
      await page.screenshot({path:path.join(dir,name+'.png')});
    };
    if (width < 640) await cdp.send('Network.emulateNetworkConditions',{
      offline:false, latency:200, downloadThroughput:128*1024, uploadThroughput:64*1024,
    });
    await page.goto(core.url);
    try {
      await page.locator('[data-session-id="group"]').click();
    } catch (error) {
      console.error({width,errors,body:await page.evaluate(()=>document.body.innerText.slice(0,1200)),methods:requests.map(r=>r.method)});
      throw error;
    }
    await page.waitForSelector(data('group-timeline'),{visible:true});
    await page.waitForSelector('.file-reference',{visible:true});
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
    if(width>=640) {
      assert.ok(await page.$eval(data('session-sidebar'), el=>el.offsetWidth>0));
      await page.close(); continue;
    }
    assert.equal(requests.some(r=>r.method==='tool.detail'||r.method==='reference.preview'),false);
    assert.equal(imageRequests.length,0);
    assert.ok(requests.some(r=>r.method==='message.query'&&r.params.compact));
    await page.type(data('group-input'),'记得带上地图');
    await shot('group-'+width);
    // Desktop Edge has no Android IME. Exercise a visualViewport resize here;
    // hardware Back with a real keyboard is a separate device acceptance item.
    const composerRect = await page.evaluate(() => {
      const viewport = window.visualViewport;
      const height = Math.round(viewport.height * 0.58);
      Object.defineProperty(viewport, 'height', {configurable:true, value:height});
      viewport.dispatchEvent(new Event('resize'));
      const textarea = document.querySelector('[data-testid="group-input"]');
      const bounds = textarea.getBoundingClientRect();
      delete viewport.height;
      viewport.dispatchEvent(new Event('resize'));
      return {bottom:bounds.bottom,height,draft:textarea.value};
    });
    assert.ok(composerRect.bottom <= composerRect.height+1);
    assert.equal(composerRect.draft,'记得带上地图');
    await page.locator('button::-p-text(查看图片 ·)').click();
    if(width===360) {
      await page.waitForSelector('button::-p-text(重试)',{visible:true});
      fs.mkdirSync(imageDir,{recursive:true});
      fs.writeFileSync(path.join(imageDir,imageId),pixel);
      await page.locator('button::-p-text(重试)').click();
    }
    await page.waitForSelector('button[title="打开图片"] img',{visible:true});
    assert.equal(imageRequests.length,width===360?2:1);
    await page.locator('button[title="打开图片"]').click();
    const generatedPreview = '[role="dialog"][aria-label="生成的图片"]';
    await page.waitForSelector(generatedPreview, {visible:true});
    assert.equal(await page.evaluate(() => window.dispatchEvent(
      new Event('aliasagent:back', {cancelable:true}))), false);
    await page.waitForSelector(generatedPreview, {hidden:true});
    await page.locator('.file-reference').click();
    await page.waitForSelector('.reference-preview h1',{visible:true});
    await shot('report-'+width);
    await page.goBack();
    await page.waitForSelector('.reference-preview',{hidden:true});
    assert.equal(await page.$eval(data('group-input'),el=>el.value),'记得带上地图');
    await page.locator(data('phone-group-details')).click();
    await page.waitForSelector('[data-phone-details=true]',{visible:true});
    await shot('details-'+width);
    await page.goBack();
    await page.locator('.phone-back').click();
    await page.locator('[data-session-id="single"]').click();
    await page.locator(data('user-message') + ' button::-p-text(查看图片 · 附件)').click();
    const thumbnail = data('attachment-thumbnail');
    await page.waitForSelector(thumbnail, {visible:true});
    const uploadedUrl = await page.$eval(thumbnail, node => node.src);
    await page.locator(thumbnail).click();
    const uploadPreview = '[role="dialog"][aria-label^="附件 "]';
    await page.waitForSelector(uploadPreview, {visible:true});
    assert.equal(await page.$eval(uploadPreview + ' img', node => node.src), uploadedUrl);
    await page.goBack();
    await page.waitForSelector(uploadPreview, {hidden:true});
    await page.waitForSelector(thumbnail, {visible:true});
    assert.equal(requests.filter(r=>r.method==='attachment.read' && r.params.path===uploadedImage).length,1);
    await page.locator(data('tool-group-toggle')).click();
    await page.locator(data('tool-card-toggle')).click();
    await page.waitForFunction(()=>document.body.innerText.includes('结束标志'));
    assert.equal(requests.filter(r=>r.method==='tool.detail').length,1);
    await page.close();
  }
  assert.deepEqual(errors,[]);
  console.log(JSON.stringify({groupPageBytes:bytes(full),compactGroupPageBytes:bytes(compact),widths:[360,390,720,1280],httpLatencyMs:200,downloadKiBps:128,uploadKiBps:64}));
} finally {
  await browser?.close();
  rpc?.close();
  await core.stop();
}
