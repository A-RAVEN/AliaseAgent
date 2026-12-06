// Run on Windows with a local Codex installation and a built web/dist.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { findEdge, Rpc, startRealCore } from './real_core.mjs';

const core = await startRealCore({ tempPrefix: 'local-codex-template-', prepareConfig: fs.unlinkSync });
let browser, rpc;
const byId = id => `[data-testid="${id}"]`;
try {
  browser = await puppeteer.launch({ executablePath: findEdge(), headless: true });
  const page = await browser.newPage();
  await page.goto(core.url);
  await page.locator('::-p-text(使用本地 Codex)').click();
  await page.locator(byId('global-settings-button')).click();
  await page.locator(byId('global-settings-item-templates')).click();
  await page.locator(byId('template-add')).click();
  await page.locator(byId('template-form-name')).fill('Local Tester');
  assert.equal(await page.$eval(byId('template-form-provider'), el => el.selectedOptions[0].text), '本地 Codex');
  assert.equal(await page.$eval(byId('template-form-model'), el => el.value), '');
  if (process.env.LOCAL_CODEX_SCREENSHOT) {
    await page.screenshot({ path: path.resolve(process.env.LOCAL_CODEX_SCREENSHOT) });
  }
  await page.locator(byId('template-form-save')).click();
  await page.waitForFunction(() => document.querySelectorAll('[data-testid="template-row"]').length === 2);
  const config = JSON.parse(fs.readFileSync(core.configPath, 'utf8'));
  assert.deepEqual(Object.keys(config.providers ?? {}), []);
  for (const name of ['general', 'Local Tester']) {
    assert.equal(config.agent_types[name].provider, '@local/codex');
    assert.equal(config.agent_types[name].model, '');
  }
  rpc = await Rpc.connect(core.wsUrl);
  const { session } = await rpc.request('session.create', { agentType: 'Local Tester' });
  assert.ok(session.id);
  assert.equal(session.agentType, 'Local Tester');
  console.log('Fresh wizard, local template, default model and session creation passed with zero configured providers.');
} finally {
  rpc?.close();
  await browser?.close();
  await core.stop();
}
