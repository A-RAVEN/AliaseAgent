// Isolated App Server fixture. The test controls when each tool completes.
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

if (process.argv.includes('--version')) {
  console.log('codex-cli 0.173.0');
  process.exit(0);
}
if (process.argv.includes('generate-json-schema')) {
  const v2 = path.join(process.argv[process.argv.indexOf('--out') + 1], 'v2');
  fs.mkdirSync(v2);
  fs.writeFileSync(path.join(v2, 'TurnStartParams.json'), JSON.stringify({ properties: { environments: { type: 'array' } } }));
  process.exit(0);
}
const root = process.argv[2];
const threadId = 'group-activity-codex-thread';
let turns = 0;
const send = message => console.log(JSON.stringify(message));
async function gate(name) {
  for (let i = 0; i < 1200; i++) {
    if (fs.existsSync(path.join(root, name))) return;
    await delay(50);
  }
  throw new Error('Fixture timed out at ' + name);
}
async function mcp(method, params = {}) {
  const config = fs.readFileSync(path.join(process.env.CODEX_HOME, 'config.toml'), 'utf8');
  const url = config.match(/^url\s*=\s*"([^"]+)"/m)?.[1];
  const response = await fetch(url, {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const { result, error } = await response.json();
  if (error || result?.isError) throw new Error('Fixture MCP request failed: ' + method);
  return result;
}
async function runTurn(turn) {
  const notify = (method, params) => send({ method, params: { threadId, turnId: turn.id, ...params } });
  const command = (id, status, exitCode) => ({
    id, type: 'commandExecution', command: 'codex-private-command-' + id,
    cwd: root, commandActions: [], status, exitCode, aggregatedOutput: 'codex-private-output-' + id,
  });
  const item = (event, obj) => notify('item/' + event, { item: obj });
  const sharedRead = {
    id: 'shared-2', type: 'mcpToolCall', server: 'aliasagent', tool: 'read_file',
    arguments: { path: 'codex-private-missing.txt' },
  };
  notify('turn/started', { turn });
  if (turns === 1) {
    item('started', command('shared-1', 'inProgress', null));
    item('started', { ...sharedRead, status: 'inProgress' });
    await gate('finish-codex-tools');
    item('completed', { type: 'reasoning', id: 'mid-run', summary: ['codex-private-thought'] });
    item('completed', { ...sharedRead, status: 'completed', result: { isError: true,
      content: [{ type: 'text', text: 'codex-private-read-error' }] } });
    item('completed', command('shared-1', 'completed', 0));
    notify('thread/goal/cleared', {});
    item('started', command('after-speech', 'inProgress', null));
    item('completed', command('after-speech', 'completed', 0));
  }
  const args = turns === 1 ? { pass: false, message: 'Codex public result' } : { pass: true, message: '' };
  await mcp('tools/call', { name: 'group_react', arguments: args });
  notify('turn/completed', { turn: { ...turn, status: 'completed' } });
}
for await (const line of readline.createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line);
  if (id == null) continue;
  const reply = result => send({ id, result });
  if (method === 'initialize') reply({ serverInfo: { name: 'group-activity', version: '1' } });
  else if (method === 'mcpServerStatus/list') {
    const { tools } = await mcp('tools/list');
    reply({ data: [{ name: 'aliasagent', authStatus: 'unsupported', tools: Object.fromEntries(tools.map(t => [t.name, t])), resources: [], resourceTemplates: [] }], nextCursor: null });
  } else if (method === 'thread/start' || method === 'thread/resume') {
    if (params.sandbox !== 'read-only') throw new Error('Expected restricted group sandbox');
    reply({ thread: { id: threadId, turns: [] }, sandbox: { type: 'readOnly', networkAccess: false } });
  }
  else if (method === 'turn/start') {
    if (JSON.stringify(params.input).includes('gateway-private-')) throw new Error('Gateway private detail was delivered to Codex');
    const turn = { id: 'activity-' + (++turns), status: 'inProgress', items: [] };
    reply({ turn });
    await runTurn(turn);
  } else send({ id, error: { code: -32601, message: 'Unknown fixture method ' + method } });
}
