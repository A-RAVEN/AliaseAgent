import readline from 'node:readline';

if (process.argv.includes('--version')) {
  console.log('codex-cli 0.171.0-alpha.13.2');
  process.exit(0);
}

const threadId = 'wizard-disposable-thread';
const turnId = 'wizard-disposable-turn';
const send = (value) => console.log(JSON.stringify(value));
const turn = (status) => ({ id: turnId, status, items: [] });
const notify = (method, params) => send({ method, params: { threadId, turnId, ...params } });

for await (const line of readline.createInterface({ input: process.stdin })) {
  const { id, method } = JSON.parse(line);
  const respond = (result) => send({ id, result });
  if (method === 'initialize') respond({ serverInfo: { name: 'wizard-local-fixture', version: '1' } });
  if (method === 'thread/start') respond({ thread: { id: threadId, turns: [] } });
  if (method !== 'turn/start') continue;
  respond({ turn: turn('inProgress') });
  notify('turn/started', { turn: turn('inProgress') });
  const item = { id: 'wizard-reply', type: 'agentMessage', text: '本地 Codex 验收夹具已回复。' };
  notify('item/agentMessage/delta', { itemId: item.id, delta: item.text });
  notify('item/completed', { item });
  notify('turn/completed', { turn: turn('completed') });
}
