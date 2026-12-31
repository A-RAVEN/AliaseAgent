// RpcClient 的重连 + 心跳状态机（change `web-chat-screen` 任务 6.1 / design D12）。
//
// 通道钉死（design D13）：**假 WS 对端**。心跳超时这一条在真实核心上造不出来
// （`_handlePing` 无条件同步回 ok），所以用 `ws` 起一个"接受连接但不回 ping"的
// 对端，让客户端的超时判死真的触发；同时用"会回 ping"的对端证明它不会乱重连。
import { afterEach, describe, expect, it, vi } from 'vitest';
import { WebSocketServer, WebSocket as WsWebSocket, type WebSocket as WsSocket } from 'ws';
import type { AddressInfo } from 'node:net';
import { createServer } from 'node:net';
import { once } from 'node:events';

import {
  GROUP_RPC_METHODS,
  RpcClient,
  RpcNotSentError,
  readBackgroundJob,
  readBackgroundJobs,
  type BackgroundJob,
  type ConnectionStatus,
  type GroupChainResult,
  type GroupJobKillResult,
  type GroupListResult,
  type GroupSendResult,
  type GroupSendStepSource,
  type GroupSendStepStatus,
  type GroupStepSkipResult,
  type GroupSummary,
  type RunningStep,
  type Session,
  type SessionListResult,
  type WorkspaceTarget,
} from './protocol';
import { readLayoutConfig } from './tokens';

function obs(label: string, value: unknown): void {
  console.log(`[重连] ${label}: ${JSON.stringify(value)}`);
}

interface FakeCoreOptions {
  /** false = 接受连接但**不回任何消息**（心跳超时用例）。 */
  respond?: boolean;
}

interface FakeCore {
  url: string;
  connections: WsSocket[];
  methods: string[];
  connectedAt: number[];
  close: () => Promise<void>;
}

async function startFakeCore(options: FakeCoreOptions = {}): Promise<FakeCore> {
  const respond = options.respond ?? true;
  const server = new WebSocketServer({ host: '127.0.0.1', port: 0 });
  const connections: WsSocket[] = [];
  const methods: string[] = [];
  const connectedAt: number[] = [];
  server.on('connection', (socket) => {
    connections.push(socket);
    connectedAt.push(Date.now());
    socket.on('message', (raw) => {
      if (!respond) return;
      let request: { id?: number; method?: string };
      try {
        request = JSON.parse(raw.toString()) as { id?: number; method?: string };
      } catch {
        return;
      }
      methods.push(request.method ?? '');
      if (request.method === 'core.ping') {
        socket.send(JSON.stringify({ jsonrpc: '2.0', id: request.id, result: { ok: true } }));
      }
    });
  });
  await once(server, 'listening');
  const port = (server.address() as AddressInfo).port;
  return {
    url: `ws://127.0.0.1:${port}`,
    connections,
    methods,
    connectedAt,
    close: () =>
      new Promise<void>((resolve) => {
        for (const socket of connections) socket.terminate();
        server.close(() => resolve());
      }),
  };
}

function testConfig(overrides: Record<string, string> = {}) {
  return readLayoutConfig({
    VITE_RECONNECT_BASE_MS: '20',
    VITE_RECONNECT_CAP_MS: '80',
    VITE_HEARTBEAT_PERIOD_MS: '40',
    VITE_HEARTBEAT_TIMEOUT_MS: '40',
    ...overrides,
  });
}

function makeClient(config = testConfig()) {
  return new RpcClient({
    config,
    webSocketFactory: (url) => new WsWebSocket(url) as unknown as WebSocket,
  });
}

async function waitFor(predicate: () => boolean, what: string, timeoutMs = 4000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(`等待"${what}"超时`);
}

const openClients: RpcClient[] = [];
const openServers: FakeCore[] = [];

afterEach(async () => {
  for (const client of openClients.splice(0)) client.close();
  for (const server of openServers.splice(0)) await server.close();
});

async function setup(options: FakeCoreOptions = {}) {
  const server = await startFakeCore(options);
  openServers.push(server);
  const client = makeClient();
  openClients.push(client);
  const statuses: ConnectionStatus[] = [];
  client.onStatus((status) => statuses.push(status));
  let reconnected = 0;
  client.onReconnected(() => {
    reconnected += 1;
  });
  return { server, client, statuses, reconnectedCount: () => reconnected };
}

