import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import puppeteer from 'puppeteer-core';
import { findCli, findEdge, REPO_ROOT, startRealCore } from './real_core.mjs';

const core = await startRealCore({ tempPrefix: 'management-focus-' });
let browser;

const byId = id => `[data-testid="${id}"]`;
const row = id => `${byId('session-row')}[data-session-id="${id}"]`;
const templateRow = name => `${byId('template-row')}[data-name="${name}"]`;

function call(method, params) {
  const environment = { ...process.env, ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: core.configDir,
    ALIASAGENT_PROGRAM_ROOT: REPO_ROOT };
  return JSON.parse(execFileSync(findCli(), [
    '--profile', 'test', '--port', new URL(core.url).port,
    '--config', core.configPath, 'call', method,
  ], { cwd: REPO_ROOT, env: environment, input: JSON.stringify(params), encoding: 'utf8' }));
}

try {
  const { session: initial } = call('session.create', { title: 'Already open' });
  browser = await puppeteer.launch({ executablePath: findEdge(), headless: true });
  const page = await browser.newPage();
  await page.goto(core.url);
  await page.waitForSelector(`${row(initial.id)}[aria-current="true"]`);
  const draft = '待发送的中文草稿';
  await page.locator(byId('composer')).fill(draft);

  const otherTab = await browser.newPage();
  await otherTab.bringToFront();
  await page.waitForFunction(() => !document.hasFocus());

  const savedReviewer = JSON.parse(execFileSync('powershell.exe', [
    '-NoProfile', '-File', 'scripts/agent_management/create_file_reader.ps1',
    '-Profile', 'test', '-Port', new URL(core.url).port,
    '-Name', 'CLI reviewer', '-Provider', 'e2e-provider', '-Model', 'e2e-model',
  ], {
    cwd: REPO_ROOT,
    env: { ...process.env, ALIASAGENT_PROFILE: 'test', ALIASAGENT_DATA_ROOT: core.configDir },
    encoding: 'utf8',
    windowsHide: true,
  }));
  assert.ok(savedReviewer.tools.includes('read_file'));
  assert.ok(!savedReviewer.tools.includes('read_image'));
  const { session: external } = call('session.create', {
    title: 'CLI conversation', agentType: 'CLI reviewer',
  });
  const { group } = call('group.create', { title: 'CLI group', owner:{name:'主编',templateName:'CLI reviewer'} });
  assert.equal(await page.$(row(external.id)), null);

  await page.bringToFront();
  await page.waitForSelector(row(external.id));
  await page.waitForSelector(row(group.id));
  await page.waitForSelector(`${byId('composer-template-select')} option[value="CLI reviewer"]`);
  assert.equal(await page.$eval(row(initial.id), el => el.getAttribute('aria-current')), 'true');
  assert.equal(await page.$eval(byId('composer'), el => el.value), draft);

  await page.locator(byId('global-settings-button')).click();
  await page.locator(byId('global-settings-item-templates')).click();
  await page.locator(`${templateRow('CLI reviewer')} ${byId('template-edit')}`).click();
  await page.waitForSelector(byId('template-tool-read_file'));
  const checkedTools = await page.$$eval('input[data-testid^="template-tool-"]:checked',
    inputs => inputs.map(input => input.dataset.testid.slice('template-tool-'.length)));
  assert.deepEqual(checkedTools.sort(), [...savedReviewer.tools].sort());
  const templateDraft = '未保存的审稿职责';
  await page.locator(byId('template-form-system-prompt')).fill(templateDraft);
  await otherTab.bringToFront();
  await page.waitForFunction(() => !document.hasFocus());
  call('template.derive', { source: 'CLI reviewer', name: 'CLI editor', changes: {} });
  assert.equal(await page.$(templateRow('CLI editor')), null);
  await page.bringToFront();
  await page.waitForSelector(templateRow('CLI editor'));
  assert.equal(await page.$eval(byId('template-form-system-prompt'), el => el.value), templateDraft);
  console.log('CLI sessions, group, and templates reload on focus while selection and drafts are preserved.');
  console.log('The GUI read back the exact CLI tool selection:', checkedTools.join(', '));
} finally {
  await browser?.close();
  await core.stop();
}
