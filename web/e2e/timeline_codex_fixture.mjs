import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';

if (process.argv.includes('--version')) {
  console.log('codex-cli 0.171.0-alpha.13.2');
  process.exit(0);
}

const root = process.argv[2];
async function gate(step) {
  for (let attempt = 0; attempt < 600; attempt++) {
    if (fs.existsSync(path.join(root, `release-${step}`))) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error(`Timed out waiting for release-${step}`);
}

const threadId = 'timeline-thread';
const turnId = 'timeline-turn';
const send = (payload) => console.log(JSON.stringify(payload));
const notify = (method, params) => send({ method, params: { threadId, turnId, ...params } });
const turn = (status) => ({ id: turnId, status, items: [] });
function item(method, item) {
  notify(`item/${method}`, { item });
}
function delta(id, text, method = 'agentMessage') {
  notify(`item/${method}/delta`, { itemId: id, delta: text });
}

for await (const line of readline.createInterface({ input: process.stdin })) {
  const { id, method } = JSON.parse(line);
  const reply = (result) => send({ id, result });
  if (method === 'initialize') reply({ serverInfo: { name: 'timeline', version: '1' } });
  if (method === 'thread/start') reply({ thread: { id: threadId, turns: [] } });
  if (method !== 'turn/start') continue;
  reply({ turn: turn('inProgress') });
  notify('turn/started', { turn: turn('inProgress') });
  const a = { id: 'text-a', type: 'agentMessage', text: 'Timeline alpha' };
  delta(a.id, a.text);
  item('completed', a);
  await gate('tools');
  const tools = ['ok', 'bad'].map((id) => ({
    id: `codex-${id}`, type: 'commandExecution', command: `fixture-${id}`,
    cwd: root, commandActions: [], status: 'inProgress',
  }));
  for (const tool of tools) item('started', tool);
  await gate('results');
  item('completed', { ...tools[1], status: 'failed', exitCode: 7, aggregatedOutput: 'Timeline failed' });
  item('completed', { ...tools[0], status: 'completed', exitCode: 0, aggregatedOutput: 'Timeline succeeded' });
  await gate('beta');
  const b = { id: 'text-b', type: 'agentMessage', text: 'Timeline beta' };
  delta(b.id, b.text);
  await gate('done');
  item('completed', b);
  notify('turn/completed', { turn: turn('completed') });
}