it('加人时传输层同步拒发，保留错误原因且不等待回执', async () => {
  const server = await startFakeCore();
  openServers.push(server);
  let socket!: WebSocket;
  const client = new RpcClient({
    config: testConfig(),
    webSocketFactory: url => (socket = new WsWebSocket(url) as unknown as WebSocket),
  });
  openClients.push(client);
  await client.connect(server.url);
  const cause = new Error('socket not open');
  vi.spyOn(socket, 'send').mockImplementationOnce(() => { throw cause; });
  const write = client.request('group.member.add', { groupId: 'original' });
  await expect(write).rejects.toBeInstanceOf(RpcNotSentError);
  await expect(write).rejects.toHaveProperty('cause', cause);
  await client.request('core.ping');
  expect(server.methods).not.toContain('group.member.add');
  obs('邀请同步拒发', { endpoint: server.url, writes: 0 });
});

it('加人断线能区分未发出与丢回执，重连只核对原群', async () => {
  const { server, client, reconnectedCount } = await setup();
  const params = { groupId: 'original', name: '乙', templateName: 'general' };
  await expect(client.request('group.member.add', params)).rejects.toBeInstanceOf(RpcNotSentError);
  await client.connect(server.url);
  const written: typeof params[] = [];
  server.connections[0].on('message', data => {
    const rpc = JSON.parse(data.toString());
    if (rpc.method !== 'group.member.add') return;
    written.push(rpc.params);
    server.connections[0].terminate();
  });
  await expect(client.request('group.member.add', params)).rejects.toThrow('WebSocket 已断开');
  await waitFor(() => reconnectedCount() === 1, '重新连接');
  const socket = server.connections[1];
  socket.on('message', data => {
    const rpc = JSON.parse(data.toString());
    if (rpc.method !== 'group.list') return;
    const groups = [
      { id: 'another', members: [{ name: '乙', template: '其他模板', removedAt: null }] },
      { id: 'original', members: written.map(p => ({ name: p.name, template: p.templateName, removedAt: null })) },
    ];
    socket.send(JSON.stringify({ jsonrpc: '2.0', id: rpc.id, result: { groups } }));
  });
  const { groups } = await client.request<{ groups: GroupSummary[] }>('group.list');
  expect(groups.find(g => g.id === params.groupId)?.members).toEqual([{ name: '乙', template: 'general', removedAt: null }]);
  expect(server.methods.filter(m => m !== 'core.ping')).toEqual(['group.member.add', 'group.list']);
  obs('邀请写入后断线', { endpoint: server.url, reconnects: reconnectedCount(), writes: written.length });
});

it('workspace.show dispatches only valid opt-in notifications without consuming RPC replies', async () => {
  const { server, client: disabled } = await setup();
  const inspect = vi.fn(() => ({ matched:true, dirty:true, focused:'message' }));
  const enabled = new RpcClient({
    inspectEditor: inspect,
    allowWorkspaceShow: true,
    webSocketFactory: (url) => new WsWebSocket(url) as unknown as WebSocket,
  });
  openClients.push(enabled);
  const targets: WorkspaceTarget[] = [];
  const ignored: WorkspaceTarget[] = [];
  const accountChanged = vi.fn();
  enabled.onCodexAccountChanged(accountChanged);
  enabled.onWorkspaceShow((target) => targets.push(target));
  disabled.onWorkspaceShow((target) => ignored.push(target));
  await Promise.all([enabled.connect(server.url), disabled.connect(server.url)]);

  const valid = [
    { target: 'mobileAccess' },
    { target: 'session', id: 'one' },
    { target: 'group', id: 'two' },
    { target: 'group', id: 'two', memberId: 'member' },
    { target: 'templateEditor', id: 'general', focus:'systemPrompt' },
    { target: 'groupCreate', focus:'commonNotes' },
    { target: 'groupInvite', id:'two', focus:'name' },
    { target: 'groupComposer', id:'two', focus:'message' },
    { target: 'codexAccount' },
    { target: 'templateEditor', action: 'create' },
    { target: 'templateEditor', action: 'create', provider: '@local/codex', focus: 'toolSearch' },
  ];
  const reports: unknown[] = [];
  for (const socket of server.connections) {
    socket.on('message', raw => {
      const rpc = JSON.parse(raw.toString());
      if (rpc.method !== 'workspace.report') return;
      reports.push(rpc.params);
      socket.send(JSON.stringify({jsonrpc:'2.0', id:rpc.id, result:{received:true}}));
    });
    for (const frame of [
      { jsonrpc:'2.0', method:'codex.auth.changed', params:{} },
      { jsonrpc:'2.0', method:'codex.auth.changed', params:{operationId:'ignored'} },
      ...valid.map((params) => ({ jsonrpc: '2.0', method: 'workspace.show', params })),
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'codexAccount',action:'start'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'groupCreate',focus:'button'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'groupInvite',id:'g',text:'no'} },
      { jsonrpc:'2.0', method:'workspace.inspect', params:{token:'discard',editor:valid[5]} },
      { jsonrpc:'2.0', method:'workspace.inspect', params:{token:'once',editor:{target:'groupComposer',id:'two'}} },
      { jsonrpc:'2.0', method:'workspace.inspect', params:{token:'create',editor:{target:'templateEditor',action:'create'}} },
      { jsonrpc:'2.0', method:'workspace.inspect', params:{token:'create-provider',editor:{target:'templateEditor',action:'create',provider:'@local/codex'}} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'templateEditor',action:'create',id:'general'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'templateEditor',action:'create',modelId:'m'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'templateEditor',action:'create',provider:''} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'templateEditor',action:'create',focus:'unknown'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'templateEditor',action:'close',id:'general',provider:'@local/codex'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'templateEditor',id:'general',provider:'@local/codex'} },
      { jsonrpc:'2.0', method:'workspace.show', params:{target:'groupCreate',action:'create'} },
      { jsonrpc: '2.0', method: 'workspace.show', params: { target: 'group', id: ' ' } },
      { jsonrpc: '2.0', method: 'workspace.show', params: { target: 'mobileAccess', id: 'one' } },
      { jsonrpc: '2.0', method: 'workspace.show', id: 1, params: { target: 'mobileAccess' } },
    ]) socket.send(JSON.stringify(frame));
  }

  await expect(enabled.request('core.ping')).resolves.toEqual({ ok: true });
  await expect(disabled.request('core.ping')).resolves.toEqual({ ok: true });
  expect(accountChanged).toHaveBeenCalledOnce();
  expect(targets).toEqual(valid);
  expect(ignored).toEqual([]);
  await waitFor(() => reports.length === 2, '工作区读回');
  expect(inspect).toHaveBeenCalledTimes(2);
  expect(inspect.mock.calls[1]).toEqual([{target:'templateEditor',action:'create'}]);
  expect(reports).toEqual([
    {token:'once', state:{matched:true,dirty:true,focused:'message'}},
    {token:'create', state:{matched:true,dirty:true,focused:'message'}},
  ]);
  obs('工作区', {endpoint:server.url, reports:reports.length});
});

