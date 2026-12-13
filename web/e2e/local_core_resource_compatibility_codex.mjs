// Controlled App Server fixture: the product issues and injects its normal
// group member MCP URL. Keep the URL inside the disposable test data root.
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

if (process.argv.includes('--version')) {
  console.log('codex-cli 0.171.0-alpha.13.2');
  process.exit(0);
}
if (process.argv.includes('generate-json-schema')) {
  const v2 = path.join(process.argv[process.argv.indexOf('--out') + 1], 'v2');
  fs.mkdirSync(v2);
  fs.writeFileSync(path.join(v2, 'TurnStartParams.json'), JSON.stringify({ properties: { environments: { type: 'array' } } }));
  process.exit(0);
}
const root = process.argv[2];
const threadId = 'resource-thread';
const turnId = 'resource-turn';
const send = (value) => console.log(JSON.stringify(value));
const turn = (status) => ({ id: turnId, status, items: [] });
const notify = (method, params) => send({ method, params: { threadId, turnId, ...params } });

function mcpUrl() {
  const configured = process.argv.find((arg) => arg.startsWith('mcp_servers.aliasagent.url='));
  const section = configured ? configured.split('=', 2)[1] :
    fs.readFileSync(path.join(process.env.CODEX_HOME, 'config.toml'), 'utf8')
      .match(/\[mcp_servers\.aliasagent\]\s*\r?\nurl\s*=\s*"([^"]+)"/)?.[1];
  const url = new URL(section?.replace(/^"|"$/g, ''));
  if (url.protocol !== 'http:' || url.hostname !== '127.0.0.1' || !/^\/mcp\/[^/]+$/.test(url.pathname)) {
    throw new Error('Unexpected MCP endpoint');
  }
  return url;
}

const post = (body) => fetch(mcpUrl(), { method: 'POST', headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ jsonrpc: '2.0', ...body }), signal: AbortSignal.timeout(30000) });

async function doReview() {
  const url = mcpUrl();
  const init = await post({ id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18' } });
  const initValue = await init.json();
  const notification = await post({ method: 'notifications/initialized' });
  if (init.status !== 200 || initValue.id !== 1 || initValue.result?.protocolVersion !== '2025-06-18' ||
      notification.status !== 202 || await notification.text() !== '') throw new Error('MCP initialization failed');
  const list = await post({ id: 2, method: 'tools/list' });
  const names = (await list.json()).result?.tools.map((tool) => tool.name);
  if (list.status !== 200 || !names?.includes('read_file') || !names.includes('group_react') ||
      names.includes('group_route')) throw new Error('MCP member tool list mismatch');
  const forbidden = await post({ id: 30, method: 'tools/call', params: { name: 'group_route',
    arguments: { pass: false, message: '', members: [] } } });
  if (forbidden.status !== 200 || !(await forbidden.json()).result?.isError) {
    throw new Error('Member was allowed to perform owner submission');
  }
  const read = await post({ id: 3, method: 'tools/call', params: { name: 'read_file',
    arguments: { path: 'resource-check.txt' } } });
  const contents = (await read.json()).result;
  if (read.status !== 200 || contents?.isError ||
      !contents?.content.some(({ text }) => text?.includes('resource fixture is readable'))) {
    throw new Error('MCP file tool failed');
  }
  fs.writeFileSync(path.join(root, 'resource-mcp-url.txt'), url.href, { flag: 'wx', mode: 0o600 });
  fs.writeFileSync(path.join(root, 'resource-mcp-started'), JSON.stringify({
    initialize: init.status, notification: notification.status, list: list.status, read: read.status, ownerSubmissionDenied: true,
  }));
  for (let attempt = 0; attempt < 600 && !fs.existsSync(path.join(root, 'resource-mcp-release')); attempt++) {
    await delay(100);
  }
  if (!fs.existsSync(path.join(root, 'resource-mcp-release'))) throw new Error('Review deadline exceeded');
  const submission = await post({ id: 5, method: 'tools/call', params: {
    name: 'group_react', arguments: { pass: false, message: 'Resource review completed.' },
  } });
  if (submission.status !== 200 || (await submission.json()).result?.isError !== false) {
    throw new Error('MCP submission failed');
  }
  fs.writeFileSync(path.join(root, 'resource-mcp-delivered'), JSON.stringify({ readFileCalls: 1, submitted: true }));
}

for await (const line of readline.createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line);
  const reply = (result) => send({ id, result });
  if (method === 'initialize') reply({ serverInfo: { name: 'resource-fixture', version: '1' } });
  if (method === 'thread/start') {
    if (params.sandbox !== 'read-only') throw new Error('Expected restricted group sandbox');
    reply({ thread: { id: threadId, turns: [] }, sandbox: { type: 'readOnly', networkAccess: false } });
  }
  if (method === 'mcpServerStatus/list') {
    try {
      const list = await post({ id: 20, method: 'tools/list' });
      const tools = (await list.json()).result?.tools;
      if (!tools) throw new Error('MCP catalog missing');
      reply({ data: [{ name: 'aliasagent', tools: Object.fromEntries(tools.map((tool) => [tool.name, tool])) }] });
    } catch {
      reply({ data: [{ name: 'aliasagent', tools: {}, toolsError: 'Fixture directory failed' }] });
    }
  }
  if (method !== 'turn/start') continue;
  reply({ turn: turn('inProgress') });
  notify('turn/started', { turn: turn('inProgress') });
  try {
    await doReview();
    notify('turn/completed', { turn: turn('completed') });
  } catch {
    fs.writeFileSync(path.join(root, 'resource-mcp-failed'), 'Controlled App Server verification failed');
    notify('turn/completed', { turn: turn('failed') });
  }
}
