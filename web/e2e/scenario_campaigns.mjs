// GUI-only acceptance for OpenSpec scenario-prompt-library task 4.2.
// Run before and after restarting the same development core. Use the same --run value.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';

function arg(name, fallback) {
  return process.argv.find((entry) => entry.startsWith('--' + name + '='))?.slice(name.length + 3) ?? fallback;
}

const stage = arg('stage', 'before');
assert(['before', 'after', 'representative'].includes(stage));
const run = arg('run');
assert(run && /^[a-z0-9-]+$/.test(run), 'Specify the same lowercase --run identifier for both stages.');
function loopback(value) {
  const url = new URL(value);
  assert(url.protocol === 'http:' && ['127.0.0.1', '[::1]', 'localhost'].includes(url.hostname),
    'Use an HTTP loopback URL.');
  return url;
}
const url = loopback(arg('coreUrl', 'http://127.0.0.1:16706'));
assert(url.port && url.port !== '16705', 'Use the development core, not the daily core.');
const browserUrl = arg('browserUrl');
assert(!browserUrl || stage !== 'before', 'Use the standalone browser for the before stage.');
const evidence = path.resolve(arg('evidenceDir',
  fileURLToPath(new URL('../../openspec/changes/archive/2026-12-11-add-scenario-prompt-library/evidence/', import.meta.url))));
fs.mkdirSync(evidence, { recursive: true });
const edge = [
  process.env.EDGE_PATH,
  'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
  'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
].find((candidate) => candidate && fs.existsSync(candidate));
assert(browserUrl || edge, 'Set EDGE_PATH to the Microsoft Edge executable.');
const browser = browserUrl
  ? await puppeteer.connect({ browserURL: loopback(browserUrl).origin, defaultViewport: null })
  : await puppeteer.launch({ executablePath: edge, headless: true });
let page;

const scene = '临湖跑团 ' + run;
const role = '临湖城主 ' + run;
const original = 'ROLE-V1-' + run;
const revised = 'ROLE-V2-' + run;
const template = 'campaign-' + run;
const titles = ['临湖战役 A ', '临湖战役 B '].map((title) => title + run);
const rules = ['PUBLIC-A-', 'PUBLIC-B-'].map((prefix) => prefix + run);
const secrets = ['PRIVATE-GM-', 'PRIVATE-PLAYER-', 'PRIVATE-NPC-'].map((prefix) => prefix + run);
const names = ['城主', '玩家', 'NPC'];
const testId = (id) => '[data-testid="' + id + '"]';
const click = (selector) => page.locator(selector).click();
const textClick = (text, xpath = '//button') =>
  click('::-p-xpath(' + xpath + '[normalize-space(.)=' + JSON.stringify(text) + '])');
const labelControl = (label) => page.locator(
  '::-p-xpath(//label[normalize-space(text()[1])=' + JSON.stringify(label) + ']/*[self::input or self::textarea or self::select])',
);
const fill = (label, value) => labelControl(label).fill(value);
async function selectLabel(label, optionText) {
  const select = await labelControl(label).waitHandle();
  await page.waitForFunction((element, text) =>
    [...element.options].some((option) => option.textContent.trim() === text),
  {}, select, optionText);
  const value = await select.evaluate((element, text) =>
    [...element.options].find((option) => option.textContent.trim() === text).value, optionText);
  await select.select(value);
}
function waitText(text, selector = 'body') {
  return page.waitForFunction((value, target) => [...document.querySelectorAll(target)]
    .some((element) => element.textContent.includes(value)), {}, text, selector);
}
function capture(slug) {
  return page.screenshot({ path: path.join(evidence, 'campaign-' + stage + '-' + slug + '.png') });
}
async function openTemplates() {
  await click(testId('global-settings-button'));
  await click(testId('global-settings-item-templates'));
}
async function openLibrary() {
  await openTemplates();
  await textClick('场景素材库');
}
async function closeLibrary() {
  await textClick('关闭', '//section[@aria-label="场景素材库"]//button');
}
async function readDraft() {
  await textClick('完整组装正文', '//summary');
  return page.$eval('details[open] > pre', (node) => node.textContent);
}
async function createCampaign(title, publicNotes) {
  const active = testId('session-row') + '[aria-current="true"]';
  const previous = await page.$eval(active, (element) => element.dataset.sessionId).catch(() => null);
  await textClick('配置新建');
  await selectLabel('会话类型', '群聊');
  await fill('群公告', publicNotes);
  await textClick('创建', '//section[@aria-label="配置新会话"]//button');
  await page.waitForFunction((selector, id) => {
    const selected = document.querySelector(selector);
    return selected?.dataset.kind === 'group' && selected.dataset.sessionId !== id;
  }, {}, active, previous);
  await page.waitForSelector(testId('group-view'));
  await click(active + ' + ' + testId('session-rename'));
  await page.locator(testId('session-rename-input')).fill(title);
  await page.keyboard.press('Enter');
  await waitText(title, testId('session-row'));
}
function verify(value, index, memberIndex) {
  assert(value.includes(original));
  assert(value.includes(rules[index]));
  assert(!value.includes(revised));
  assert(!value.includes(rules[1 - index]));
  for (const [indexOfSecret, secret] of secrets.entries()) {
    assert.equal(value.includes(secret), index === 0 && indexOfSecret === memberIndex, secret);
  }
  assert(value.indexOf(original) < value.indexOf(rules[index]));
  if (index === 0) assert(value.indexOf(rules[index]) < value.indexOf(secrets[memberIndex]));
}
async function addMember(index, memberIndex) {
  const name = names[memberIndex];
  await click(testId('member-add-open'));
  await page.locator(testId('member-name-input')).fill(name);
  await page.locator(testId('member-template-select')).fill(template);
  await textClick('配置成员提示词');
  if (index === 0) await fill('本次专属说明', secrets[memberIndex]);
  await textClick('预览提示词');
  await waitText(original, 'pre');
  const preview = await readDraft();
  verify(preview, index, memberIndex);
  if (index === 0) await capture('draft-' + memberIndex);
  await click(testId('member-add'));
  await page.waitForSelector('[aria-label="成员卡片：' + name + '"]');
  return preview;
}
async function openCampaign(title) {
  await click('::-p-xpath(//button[@data-testid="session-row"][contains(., ' + JSON.stringify(title) + ')])');
  await page.waitForSelector(testId('group-view'));
}