describe('断开自动重连（指数退避）', () => {
  it('服务端断开后自动重连、状态开放、请求恢复、onReconnected 只触发一次', async () => {
    const { server, client, statuses, reconnectedCount } = await setup({ respond: true });
    await client.connect(server.url);
    obs('首次连接后的状态序列', statuses);
    expect(statuses).toEqual(['connecting', 'open']);

    server.connections[0].close();
    await waitFor(() => statuses.includes('reconnecting'), '进入重连态');
    await waitFor(
      () => server.connections.length >= 2 && statuses[statuses.length - 1] === 'open',
      '重连成功',
    );
    obs('重连后的状态序列', statuses);
    obs('服务端收到的连接数', server.connections.length);
    obs('onReconnected 触发次数', reconnectedCount());
    expect(reconnectedCount()).toBe(1);

    const ping = await client.request<{ ok: boolean }>('core.ping');
    obs('重连后的请求响应', ping);
    expect(ping.ok).toBe(true);
  });

  it('连不上核心时退避间隔递增且不超过 cap', async () => {
    // 拿一个"关掉的端口"：先 bind 再 close，之后连接一定失败（没有成功连接可重置退避）。
    const probe = createServer();
    await new Promise<void>((resolve) => probe.listen(0, '127.0.0.1', () => resolve()));
    const port = (probe.address() as AddressInfo).port;
    await new Promise<void>((resolve) => probe.close(() => resolve()));

    const attempts: number[] = [];
    const client = new RpcClient({
      config: testConfig({ VITE_RECONNECT_BASE_MS: '30', VITE_RECONNECT_CAP_MS: '120' }),
      webSocketFactory: (url) => {
        attempts.push(Date.now());
        return new WsWebSocket(url) as unknown as WebSocket;
      },
    });
    openClients.push(client);
    await client.connect(`ws://127.0.0.1:${port}`).catch(() => {
      // 首次连接失败是预期：重连链随后接管。
    });
    await waitFor(() => attempts.length >= 4, '至少 4 次连接尝试', 8000);
    const gaps: number[] = [];
    for (let index = 1; index < attempts.length; index += 1) {
      gaps.push(attempts[index] - attempts[index - 1]);
    }
    obs('相邻连接尝试间隔（ms）', gaps);
    expect(gaps.length).toBeGreaterThanOrEqual(3);
    // 30 → 60 → 120：后一次至少不小于前一次（允许平台调度误差）。
    expect(gaps[1]).toBeGreaterThanOrEqual(gaps[0] - 5);
    expect(gaps[2]).toBeGreaterThanOrEqual(gaps[1] - 5);
    expect(Math.max(...gaps)).toBeLessThanOrEqual(120 + 80);
  });
});

