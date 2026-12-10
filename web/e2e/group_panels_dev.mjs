import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { REPO_ROOT, Rpc, waitFor } from './real_core.mjs';

// Opt-in. Mutations go through the development GUI. RPC reads only verify
// the profile, saved snapshot, and actual model input without logging prompts.
assert.equal(process.env.GROUP_PANELS_DEV, '1');
const root = 'http://127.0.0.1:16706';
const rpc = await Rpc.connect(root.replace('http:', 'ws:') + '/ws');
assert.equal((await rpc.request('core.ping')).profile, 'dev');
const browser = await puppeteer.connect({ browserURL: 'http://127.0.0.1:19176', defaultViewport: null });
const page = (await browser.pages()).find(p => p.url() === root + '/');
assert.ok(page, 'Open the development WebView2 window');
const cdp = await page.createCDPSession();
const dest = path.join(REPO_ROOT, 'openspec/changes/archive/2026-12-07-refine-chat-panels-and-group-announcements/evidence');
fs.mkdirSync(dest, { recursive: true });
const mode = process.argv[2];
const id = value => '[data-testid="' + value + '"]';
const click = selector => page.locator(selector).click();
const tap = name => click(id(name));
const shot = async name => {
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  fs.writeFileSync(path.join(dest, name + '.png'), Buffer.from(data, 'base64'));
};
const resize = width => cdp.send('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
const value = selector => page.$eval(selector, el => el.value);
const fill = async (selector, content) => {
  const field = await page.waitForSelector(selector, { visible: true });
  await field.focus();
  await page.keyboard.down('Control');
  await page.keyboard.press('a');
  await page.keyboard.up('Control');
  await page.keyboard.press('Backspace');
  if (content) await page.keyboard.sendCharacter(content);
  assert.equal(await value(selector), content);
};
const currentSession = () => page.$eval(id('session-row') + '[aria-current="true"]', el => el.dataset.sessionId);
const selectSession = async groupId => {
  await click(id('session-row') + '[data-session-id="' + groupId + '"]');
  await page.waitForSelector(id('group-input'), { visible: true });
  await waitFor(async () => await currentSession() === groupId, 'opened group');
};
const memberId = name => page.$$eval(id('speaker-select') + ' option', (options, name) =>
  options.find(option => option.textContent === name)?.value, name);
const selectMember = async (name, template) => {
  await tap('member-add-open');
  await page.select(id('member-template-select'), template);
  await fill(id('member-name-input'), name);
  await tap('member-add');
  await page.waitForSelector(id('member-add-dialog'), { hidden: true });
  await waitFor(() => memberId(name), 'new member in speaker list');
  const member = await memberId(name);
  assert.ok(member, name);
  return member;
};
const textOf = selector => page.$eval(selector, el => el.innerText);
const latestMessages = () => page.$eval(id('group-timeline'), timeline => {
  timeline.scrollTop = timeline.scrollHeight;
});
const updateNotice = async content => {
  await tap('group-announcement-open');
  await fill(id('group-announcement-input'), content);
  await tap('group-announcement-save');
  await page.waitForSelector(id('group-announcement-dialog'), { hidden: true });
  await waitFor(async () => (await textOf(id('group-announcement-open'))).includes(content || '设置群公告'), 'saved announcement');
};
const answer = text => text.trim().replace(/^[「“]|[」”。.!！]+$/gu, '');
const markA = '青瓷';
const markB = '银杏';
const notice = word => '本群本期的校对代号是「' + word + '」。被问到代号时只回答当前代号。';
const groupRecord = async groupId => (await rpc.request('group.list')).groups.find(g => g.id === groupId);
const send = async (member, question) => {
  await page.select(id('speaker-select'), member);
  await fill(id('group-input'), question);
  await tap('group-send');
};
const waitIdle = async groupId => waitFor(async () => {
  const chain = await rpc.request('group.chain', { groupId });
  if (chain.status === 'failed') throw new Error(chain.error);
  return chain.status === 'completed';
}, 'completed group round', 180000);
const readReply = async (member, count) => {
  const rows = id('timeline-member-message');
  await page.waitForFunction((rows, member, count) => [...document.querySelectorAll(rows)].filter(
    row => row.querySelector('[data-testid="bubble-name"]')?.textContent === member).length > count,
  { timeout: 180000 }, rows, member, count);
  return page.$$eval(rows, (nodes, member) => nodes.filter(row =>
    row.querySelector('[data-testid="bubble-name"]')?.textContent === member).at(-1)
    .querySelector('[data-testid="bubble"]').innerText, member);
};
const drag = async (name, delta) => {
  const separator = await page.waitForSelector(id('resize-' + name), { visible: true });
  const box = await separator.boundingBox();
  const x = box.x + box.width / 2;
  const y = box.y + box.height * 0.65;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + delta, y, { steps: 12 });
  await page.mouse.up();
  const after = await separator.boundingBox();
  assert.ok(Math.abs(after.x - box.x) >= Math.abs(delta) / 2,
    name + ' separator moved (' + box.x + ' to ' + after.x + ', delta ' + delta + ')');
};
async function checkLayout() {
  // Reuse a prior acceptance conversation containing a real local HTML file.
  const groupId = process.env.PANELS_REFERENCE_GROUP;
  assert.ok(groupId, 'Pass the reference-preview acceptance group ID');
  await selectSession(groupId);
  for (const name of ['sessions', 'members']) await page.click(id('resize-' + name), { count: 2 });
  await shot('wide-before');
  await drag('sessions', 56);
  await drag('members', -72);
  const memberWidth = await page.$eval(id('group-members'), el => el.clientWidth);
  await shot('wide-resized');
  await tap('member-add-open');
  await shot('add-member');
  await page.keyboard.press('Escape');
  await resize(1000);
  await tap('group-members-toggle');
  await page.waitForSelector(id('group-announcement-open'), { visible: true });
  await shot('narrow-drawer');
  await resize(1520);
  await fill(id('group-input'), '待发送的预览核对草稿');
  const links = await page.$$('button.file-reference');
  const html = [];
  for (const link of links) {
    if ((await link.evaluate(el => el.textContent)).includes('图表.html')) html.push(link);
  }
  assert.ok(html.length, 'expected the HTML report in chat history');
  await html.at(-1).click();
  const frame = await (await page.waitForSelector('iframe[title="HTML 交互预览"]')).contentFrame();
  await frame.waitForSelector('#feb[data-preview-node]', { visible: true });
  await frame.click('#feb');
  await frame.waitForFunction(() => document.querySelector('#summary').textContent.includes('二月'), { timeout: 3000 });
  await drag('preview', 68);
  assert.equal(await frame.$eval('#summary', el => el.textContent), '二月 · 18 条');
  await shot('preview-resized');
  await click('[aria-label="关闭预览"]');
  assert.equal(await page.$eval(id('group-members'), el => el.clientWidth), memberWidth);
  assert.equal(await value(id('group-input')), '待发送的预览核对草稿');
  await fill(id('group-input'), '');
  await page.reload({ waitUntil: 'domcontentloaded' });
  await selectSession(groupId);
  assert.equal(await page.$eval(id('group-members'), el => el.clientWidth), memberWidth);
}
async function checkModels() {
  let groupId = process.env.PANELS_GROUP;
  if (!groupId) {
    const previous = await currentSession().catch(() => null);
    await click('::-p-xpath(//button[normalize-space(.)="配置新建"])');
    const form = 'section[aria-label="配置新会话"]';
    await page.select(form + ' select', 'group');
    await fill(form + ' textarea', notice(markA));
    await click('::-p-xpath(//button[normalize-space(.)="创建"])');
    await page.waitForSelector(form, { hidden: true });
    await waitFor(async () => (await currentSession()) !== previous &&
      (await textOf(id('group-announcement-open'))) === notice(markA), 'new group selected with initial notice');
    groupId = await currentSession();
    console.log('Development acceptance group', groupId);
  } else await selectSession(groupId);
  const ownerName = '校对主编';
  const codexName = '外部校对员';
  const owner = await memberId(ownerName) || await selectMember(ownerName, 'general');
  const codex = await memberId(codexName) || await selectMember(codexName, process.env.PANELS_CODEX_TEMPLATE ?? 'Codex读稿员·工具库');
  if ((await groupRecord(groupId)).ownerMemberId !== owner) {
    await tap('member-edit-' + owner);
    await tap('member-set-owner-' + owner);
    await waitFor(async () => (await groupRecord(groupId)).ownerMemberId === owner, 'appointed owner');
    await tap('member-edit-' + owner);
  }
  await tap('group-settings');
  if (await page.$eval(id('reactions-toggle'), el => el.checked)) await tap('reactions-toggle');
  await tap('group-settings-close');
  const countReplies = author => page.$$eval(id('timeline-member-message'), (rows, author) => rows
    .filter(row => row.querySelector('[data-testid="bubble-name"]')?.textContent === author).length, author);
  const ask = async (member, author, expected) => {
    const count = await countReplies(author);
    await send(member, '本群本期的校对代号是什么？请按群公告回复。');
    const reply = await readReply(author, count);
    assert.equal(answer(reply), expected, author + ' returned ' + reply.slice(0, 100));
    await waitIdle(groupId);
  };
  await updateNotice(notice(markA));
  await ask(codex, codexName, markA);
  const before = await countReplies(ownerName);
  await send(owner, '请按本群公告回复本期校对代号。');
  await waitFor(async () => {
    const input = (await rpc.request('group.view', {groupId, memberId:owner})).snapshot;
    return JSON.stringify(input?.system)?.includes(notice(markA));
  }, 'gateway received first announcement');
  await updateNotice(notice(markB));
  assert.equal(answer(await readReply(ownerName, before)), markA, 'in-flight gateway turn kept its original announcement');
  await waitIdle(groupId);
  await ask(owner, ownerName, markB);
  await ask(codex, codexName, markB);
  const activeRow = id('session-row') + '[aria-current="true"]';
  await click(activeRow + ' ~ ' + id('session-rename'));
  await fill(id('session-rename-input'), '验收 · 群公告与校对分工');
  await page.keyboard.press('Enter');
  await page.waitForSelector(id('session-rename-input'), { hidden: true });
  const liveSystem = async () => JSON.stringify((await rpc.request('group.view', { groupId, memberId: owner })).snapshot?.system);
  const current = await liveSystem();
  assert.ok(current?.includes(notice(markB)) && !current.includes(notice(markA)));
  const newcomer = await memberId('复核员') || await selectMember('复核员', 'general');
  const snapshot = async memberId => (await rpc.request('prompt.snapshot', { sessionId: groupId, memberId })).snapshot;
  assert.ok(JSON.stringify(await snapshot(codex)).includes(notice(markA)));
  assert.ok(JSON.stringify(await snapshot(newcomer)).includes(notice(markB)));
  await latestMessages();
  await shot('mixed-group');
  await tap('group-announcement-open');
  await shot('announcement-editor');
  await page.keyboard.press('Escape');
  await updateNotice('');
  await send(owner, '请回复“复核完成”。');
  await waitFor(async () => {
    const system = await liveSystem();
    return system && !system.includes(notice(markA)) && !system.includes(notice(markB));
  }, 'empty notice in next gateway request', 150000);
  await waitIdle(groupId);
  assert.ok(!(await groupRecord(groupId)).commonNotes);
  const prior = await countReplies(codexName);
  await send(codex, '请核对本轮的群公告。若当前未设置公告，仅回复“未设置”。若仍有公告，仅回复当前校对代号。');
  assert.equal(answer(await readReply(codexName, prior)), '未设置', 'Codex received the cleared announcement');
  await waitIdle(groupId);
  await latestMessages();
  await shot('cleared');
}
try {
  await resize(1520);
  await page.reload({ waitUntil: 'domcontentloaded' });
  if (mode === 'layout') await checkLayout();
  else if (mode === 'models') await checkModels();
  else if (mode === 'reopen') {
    const groupId = process.env.PANELS_GROUP;
    await selectSession(groupId);
    assert.ok(!(await groupRecord(groupId)).commonNotes);
    assert.ok((await textOf(id('group-announcement-open'))).includes('设置群公告'));
    const name = '外部校对员';
    const codex = await memberId(name);
    const snapshot = (await rpc.request('prompt.snapshot', {sessionId:groupId, memberId:codex})).snapshot;
    assert.ok(JSON.stringify(snapshot).includes(notice(markA)));
    const count = await page.$$eval(id('timeline-member-message'), (rows, name) => rows
      .filter(row => row.querySelector('[data-testid="bubble-name"]')?.textContent === name).length, name);
    await send(codex, '重新核对当前有效的群公告。若现在没有公告，请只答“未设置”。');
    assert.equal(answer(await readReply(name, count)), '未设置', 'cleared notice after core restart');
    await waitIdle(groupId);
    await latestMessages();
    await shot('reopened');
  } else throw new Error('Expected layout, models or reopen');
  console.log('PASS', mode);
} finally {
  await cdp.send('Emulation.clearDeviceMetricsOverride').catch(() => {});
  rpc.close();
  await browser.disconnect();
}
