import assert from 'node:assert/strict';
import dgram from 'node:dgram';
import fs from 'node:fs';
import http from 'node:http';
import puppeteer from 'puppeteer-core';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';

const web = fileURLToPath(new URL('../', import.meta.url));
const requests = [];
let connections = 0;
let datagrams = 0;
const record = (request) => requests.push(request.url);
const endpoint = http.createServer((request, response) => {
  record(request);
  response.writeHead(200, { 'Access-Control-Allow-Origin': '*' }).end('probe');
});
endpoint.on('upgrade', (request, socket) => {
  record(request);
  socket.destroy();
});
endpoint.on('connection', () => connections++);
await new Promise(resolve => endpoint.listen(0, '127.0.0.1', resolve));
const udp = dgram.createSocket('udp4');
udp.on('message', () => datagrams++);
await new Promise(resolve => udp.bind(endpoint.address().port, '127.0.0.1', resolve));
const vite = await createServer({
  root: web,
  server: { host: '127.0.0.1', port: 0, watch: null },
  plugins: [{
    name: 'preview-probe',
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        if (request.url.startsWith('/test/html-preview/adjacent.')) {
          record(request);
          response.end('adjacent file');
        } else next();
      });
    },
  }],
});
let browser;
let ownedBrowser = false;
try {
  await vite.listen();
  const fixture = `${vite.resolvedUrls.local[0]}test/html-preview/?probe=${endpoint.address().port}`;
  ownedBrowser = !process.env.REFERENCE_WEBVIEW_DEBUG;
  browser = ownedBrowser
    ? await puppeteer.launch({ executablePath: process.env.EDGE_PATH || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe' })
    : await puppeteer.connect({ browserURL: process.env.REFERENCE_WEBVIEW_DEBUG });
  const page = (await browser.pages())[0];
  if (process.env.REFERENCE_DEBUG_LOG) {
    page.on('console', message => console.log(message.type(), message.text()));
    page.on('pageerror', error => console.error(error));
  }
  const click = name => page.locator('::-p-aria(' + name + ')').click();
  const open = async name => {
    await click(name);
    return (await page.waitForSelector('iframe.preview-html')).contentFrame();
  };
  await page.setViewport({width:1400,height:850});
  await page.goto(fixture);
  const probePort = endpoint.address().port;
  for (const host of ['127.0.0.1', 'localhost']) {
    assert.equal(await page.evaluate(url => fetch(url).then(result => result.text()),
      `http://${host}:${probePort}/control`), 'probe');
  }
  assert.deepEqual(requests.splice(0), ['/control', '/control']);
  const controlConnections = connections;
  const hostLog = process.env.REFERENCE_WEBVIEW_LOG;
  const nativeEvents = () => fs.existsSync(hostLog) ? fs.readFileSync(hostLog, 'utf8').trim().split(/\r?\n/).filter(Boolean) : [];
  let nativeBaseline;
  if (hostLog) {
    nativeBaseline = nativeEvents();
    await page.evaluate(() => window.chrome.webview.postMessage('control'));
    for (let attempt = 0; attempt < 100 && nativeEvents().length === nativeBaseline.length; attempt++) {
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    nativeBaseline = [...nativeBaseline, 'host message'];
    assert.deepEqual(nativeEvents(), nativeBaseline);
  }
  const staticFrame = await open('Open static');
  await staticFrame.waitForSelector('table td');
  assert.equal(await staticFrame.$eval('td', node => node.textContent), 'Layout cell');
  await click('关闭预览');
  let frame = await open('Open interactive');
  const waitForMonth = async (number) => {
    const expected = 'Month ' + number;
    let actual;
    for (let attempt = 0; attempt < 100; attempt++) {
      actual = await frame.evaluate(() => document.querySelector('#result')?.textContent);
      if (actual === expected) return;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.equal(actual, expected);
  };
  await waitForMonth(1);
  assert.equal(await frame.$eval('h1', node => getComputedStyle(node).color), 'rgb(255, 0, 0)');
  assert.equal(await frame.$eval('#result', node => node.dataset.capabilities), 'undefined,undefined,undefined,undefined');
  await frame.select('#month', '2');
  await waitForMonth(2);
  const separator = await page.$('[data-testid="resize-preview"]');
  const bounds = await separator.boundingBox();
  const oldWidth = await page.$eval('.reference-preview', el => el.offsetWidth);
  const x = bounds.x + bounds.width / 2;
  await page.mouse.move(x, 200);
  await page.mouse.down();
  await page.mouse.move(x + 120, 300, {steps:4});
  await page.mouse.up();
  assert.equal(await page.$eval('.reference-preview', el => el.offsetWidth), oldWidth - 120);
  assert.equal(await page.evaluate(() => document.documentElement.dataset.panelDragging), undefined);
  await waitForMonth(2);
  assert.equal(await frame.$eval('#bar', node => node.getAttribute('width')), '60');
  assert.deepEqual(await frame.$eval('canvas', node => [...node.getContext('2d').getImageData(0, 0, 1, 1).data]), [255, 0, 0, 255]);
  for (const selector of ['#popup', '#download', '#sample-form button']) await frame.click(selector);
  assert.equal(frame.url(), 'about:srcdoc');
  assert.equal((await browser.pages()).length, 1);
  assert.deepEqual(requests, []);
  assert.equal(connections, controlConnections);
  assert.equal(datagrams, 0);
  if (hostLog) assert.deepEqual(nativeEvents(), nativeBaseline);
  await frame.focus('#month');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('iframe.preview-html'));
  frame = await open('Open interactive');
  await waitForMonth(1);
  await click('关闭预览');
  await click('Open truncated');
  assert.match(await page.$eval('.reference-preview pre', node => node.textContent), /<script>window.wasExecuted/);
  assert.equal(await page.$('iframe.preview-html'), null);
  assert.deepEqual(requests, []);
  console.log('HTML preview passed in ' + await browser.version());
  console.log('Control requests: 2. Report requests, new TCP connections, UDP datagrams: 0, 0, 0.');
  if (hostLog) console.log('Control host messages: 1. Report host messages, popups, downloads: 0, 0, 0.');
} finally {
  if (browser) {
    if (ownedBrowser) await browser.close();
    else browser.disconnect();
  }
  await vite.close();
  udp.close();
  await new Promise(resolve => endpoint.close(resolve));
}