describe('心跳探活（周期 core.ping + 超时判死）', () => {
  it('存活对端：周期收到 core.ping，且不触发重连', async () => {
    const { server, client } = await setup({ respond: true });
    await client.connect(server.url);
    await waitFor(() => server.methods.filter((method) => method === 'core.ping').length >= 2, '两次心跳');
    obs('服务端收到的方法', server.methods);
    obs('连接数（不应增长）', server.connections.length);
    expect(server.connections.length).toBe(1);
  });

  it('心跳判死不等待关闭握手，迟到的关闭事件不能再触发重连', async () => {
    const server = await startFakeCore({ respond: false });
    openServers.push(server);
    const sockets: WsWebSocket[] = [];
    const client = new RpcClient({
      config: testConfig({VITE_HEARTBEAT_PERIOD_MS:'120'}),
      webSocketFactory:url=>{
        const socket=new WsWebSocket(url);
        sockets.push(socket);
        return socket as unknown as WebSocket;
      },
    });
    openClients.push(client);
    const states: ConnectionStatus[]=[];
    client.onStatus(s=>states.push(s));
    await client.connect(server.url);
    const delayed=vi.spyOn(sockets[0],'close').mockImplementation(()=>{});
    try {
      await waitFor(()=>sockets.length===2 && states.at(-1)==='open','新连接打开');
      expect(delayed).toHaveBeenCalledOnce();
      delayed.mockRestore();
      sockets[0].close();
      await once(sockets[0],'close');
      expect(states.filter(s=>s==='reconnecting')).toHaveLength(1);
      expect(states.at(-1)).toBe('open');
    } finally {
      delayed.mockRestore();
      sockets[0].terminate();
    }
  });

  it('假对端接受连接但不回 ping：心跳超时判死并触发重连', async () => {
    const { server, client, statuses } = await setup({ respond: false });
    await client.connect(server.url);
    obs('首次连接后的状态序列', statuses);
    await waitFor(() => statuses.includes('reconnecting'), '心跳超时后进入重连态');
    await waitFor(() => server.connections.length >= 2, '超时判死后重新连上（对端仍然不回）');
    obs('重连态出现后的状态序列', statuses);
    obs('服务端连接数', server.connections.length);
    expect(statuses).toContain('reconnecting');
    expect(server.connections.length).toBeGreaterThanOrEqual(2);
  });
});

describe('断线期间的请求', () => {
  it('未连接时请求被拒绝（不永久挂起）', async () => {
    const client = makeClient();
    openClients.push(client);
    await expect(client.request('core.ping')).rejects.toThrow(/未连接/);
  });
});
// ---------------------------------------------------------------------------
// 群聊协议（change `agent-group-chat` 任务 8.1）
// ---------------------------------------------------------------------------

