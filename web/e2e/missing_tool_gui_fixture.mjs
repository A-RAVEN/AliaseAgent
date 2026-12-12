import assert from 'node:assert/strict';
import fs from 'node:fs';
import { insertSessionRow, openTempDb, Rpc, startRealCore } from './real_core.mjs';

const [provider, ...workerArgs] = process.argv.slice(2);
const url = new URL(provider);
assert.ok(url.protocol === 'http:' && url.hostname === '127.0.0.1',
  'Pass a loopback provider URL');
assert.ok(workerArgs.length === 0 || workerArgs.length === 3,
  'Optional candidate args are host, Dart VM, and worker kernel');
const [host, vm, worker] = workerArgs.map(file => fs.realpathSync.native(file));
const tool = 'qa_retired_legacy_tool';
const template = 'qa-legacy-missing-tool';
const session = 'qa-missing-tool-history';
const coreCommand = host ? { executable: host, args: ['--worker', vm, `--worker-arg=${worker}`] } : undefined;

const core = await startRealCore({
  tempPrefix: 'aliasagent-missing-tool-fixture-',
  coreCommand,
  providerBaseUrl: url.origin,
  prepareConfig(configPath) {
    const config = JSON.parse(fs.readFileSync(configPath));
    config.providers['e2e-provider'].api_key = 'qa-loopback-demo';
    const healthy = config.agent_types.general;
    Object.assign(healthy, { model: 'qa-chat-vision', tools: [] });
    config.agent_types[template] = { ...healthy, tools: [tool] };
    fs.writeFileSync(configPath, JSON.stringify(config));
  },
});
try {
  const db = await openTempDb(core.dbPath);
  try {
    insertSessionRow(db, { id: session, title: '历史模板缺工具验收', agentType: template });
  } finally {
    db.close();
  }
  const rpc = await Rpc.connect(core.wsUrl);
  try {
    const catalog = await rpc.request('template.list');
    assert.deepEqual(catalog.templates.find(({ name }) => name === template)?.tools, [tool]);
    assert.ok(!catalog.tools.includes(tool));
    const { sessions } = await rpc.request('session.list');
    assert.ok(sessions.some(({ id, agentType }) => id === session && agentType === template));
  } finally {
    rpc.close();
  }
  console.log(`缺工具历史会话验收入口 ${core.url}`);
  console.log('打开「历史模板缺工具验收」并点击实际提示中的换模板或编辑模板。回车关闭这一独立测试核心。');
  await new Promise(resolve => {
    process.stdin.once('data', resolve);
    process.stdin.once('end', resolve);
    process.stdin.resume();
  });
  process.stdin.pause();
} finally {
  await core.stop();
}
