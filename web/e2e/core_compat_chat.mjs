import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { Rpc, waitFor } from './real_core.mjs';

const beforeTool = 'compat-before-tool';
const afterTool = 'compat-after-tool';
const single = { key: 'single', input: 'compat-request-single' };
const assignments = [
  { key: 'amber', input: 'compat-request-amber', name: 'Amber' },
  { key: 'violet', input: 'compat-request-violet', name: 'Violet' },
];

const readCall = test => 'compat-read-' + test.key;
const sample = test => 'compat-file-' + test.key;
const delivery = test => 'compat-delivery-' + sample(test);

async function startGateway() {
  const failures = [];
  const requests = [];
  const server = http.createServer(async (request, response) => {
    try {
      assert.equal(request.method, 'POST');
      assert.equal(request.url, '/v1/messages');
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
      const tools = new Set(body.tools?.map(tool => tool.name));
      const tail = body.messages.findLastIndex(message =>
        message.role === 'user' && [single, ...assignments].some(test =>
          JSON.stringify(message.content).includes(test.input)));
      const test = [single, ...assignments].find(test =>
        JSON.stringify(body.messages[tail]?.content ?? '').includes(test.input));
      assert.ok(test, '模型请求缺少可关联的用户输入');
      const results = body.messages.slice(tail).flatMap(message => message.content)
        .filter(block => block?.type === 'tool_result' && block.tool_use_id === readCall(test));
      const router = tools.has('group_route');
      const member = tools.has('group_react');
      const blocks = [];

      if (router) {
        // 群员发布后可能再次触发群主，下一轮不再点名。
        const delivered = body.messages.slice(tail).some(message =>
          JSON.stringify(message.content).includes(delivery(test)));
        blocks.push({ name: 'group_route', id: 'compat-route-' + test.key,
          input: { pass: true, message: '', members: delivered ? [] : [test.name] } });
      } else if (results.length) {
        assert.equal(results.length, 1);
        assert.ok(!results[0].is_error);
        assert.ok(JSON.stringify(results[0].content).includes(sample(test)));
        assert.ok(assignments.filter(other => other !== test).every(other =>
          !JSON.stringify(results[0].content).includes(sample(other))));
        blocks.push(member
          ? { name: 'group_react', id: 'compat-reply-' + test.key,
              input: { pass: false, message: delivery(test) } }
          : { text: afterTool });
      } else {
        assert.ok(tools.has('read_file'));
        assert.equal(member, test !== single);
        if (test === single) blocks.push({ text: beforeTool });
        blocks.push({ name: 'read_file', id: readCall(test), input: { path: test.key + '.txt' } });
      }
      requests.push({ test, router, member, result: results.length > 0 });

      response.writeHead(200, { 'content-type': 'text/event-stream' });
      const event = (type, fields = {}) =>
        response.write('event: ' + type + '\ndata: ' + JSON.stringify({ type, ...fields }) + '\n\n');
      event('message_start', { message: {
        id: 'compat-model', role: 'assistant', type: 'message', content: [],
        model: 'e2e-model', usage: { input_tokens: 10, output_tokens: 0 },
      } });
      for (const [index, block] of blocks.entries()) {
        const { text, name, id, input } = block;
        event('content_block_start', { index, content_block: name
          ? { type: 'tool_use', name, id, input: {} }
          : { type: 'text', text: '' } });
        event('content_block_delta', { index, delta: name
          ? { type: 'input_json_delta', partial_json: JSON.stringify(input) }
          : { type: 'text_delta', text } });
        event('content_block_stop', { index });
      }
      event('message_delta', { delta: { stop_reason: blocks.at(-1).name ? 'tool_use' : 'end_turn' },
        usage: { output_tokens: 10 } });
      event('message_stop');
      response.end();
    } catch (error) {
      failures.push(error);
      response.writeHead(400).end(JSON.stringify({ error: { message: 'Invalid compatibility model request' } }));
    }
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  return {
    url: 'http://127.0.0.1:' + server.address().port, failures, requests,
    close: () => {
      server.closeAllConnections();
      return new Promise(resolve => server.close(resolve));
    },
  };
}

function prepareConfig(configPath) {
  const config = JSON.parse(fs.readFileSync(configPath, 'utf8'));
  config.agent_types.general.tools = ['read_file'];
  fs.writeFileSync(configPath, JSON.stringify(config));
  for (const test of [single, ...assignments]) {
    fs.writeFileSync(path.join(path.dirname(configPath), test.key + '.txt'), sample(test));
  }
}

function assertTool(tool, test) {
  assert.ok(tool, '缺少 read_file 工具活动');
  assert.equal(tool.toolName ?? tool.name, 'read_file');
  assert.equal(tool.status, 'done');
  assert.ok(JSON.stringify(tool.result).includes(sample(test)), '工具结果缺少对应文件内容');
}

async function assertSingleHistory(rpc, sessionId) {
  const { messages } = await rpc.request('message.query', { sessionId, pageSize: 20 });
  const prompt = messages.find(message => message.role === 'user' && message.content === single.input);
  assert.ok(prompt, '历史缺少本轮用户输入');
  const assistants = messages.filter(message => message.role === 'assistant');
  const parts = assistants.flatMap(message => message.displayParts ?? []).sort((a, b) => a.order - b.order);
  assert.deepEqual(parts.map(part => [part.kind, part.text ?? part.toolId]),
    [['text', beforeTool], ['tool', readCall(single)], ['text', afterTool]]);
  assert.ok(parts.every(part => part.turnId === prompt.id), '单聊历史展示片段必须归属原用户轮次');
  const tool = assistants.flatMap(message => message.toolCalls ?? []).find(tool => tool.id === readCall(single));
  assertTool(tool, single);
}

async function assertGroupTasks(rpc, groupId, owner, sends) {
  for (const entry of sends) {
    const { test, other, member, send } = entry;
    const task = await rpc.request('group.task.get', { groupId, clientSendId: test.key, pageSize: 50 });
    assert.equal(task.status, 'completed');
    assert.equal(task.nextCursor ?? null, null);
    assert.equal(task.receipt.status, 'completed');
    assert.equal(task.receipt.userSeq, send.triggerSeq);
    const route = task.routingDecisions.find(route => route.triggerSeq === send.triggerSeq);
    assert.ok(route, '缺少原发送的群主路由');
    assert.equal(route.ownerMemberId, owner);
    assert.equal(route.fallback, false);
    assert.deepEqual(route.selectedMemberIds, [member]);
    const tools = task.toolSummaries.filter(tool => tool.toolName === 'read_file');
    assert.equal(tools.length, 1);
    assert.equal(tools[0].memberId, member);
    assert.ok(tools[0].callId, '缺少持久化工具 ID');
    entry.toolId ??= tools[0].callId;
    assert.equal(tools[0].callId, entry.toolId);
    assert.equal(tools[0].status, 'done');
    const replies = task.publicMessages.filter(message => message.role === 'assistant');
    assert.equal(replies.length, 1);
    assert.equal(replies[0].author, member);
    assert.equal(replies[0].visibility, 'public');
    assert.equal(replies[0].content, delivery(test));
    entry.replySeq ??= replies[0].seq;
    assert.equal(replies[0].seq, entry.replySeq);
    assert.ok(task.steps.some(step => step.memberId === member && step.publicSeq === replies[0].seq),
      '任务步骤必须关联本次公开交付');
    assert.ok(!JSON.stringify([task.toolSummaries, replies]).includes(other.key),
      '派工工具或公开交付包含另一次发送的标记');
  }
  assert.equal(new Set(sends.map(entry => entry.toolId)).size, sends.length);
}

export async function runChatCompatibility({ startCore }) {
  const gateway = await startGateway();
  const options = { tempPrefix: 'aliasagent-compat-chat-', providerBaseUrl: gateway.url, prepareConfig };
  let core;
  let rpc;
  try {
    core = await startCore(options);
    rpc = await Rpc.connect(core.wsUrl);
    const workspace = core.configDir;
    const { session } = await rpc.request('session.create', { title: 'Compatibility single', workspace });
    await rpc.request('agent.send', { sessionId: session.id, text: single.input });
    await waitFor(() => rpc.events.some(event =>
      event.sessionId === session.id && event.type === 'agent.streaming' && event.data.streaming === false), '单聊轮次结束');
    const events = rpc.events.filter(event => event.sessionId === session.id);
    const positions = [
      events.findIndex(event => event.type === 'assistant.chunk' && event.data.displayPart?.text === beforeTool),
      events.findIndex(event => event.type === 'tool.call' && event.data.id === readCall(single)),
      events.findIndex(event => event.type === 'tool.result' && event.data.id === readCall(single)),
      events.findIndex(event => event.type === 'assistant.chunk' && event.data.displayPart?.text === afterTool),
      events.findIndex(event => event.type === 'agent.streaming' && event.data.streaming === false),
    ];
    assert.ok(positions.every((position, i) => position >= 0 && (!i || positions[i - 1] < position)),
      '单聊流事件必须依序出现文字、工具调用、工具结果、续写和完成');
    assertTool(events[positions[2]].data, single);
    const userEvent = events.find(event => event.type === 'user.message');
    assert.equal(userEvent?.data.content, single.input);
    assert.ok(positions.slice(0, 4).every(index =>
      events[index].data.displayPart?.turnId === userEvent.data.id));
    await assertSingleHistory(rpc, session.id);

    const { group } = await rpc.request('group.create', { owner: {name:'Coordinator', templateName:'general'},
      title: 'Compatibility dispatch', workspace, reactionsEnabled: true, maxRounds: 3,
    });
    const addMember = async name => (await rpc.request('group.member.add', {
      groupId: group.id, name, templateName: 'general',
    })).member.id;
    const owner = group.ownerMemberId;
    await rpc.request('group.update', { groupId: group.id, ownerMemberId: owner });
    const sends = [];
    for (const [index, test] of assignments.entries()) {
      sends.push({ test, other: assignments[1 - index], member: await addMember(test.name) });
    }
    for (const entry of sends) {
      const { test } = entry;
      entry.send = await rpc.request('group.send', { groupId: group.id, text: test.input, clientSendId: test.key });
      assert.equal(entry.send.status, 'started');
      assert.ok(Number.isInteger(entry.send.triggerSeq));
      const params = { groupId: group.id, clientSendId: test.key, pageSize: 50 };
      await waitFor(async () => {
        const task = await rpc.request('group.task.get', params);
        return !['running', 'queued', 'accepted'].includes(task.status);
      }, '群任务结束 ' + test.key);
      await assertGroupTasks(rpc, group.id, owner, [entry]);
      const memberRequests = gateway.requests.filter(request => request.test === test && request.member);
      assert.deepEqual(memberRequests.map(request => request.result), [false, true]);
    }
    assert.notEqual(sends[0].send.triggerSeq, sends[1].send.triggerSeq);
    rpc.close();
    rpc = await Rpc.connect(core.wsUrl);
    await assertGroupTasks(rpc, group.id, owner, sends);
    const modelRequestsBeforeReplay = gateway.requests.length;
    for (const { test, send } of sends) {
      const replay = await rpc.request('group.send', {
        groupId: group.id, text: test.input, clientSendId: test.key,
      });
      assert.equal(replay.status, 'started');
      assert.equal(replay.triggerSeq, send.triggerSeq);
      assert.equal(replay.receipt?.status, 'completed');
    }
    await assertGroupTasks(rpc, group.id, owner, sends);
    const { messages } = await rpc.request('message.query', { sessionId: group.id, pageSize: 20 });
    for (const { test } of sends) {
      assert.equal(messages.filter(message => message.role === 'user' && message.content === test.input).length, 1);
      assert.equal(messages.filter(message => message.role === 'assistant' && message.content === delivery(test)).length, 1);
    }
    assert.equal(gateway.requests.length, modelRequestsBeforeReplay);
    rpc.close();
    const restartRoot = core.tempRoot;
    await core.stop({ keepData: true });
    core = await startCore({ ...options, restartRoot });
    rpc = await Rpc.connect(core.wsUrl);
    await assertSingleHistory(rpc, session.id);
    await assertGroupTasks(rpc, group.id, owner, sends);
    return {
      single: { stream: ['text', 'tool.call', 'tool.result', 'text', 'streaming stopped'],
        tool: 'read_file', historyVerified: true, restartVerified: true },
      group: { dispatches: sends.map(({ test }) => ({ member: test.name, tool: 'read_file',
        publicDeliveryVerified: true })), reconnectVerified: true, replayDeduplicated: true, restartVerified: true },
    };
  } catch (error) {
    throw gateway.failures[0] ?? error;
  } finally {
    rpc?.close();
    try {
      await core?.stop();
    } finally {
      await gateway.close();
    }
  }
}