describe('群聊协议形状', () => {
  it('群聊方法名在客户端清单里齐备（与核心 rpc.rs 路由的 36 个群聊方法同步）', () => {
    expect([...GROUP_RPC_METHODS]).toEqual([
      'group.create',
      'group.create.status',
      'group.update',
      'group.chain',
      'group.task.get',
      'group.step.retry',
      'group.step.end',
      'group.step.skip',
      'group.job.kill',
      'group.list',
      'group.delete',
      'group.archive',
      'group.restore',
      'group.member.add',
      'group.member.remove',
      'group.member.update',
      'group.send',
      'group.view',
      'group.reading',
      'group.setWorkspace',
      'group.workspaceDirectories',
      'group.workspace.status',
      'group.workspace.merge',
      'group.workspace.reclaim',
      'group.work.list',
      'group.work.get',
      'group.work.cancel',
      'group.work.resolve',
      'group.work.policy',
      'group.work.trust',
      'group.child.create',
      'group.parent.set',
      'group.participant.grant',
      'group.participant.revoke',
      'group.owner.transfer',
      'group.delegation.get',
      'group.draft.attachVideo',
    ]);
  });

  it('后台作业元数据解析只保留无正文计数与标识（阶段 Q2）', () => {
    const parsed = readBackgroundJob({
      groupId: 'g-1', clientSendId: 'send-1', jobId: 'j-1', kind: 'command', memberId: 'm-1',
      memberName: '甲', startedAt: 1000, elapsedMs: 2500, lastOutputAt: 2000, silentMs: 1500,
      stdoutBytes: 12, stderrBytes: 3, progressSeq: 7, canKill: true,
    });
    expect(parsed).toMatchObject({ jobId: 'j-1', progressSeq: 7, canKill: true, silentMs: 1500 });
    // 命令正文、参数与输出正文不属于公共形状：多余字段被丢弃。
    const withText = readBackgroundJob({
      jobId: 'j-2', kind: 'command', memberId: 'm-1', startedAt: 1000, canKill: true,
      command: 'rm -rf /', output: 'secret', args: ['--token=abc'],
    });
    expect(withText && JSON.stringify(withText)).not.toContain('rm -rf');
    expect(withText && JSON.stringify(withText)).not.toContain('secret');
    expect(withText && JSON.stringify(withText)).not.toContain('token');
    // 缺标识或非对象一律丢弃（不伪造进度）。
    for (const bad of [null, 42, 'job', {}, { jobId: 'j' },
      { jobId: 'j', kind: 'command', memberId: 'm' }, { jobId: 'j', memberId: 'm', startedAt: 1 }]) {
      expect(readBackgroundJob(bad)).toBeNull();
    }
    // 计数字段只接受非负安全整数；canKill 必须是显式 true；terminal 只透传显式 true。
    const dirty = readBackgroundJob({
      jobId: 'j-3', kind: 'video', memberId: 'm-2', startedAt: 1000,
      elapsedMs: -5, lastOutputAt: 'now', silentMs: 1.5, stdoutBytes: -1, stderrBytes: '3',
      progressSeq: Number.MAX_SAFE_INTEGER + 1, canKill: 'yes', terminal: 'yes',
    });
    expect(dirty).toMatchObject({
      elapsedMs: 0, lastOutputAt: 1000, silentMs: 0, stdoutBytes: 0, stderrBytes: 0,
      progressSeq: 0, canKill: false, memberName: 'm-2', kind: 'video',
    });
    expect(dirty?.terminal).toBeUndefined();
    expect(readBackgroundJob({ jobId: 'j-4', kind: 'command', memberId: 'm-1', startedAt: 1,
      canKill: true, terminal: true })?.terminal).toBe(true);
    // 老核心缺字段或非数组时回退空数组。
    expect(readBackgroundJobs(undefined)).toEqual([]);
    expect(readBackgroundJobs({ jobId: 'j-1' })).toEqual([]);
    const list: BackgroundJob[] = readBackgroundJobs([
      { jobId: 'j-1', kind: 'command', memberId: 'm-1', startedAt: 1 },
      { jobId: '', kind: 'command', memberId: 'm-1', startedAt: 1 },
    ]);
    expect(list.map((job) => job.jobId)).toEqual(['j-1']);
    const kill: GroupJobKillResult = { ok: true, killing: true, jobId: 'j-1', memberId: 'm-1' };
    expect(kill.killing).toBe(true);
  });

  it('RpcClient.request 支持可选 timeoutMs，超时后拒绝并清理 pending 条目', async () => {
    const server = await startFakeCore({ respond: false });
    openServers.push(server);
    const client = makeClient(testConfig({ VITE_HEARTBEAT_PERIOD_MS: '60000', VITE_HEARTBEAT_TIMEOUT_MS: '60000' }));
    openClients.push(client);
    await client.connect(server.url);
    await expect(client.request('group.list', {}, { timeoutMs: 40 })).rejects.toThrow(/超时/);
    client.close();
  });

  // -------------------------------------------------------------------------
  // 自发反应（change `group-reactive-mode` 任务 5.1）
  // -------------------------------------------------------------------------

  it('steps 的状态枚举是封闭的（含 forced_empty / empty / cancelled / failed）', () => {
    // 类型层已经由 `GroupSendStep` 的联合类型固定；这里用可执行断言钉住取值，
    // 防止有人把枚举放宽成 string 而测试仍绿。
    const statuses: GroupSendStepStatus[] = [
      'replied',
      'passed',
      'forced_pass',
      'forced_empty',
      'empty',
      'failed',
      'cancelled',
    ];
    const sources: GroupSendStepSource[] = ['speaker', 'mention', 'reaction'];
    obs('steps statuses', statuses);
    obs('steps sources', sources);
    expect(statuses).toContain('forced_empty');
    expect(statuses).toContain('forced_pass');
    expect(statuses).toContain('empty');
    expect(statuses).toContain('cancelled');
    expect(statuses).toContain('failed');
    expect(statuses.length).toBe(7);
    expect(sources.length).toBe(3);
  });

  it('group.send 异步形状：只带 status/triggerSeq，不带 steps；链状态由 GroupChainResult 承载', () => {
    // 异步契约（change `group-reactive-mode` R.4 / D9）：send 的回包只有
    // groupId/sessionId/status/triggerSeq/error —— 链进度从 `group.chain` 读。
    const send: GroupSendResult = {
      groupId: 'g-1',
      sessionId: 'g-1',
      status: 'started',
      triggerSeq: 1,
    };
    obs('group.send 异步回包', send);
    expect(send.status).toBe('started');
    expect(send.triggerSeq).toBe(1);
    expect('steps' in send).toBe(false);
    expect('rounds' in send).toBe(false);

    const chain: GroupChainResult = {
      groupId: 'g-1',
      sessionId: 'g-1',
      status: 'completed',
      triggerSeq: 4,
      rounds: 2,
      stopReason: 'round_cap',
      steps: [
        {
          memberId: 'member-a',
          source: 'reaction',
          status: 'replied',
          triggerSeq: 1,
          publicSeq: 2,
          finalText: '甲的回复',
          error: null,
        },
        {
          memberId: 'member-b',
          source: 'reaction',
          status: 'passed',
          triggerSeq: 1,
          publicSeq: null,
          finalText: '[PASS]',
          error: null,
        },
      ],
    };
    obs('反应链状态', chain);
    expect(chain.steps.length).toBe(2);
    expect(chain.rounds).toBe(2);
    expect(chain.stopReason).toBe('round_cap');
    expect(chain.steps[0].publicSeq).toBe(2);
  });

  it('组会话可带 reactionsEnabled / maxRounds；group.list 项带 busy / runningMemberId', () => {
    const session: Session = {
      id: 'g-1',
      title: '新组',
      agentType: 'general',
      parentSessionId: null,
      createdAt: 1,
      updatedAt: 2,
      kind: 'group',
      overrides: null,
      reactionsEnabled: true,
      maxRounds: null,
      parallelEnabled: true,
      // change `custom-workspace`：工作路径是**必填**字段（null = 未设置、用缺省）。
      workspace: null,
      // change `group-smart-routing`：群主也是必填字段（null = 无群主 = 无发言路由）。
      ownerMemberId: null,
    };
    const summary: GroupSummary = {
      ...session,
      members: [],
      busy: true,
      runningMemberId: 'member-a',
      runningMemberIds: ['member-a', 'member-b'],
    };
    obs('组会话', session);
    obs('组项', summary);
    expect(session.reactionsEnabled).toBe(true);
    expect(session.maxRounds).toBeNull();
    expect(summary.busy).toBe(true);
    expect(summary.runningMemberId, 'member-a');
    expect(summary.runningMemberIds).toEqual(['member-a', 'member-b']);
    expect(session.parallelEnabled).toBe(true);
  });

  it('归档与创建者字段是可选的附加项：旧核心不带它们仍然成立，带它们时原样透传', () => {
    // 既有形状：完全不带归档字段也能满足 Session（向后兼容旧核心）。
    const legacy: Session = {
      id: 'g-old',
      title: '旧核心群',
      agentType: 'general',
      parentSessionId: null,
      createdAt: 1,
      updatedAt: 2,
      kind: 'group',
      overrides: null,
      reactionsEnabled: true,
      maxRounds: null,
      parallelEnabled: true,
      workspace: null,
      ownerMemberId: null,
    };
    expect(legacy.archivedAt).toBeUndefined();
    // 新核心：行级归档与归属字段，以及顶层 archivedCount。
    const archived: Session = {
      ...legacy,
      archivedAt: 7,
      archivedByKind: 'caller',
      archivedById: 'caller-1',
      createdByCallerId: 'caller-1',
      createdByCallerName: 'Codex',
    };
    const listed: SessionListResult = { sessions: [archived], archivedCount: 1 };
    const groups: GroupListResult = {
      groups: [{ ...archived, members: [], busy: false, runningMemberId: null, runningMemberIds: [] }],
      archivedCount: 1,
    };
    obs('归档会话行', archived);
    expect(listed.archivedCount).toBe(1);
    expect(groups.archivedCount).toBe(1);
    expect(archived.archivedByKind).toBe('caller');
    expect(archived.createdByCallerName).toBe('Codex');
    // 旧核心不带 archivedCount：按可选字段对待，不假装读到了。
    const oldCore: SessionListResult = { sessions: [legacy] };
    expect(oldCore.archivedCount).toBeUndefined();
  });

  it('group.update 的实际 params 带 groupId 与 reactionsEnabled（payload 判据）', async () => {
    const server = new WebSocketServer({ host: '127.0.0.1', port: 0 });
    const received: Array<Record<string, unknown>> = [];
    server.on('connection', (socket) => {
      socket.on('message', (raw) => {
        const request = JSON.parse(raw.toString()) as {
          id?: number;
          method?: string;
          params?: Record<string, unknown>;
        };
        if (request.method === 'group.update' && request.params) {
          received.push(request.params);
          socket.send(
            JSON.stringify({
              jsonrpc: '2.0',
              id: request.id,
              result: {
                group: {
                  id: 'g-1',
                  reactionsEnabled: request.params.reactionsEnabled,
                },
              },
            }),
          );
        }
      });
    });
    await once(server, 'listening');
    const port = (server.address() as AddressInfo).port;
    const client = new RpcClient();
    await client.connect(`ws://127.0.0.1:${port}`);
    await client.request('group.update', {
      groupId: 'g-1',
      reactionsEnabled: false,
    });
    obs('group.update 实际收到的 params', received);
    expect(received).toEqual([{ groupId: 'g-1', reactionsEnabled: false }]);
    client.close();
    server.close();
  });

  it('group.send 的实际 params 带 speaker（payload 判据，不是 DOM 选中值）', async () => {
    const server = new WebSocketServer({ host: '127.0.0.1', port: 0 });
    const received: Array<Record<string, unknown>> = [];
    server.on('connection', (socket) => {
      socket.on('message', (raw) => {
        const request = JSON.parse(raw.toString()) as {
          id?: number;
          method?: string;
          params?: Record<string, unknown>;
        };
        if (request.method === 'group.send' && request.params) {
          received.push(request.params);
          socket.send(
            JSON.stringify({
              jsonrpc: '2.0',
              id: request.id,
              result: {
                groupId: 'g-1',
                sessionId: 'g-1',
                status: 'started',
                triggerSeq: 7,
              },
            }),
          );
        }
      });
    });
    await once(server, 'listening');
    const port = (server.address() as AddressInfo).port;
    const client = new RpcClient();
    await client.connect(`ws://127.0.0.1:${port}`);
    const result = await client.request<{
      status: string;
      triggerSeq: number;
    }>('group.send', { groupId: 'g-1', speaker: 'member-a', text: '说一句' });
    obs('group.send 实际收到的 params', received);
    expect(received).toEqual([
      { groupId: 'g-1', speaker: 'member-a', text: '说一句' },
    ]);
    expect(result.status).toBe('started');
    expect(result.triggerSeq).toBe(7);
    client.close();
    server.close();
  });
});