const observed = [];

async function playtestSetup() {
  const title = '雾港失钟 · ' + run;
  const playtestScene = '雾港跑团 · ' + run;
  const playtestTemplate = 'mist-harbor-' + run;
  const publicNotes = '开场在雾港码头。每轮依次描述一个行动，听到裁定后再继续。不要替其他角色决定行动。';
  const roles = [
    {
      name: '城主', card: '雾港城主',
      job: '负责场景、难度与行动后果。',
      body: '描述雾港码头的夜色与失踪的钟声。先听取玩家行动，再公布裁定及可见后果。',
      notes: '幕后真相：失踪的钟藏在封闭灯塔夹层，只有玩家查验灯塔后才能揭示。'
    },
    {
      name: '玩家', card: '雾港调查者',
      job: '使用角色视角调查并声明行动。',
      body: '扮演来港寻人的调查者。每次选一处线索或一位证人提问，收到城主裁定后再推进。',
      notes: '你的角色持有一张哥哥寄来的旧渡船票，必要时可自愿出示。'
    },
    {
      name: 'NPC', card: '雾港渡船人',
      job: '提供 NPC 亲知的线索。',
      body: '扮演谨慎的渡船人。先回答角色当面的提问，只根据亲历与所见陈述。',
      notes: '你昨夜帮一名戴铜戒指的人运过空箱，只愿向出示旧船票的人提起。'
    },
  ];
  await openLibrary();
  await fill('新场景名称', playtestScene);
  await textClick('创建场景');
  for (const role of roles) {
    await textClick('新建素材');
    await fill('名称', role.card);
    await fill('用途摘要', role.job);
    await fill('Markdown 正文', role.body);
    await textClick('保存素材');
    await waitText(role.body, 'pre');
  }
  await closeLibrary();
  await click(testId('template-add'));
  await page.locator(testId('template-form-name')).fill(playtestTemplate);
  await selectLabel('执行方式', '本地 Codex');
  await page.locator(testId('template-form-system-prompt')).fill('与其他角色一起推进雾港调查。依照本次分配的职责行动。');
  await click(testId('template-form-save'));
  await page.waitForSelector(testId('template-form-save'), { hidden: true });
  await click(testId('templates-close'));

  await createCampaign(title, publicNotes);
  const memberInput = testId('member-name-input');
  if (!await page.$eval(testId('member-add-open'), (element) => element.checkVisibility()).catch(() => false)) {
    await textClick('成员');
  }
  const expected = [];
  for (const role of roles) {
    await click(testId('member-add-open'));
    await page.locator(memberInput).fill(role.name);
    await page.locator(testId('member-template-select')).fill(playtestTemplate);
    await textClick('配置成员提示词');
    await fill('本次专属说明', role.notes);
    await textClick('调整本次场景组合');
    await selectLabel('组合场景', playtestScene);
    await fill('搜索名称、摘要或标签', role.card);
    await textClick('查看');
    await textClick('选用角色卡');
    await textClick('预览提示词');
    await waitText('本次专属说明', 'strong');
    expected.push(await readDraft());
    await click(testId('member-add'));
    await page.waitForSelector('[aria-label="成员卡片：' + role.name + '"]');
  }
  await click('[aria-label="城主的成员设置"]');
  await textClick('设为群主');
  await waitText('群主：城主', testId('group-owner'));
  // Close the settings pane before switching to member snapshots.
  await click('[aria-label="城主的成员设置"]');
  await click(testId('group-tab-members'));
  for (const [index, role] of roles.entries()) {
    await textClick(role.name, '//button[starts-with(@data-testid,"member-select-")]');
    await textClick('已保存的提示词', '//summary');
    await waitText(publicNotes, 'pre');
    const saved = await readDraft();
    assert.equal(saved, expected[index]);
    for (const other of roles) {
      assert.equal(saved.includes(other.notes), other === role, other.name);
      assert.equal(saved.includes(other.body), other === role, other.name);
    }
    await capture('saved-' + index);
  }
  console.log('Representative playtest configured through the GUI. City master is the group owner and each saved role and note matches its preview.');
}