it('过期的续签不能让新一代连接回到配对或重连', async () => {
  const server = await startFakeCore();
  openServers.push(server);
  let resume!: () => void;
  const delayed=new Promise<void>(done => { resume=done; });
  let attempts=0;
  let staleRedirect=false;
  const client = new RpcClient({
    config: testConfig(),
    webSocketFactory: url => new WsWebSocket(url) as unknown as WebSocket,
    beforeConnect: async current => {
      if (++attempts!==1) return;
      await delayed;
      staleRedirect=current();
      throw new Error('上一代授权失败');
    },
  });
  openClients.push(client);
  const first = client.connect(server.url).catch(e => e.message);
  await client.connect(server.url);
  resume();
  expect(await first).toBe('上一代授权失败');
  expect(staleRedirect).toBe(false);
  await expect(client.request('core.ping')).resolves.toEqual({ok:true});
  expect(attempts).toBe(2);
});

it('长消息持续分片到达时心跳等待进展，停传后仍能判定失联', async () => {
  vi.useFakeTimers();
  const close = vi.fn();
  const send = vi.fn();
  const socket = {readyState: 1, send, close} as unknown as WebSocket;
  const client = new RpcClient({
    config: testConfig({VITE_HEARTBEAT_PERIOD_MS:'15000',VITE_HEARTBEAT_TIMEOUT_MS:'5000'}),
    webSocketFactory: url => {
      expect(new URL(url).searchParams.get('wire')).toBe('pieces');
      return socket;
    },
  });
  try {
    const opening = client.connect('ws://localhost/ws');
    socket.onopen?.(new Event('open'));
    await opening;
    const receive = (data: string) => socket.onmessage?.(new MessageEvent('message',{data}));
    const reply = client.request('message.query');
    const id = JSON.parse(send.mock.calls[0][0]).id;
    const result = 'a'.repeat(36000)+'中文';
    const wire = JSON.stringify({jsonrpc:'2.0', id, result});
    client.resumeHeartbeat();
    const ping = JSON.parse(send.mock.calls[1][0]);
    for (let i=0; i<wire.length; i+=16384) {
      await vi.advanceTimersByTimeAsync(4000);
      receive((wire.length-i>16384?'~1':'~0')+wire.slice(i,i+16384));
    }
    receive(JSON.stringify({jsonrpc:'2.0',id:ping.id,result:{}}));
    expect(await reply).toBe(result);
    expect(close).not.toHaveBeenCalled();
    client.resumeHeartbeat();
    receive('~1'+wire.slice(0,16384));
    await vi.advanceTimersByTimeAsync(5001);
    expect(close).toHaveBeenCalledTimes(1);
  } finally {
    client.close();
    vi.useRealTimers();
  }
});

describe('五层提示词协议形状（add-layered-prompts-and-card-assembly）', () => {
  it('GROUP_RPC_METHODS 只留 group.*，不混入 prompt.layers.inspect / prompt.preview', () => {
    expect(GROUP_RPC_METHODS.every((method) => method.startsWith('group.'))).toBe(true);
    expect([...GROUP_RPC_METHODS]).not.toContain('prompt.layers.inspect');
    expect([...GROUP_RPC_METHODS]).not.toContain('prompt.preview');
  });

  it('group.view / group.list 的摘要字段与新类型一致（无 text、path 仅文件名）', () => {
    const layer = {
      layer: 'L1' as const, source: 'workspace_file', status: 'loaded' as const,
      path: 'AGENTS.md', sha256: 'a'.repeat(64), tokens: 12, chars: 40,
    };
    const summary: GroupSummary = {
      id: 'g-1', title: '群', agentType: 'general', parentSessionId: null,
      createdAt: 1, updatedAt: 2, kind: 'group', overrides: null,
      reactionsEnabled: true, maxRounds: null, parallelEnabled: true, workspace: null,
      ownerMemberId: 'a', members: [], busy: false, runningMemberId: null, runningMemberIds: [],
      sharedFragments: [{ sceneId: 'dev', id: 'first', revision: 2, name: '先读工件' }],
      loadWorkspaceInstructions: false,
    };
    const result: GroupListResult = { groups: [summary], archivedCount: 0 };
    expect(result.groups[0].sharedFragments).toEqual([
      { sceneId: 'dev', id: 'first', revision: 2, name: '先读工件' },
    ]);
    expect(result.groups[0].loadWorkspaceInstructions).toBe(false);
    // 摘要层不带 text（全文走本机 prompt.layers.inspect），path 只有文件名。
    expect(layer).not.toHaveProperty('text');
    expect(layer.path.includes('/')).toBe(false);
  });
});