async function readSavedCampaign(index, drafts) {
  await openCampaign(titles[index]);
  await textClick('成员视图');
  for (const [memberIndex, name] of names.entries()) {
    await textClick(name, '//button[starts-with(@data-testid,"member-select-")]');
    await textClick('已保存的提示词', '//summary');
    await waitText(original, 'pre');
    const saved = await readDraft();
    verify(saved, index, memberIndex);
    if (drafts) assert.equal(saved, drafts[index][memberIndex]);
    observed.push(saved);
    await capture('saved-' + index + '-' + memberIndex);
  }
}

try {
  if (browserUrl) {
    const pages = await browser.pages();
    page = pages.find((tab) => new URL(tab.url()).origin === url.origin);
    assert(page, 'No open WebView2 page matches the development core origin.');
  } else {
    page = await browser.newPage();
    await page.setViewport({ width: 1570, height: 1050 });
    await page.goto(url.href, { waitUntil: 'domcontentloaded' });
  }
  page.setDefaultTimeout(20000);
  await page.waitForSelector(testId('session-list'));
  if (stage === 'before') {
    console.log('Creating the reusable role and template through the GUI.');
    await openLibrary();
    await fill('新场景名称', scene);
    await textClick('创建场景');
    await textClick('新建素材');
    await fill('名称', role);
    await fill('用途摘要', '临湖战役的共用城主卡');
    await fill('Markdown 正文', original);
    await textClick('保存素材');
    await waitText(original, 'pre');
    await closeLibrary();

    await click(testId('template-add'));
    await page.locator(testId('template-form-name')).fill(template);
    await selectLabel('执行方式', '本地 Codex');
    await page.locator(testId('template-form-system-prompt')).fill('主持临湖战役。');
    await textClick('场景组合');
    await selectLabel('组合场景', scene);
    await fill('搜索名称、摘要或标签', role);
    await textClick('查看');
    await textClick('选用角色卡');
    await click(testId('template-form-save'));
    await page.waitForSelector(testId('template-form-save'), { hidden: true });
    await click(testId('templates-close'));

    const drafts = [[], []];
    for (let index = 0; index < titles.length; index++) {
      console.log('Creating and previewing ' + titles[index]);
      await createCampaign(titles[index], rules[index]);
      for (let memberIndex = 0; memberIndex < names.length; memberIndex++) {
        drafts[index].push(await addMember(index, memberIndex));
      }
    }
    for (let index = 0; index < titles.length; index++) {
      await readSavedCampaign(index, drafts);
    }

    await openLibrary();
    await selectLabel('场景', scene);
    await fill('搜索名称、摘要或标签', role);
    await textClick('查看');
    await textClick('修订');
    await fill('Markdown 正文', revised);
    await textClick('保存素材');
    await waitText(revised, 'pre');
    await capture('role-revision-2');
    fs.writeFileSync(path.join(evidence, 'campaign-' + run + '-before.json'), JSON.stringify(observed, null, 2));
    console.log('Six saved snapshots match their drafts. Role revision 2 is committed. Restart the same core before running --stage=after.');
  } else if (stage === 'after') {
    for (let index = 0; index < titles.length; index++) await readSavedCampaign(index);
    const before = JSON.parse(fs.readFileSync(path.join(evidence, 'campaign-' + run + '-before.json'), 'utf8'));
    assert.deepEqual(observed, before);
    console.log('All six snapshots match the GUI previews from before the restart.');
  } else {
    await playtestSetup();
  }
} catch (error) {
  if (page) console.error(await page.evaluate(() => document.body.innerText.slice(-4500)).catch(() => ''));
  throw error;
} finally {
  if (browserUrl) await browser.disconnect();
  else await browser.close();
}