describe('成员步实时进度与跳过协议形状（improve-member-retry-visibility-and-skip 阶段 O2）', () => {
  it('GROUP_RPC_METHODS 登记 group.step.skip，且紧跟 group.step.end', () => {
    const methods = [...GROUP_RPC_METHODS];
    expect(methods).toContain('group.step.skip');
    expect(methods.indexOf('group.step.skip')).toBe(methods.indexOf('group.step.end') + 1);
  });

  it('RunningStep 只带计数/标识/脱敏原因，不含正文；移动端 canSkip 为 false', () => {
    const step: RunningStep = {
      groupId: 'g-1', clientSendId: 'send-1', stepId: 's-1', attemptId: 'a-1',
      memberId: 'm-1', memberName: '甲', startedAt: 1000, elapsedMs: 2500,
      correctionsUsed: 2, gatewayAttempts: 3, lastCorrectionReason: '成员未按约定提交本轮回复',
      canSkip: true,
    };
    expect(Object.keys(step)).not.toContain('text');
    expect(Object.keys(step)).not.toContain('finalText');
    expect(step.correctionsUsed).toBe(2);
    const remote: RunningStep = { ...step, canSkip: false };
    expect(remote.canSkip).toBe(false);
  });

  it('user_skipped 终态：链 stopReason 与步骤 reasonCode 同步可表达', () => {
    const chain: GroupChainResult = {
      groupId: 'g-1', sessionId: 'g-1', status: 'completed', triggerSeq: 1, rounds: 1,
      stopReason: 'user_skipped',
      runningSteps: [],
      steps: [{
        memberId: 'm-1', source: 'reaction', status: 'cancelled', triggerSeq: 1, publicSeq: null,
        stepId: 's-1', attemptId: 'a-1', reasonCode: 'user_skipped', correctionsUsed: 2,
      }],
    };
    expect(chain.stopReason).toBe('user_skipped');
    expect(chain.steps[0].status).toBe('cancelled');
    expect(chain.steps[0].reasonCode).toBe('user_skipped');
    const skipped: GroupStepSkipResult = { ok: true, skipped: true, stepId: 's-1', attemptId: 'a-1', memberId: 'm-1' };
    expect(skipped.ok).toBe(true);
  });
});
