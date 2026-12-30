// @vitest-environment jsdom
// 群运行中成员步的实时进度与 `group.chain` 快照的竞态（change
// `improve-member-retry-visibility-and-skip` 审查发现 2）。
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import App from './App';

vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: (index: number) => number }) => ({
    getTotalSize: () => count * 64,
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({
      index, key: index, start: index * 64, end: (index + 1) * 64, size: estimateSize(index),
    })),
    measureElement: () => {},
    scrollToOffset: () => {},
    getOffsetForIndex: (index: number) => [index * 64, 'start'],
  }),
}));

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('单步结束不抹掉并发成员进度，旧/空/失败快照不覆盖新进度，终态才清空', async () => {
  const groupSession = {
    id: 'g-rs', title: '实时进度测试群', kind: 'group', agentType: 'general',
    createdAt: 1, updatedAt: 2, ownerMemberId: 'm-a', busy: true,
    runningMemberId: 'm-a', runningMemberIds: ['m-a', 'm-b'],
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
      { id: 'm-b', name: '乙', template: 'general', overrides: null, removedAt: null, configRevision: 'r2', effective: { tools: [] } },
    ],
  };
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-running-steps', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [],
    },
    'session.list': { sessions: [groupSession] },
    'group.list': { groups: [groupSession] },
    'group.work.list': { work: [] },
    'message.query': {
      messages: [{
        id: 'm-1', seq: 1, sessionId: 'g-rs', role: 'user', content: '请核对', author: null,
        visibility: 'public', clientSendId: 'send-1', createdAt: 1, attachments: [],
      }],
      hasEarlier: false, earlierCursor: null,
    },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
  };
  let chainResult: unknown = { groupId: 'g-rs', sessionId: 'g-9', status: 'running', runningSteps: [], steps: [] };
  let deferChain = false;
  let failChain = false;
  const queued: (() => void)[] = [];
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id } = JSON.parse(data);
      const reply = (payload: unknown) => this.onmessage?.({ data: JSON.stringify(payload) });
      if (method === 'group.chain' && failChain) {
        queueMicrotask(() => reply({ jsonrpc: '2.0', id, error: { code: -32603, message: 'chain unavailable' } }));
        return;
      }
      if (method === 'group.chain' && deferChain) {
        queued.push(() => reply({ jsonrpc: '2.0', id, result: chainResult }));
        return;
      }
      const result = method === 'group.chain' ? chainResult : (responses[method] ?? {});
      queueMicrotask(() => reply({ jsonrpc: '2.0', id, result }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  const flushChain = async () => {
    await act(async () => {
      while (queued.length) queued.shift()?.();
      await Promise.resolve();
    });
  };
  const progress = (stepId: string, attemptId: string, memberId: string, memberName: string,
    startedAt: number, correctionsUsed: number) => ({
    sessionId: 'g-rs', groupId: 'g-rs', memberId, type: 'group.step.progress',
    data: {
      groupId: 'g-rs', clientSendId: 'send-1', stepId, attemptId, memberId, memberName,
      startedAt, elapsedMs: 1000, correctionsUsed, gatewayAttempts: correctionsUsed + 1,
      lastCorrectionReason: correctionsUsed > 0 ? '成员未按约定提交本轮回复' : null, canSkip: true,
    },
  });

  render(<App />);
  await waitFor(() => expect(screen.getByTestId('group-send')).toBeTruthy());
  const base = Date.now() - 5000;
  await act(async () => {
    socket.notify('agent.event', progress('s-a', 'a-a', 'm-a', '甲', base, 0));
    socket.notify('agent.event', progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 1));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理'));

  // A 结束发 changed：并发成员 B 不能因此消失（链快照延迟期间仍可见）。
  deferChain = true;
  await act(async () => {
    socket.notify('agent.event', { sessionId: 'g-rs', groupId: 'g-rs', type: 'group.step.changed', data: {} });
  });
  await waitFor(() => expect(queued.length).toBeGreaterThan(0));
  expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理');

  // 快照捕获 B=1，回包前收到 B=2：旧快照不得把计数写回 1，也不能让 A 复活。
  await act(async () => {
    socket.notify('agent.event', progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 2));
  });
  chainResult = {
    groupId: 'g-rs', sessionId: 'g-rs', status: 'running', steps: [],
    runningSteps: [{
      groupId: 'g-rs', clientSendId: 'send-1', stepId: 's-b', attemptId: 'a-b', memberId: 'm-b',
      memberName: '乙', startedAt: base + 1000, correctionsUsed: 1, gatewayAttempts: 2,
      lastCorrectionReason: '成员未按约定提交本轮回复', canSkip: true,
    }],
  };
  await flushChain();
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  let process = screen.getByTestId('group-process').textContent ?? '';
  expect(process).toContain('自动纠正第 2 次');
  expect(process).not.toContain('甲 正在处理');

  // 空快照但 B 在请求期间更新过：保留 B（计数 3）。
  await act(async () => {
    socket.notify('agent.event', { sessionId: 'g-rs', groupId: 'g-rs', type: 'group.step.changed', data: {} });
  });
  await waitFor(() => expect(queued.length).toBeGreaterThan(0));
  await act(async () => {
    socket.notify('agent.event', progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 3));
  });
  chainResult = { groupId: 'g-rs', sessionId: 'g-rs', status: 'running', steps: [], runningSteps: [] };
  await flushChain();
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('自动纠正第 3 次'));

  // 链查询失败也不抹掉已收到的进度：真实走失败回包（不排队），等待错误送达。
  deferChain = false;
  failChain = true;
  await act(async () => {
    socket.notify('agent.event', { sessionId: 'g-rs', groupId: 'g-rs', type: 'group.step.changed', data: {} });
  });
  await waitFor(() => expect(screen.getByTestId('group-view-error').textContent)
    .toContain('未能刷新群协作状态'));
  expect(screen.getByTestId('group-process').textContent).toContain('自动纠正第 3 次');
  failChain = false;

  // 链进入终态才清空。
  chainResult = { groupId: 'g-rs', sessionId: 'g-rs', status: 'completed', stopReason: 'user_skipped', steps: [], runningSteps: [] };
  await act(async () => {
    socket.notify('agent.event', { sessionId: 'g-rs', groupId: 'g-rs', type: 'group.chain.completed', data: { stopReason: 'user_skipped' } });
  });
  await waitFor(() => expect(screen.queryByTestId('group-process')).toBeNull());
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();

  // 终态后的迟到进度与迟到的旧链回包都不能使已结束的步复活。
  deferChain = true;
  await act(async () => {
    socket.notify('agent.event', progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 9));
    socket.notify('agent.event', { sessionId: 'g-rs', groupId: 'g-rs', type: 'group.step.changed', data: {} });
  });
  await waitFor(() => expect(queued.length).toBeGreaterThan(0));
  chainResult = {
    groupId: 'g-rs', sessionId: 'g-rs', status: 'completed', stopReason: 'user_skipped', steps: [],
    runningSteps: [{
      groupId: 'g-rs', clientSendId: 'send-1', stepId: 's-b', attemptId: 'a-b', memberId: 'm-b',
      memberName: '乙', startedAt: base + 1000, correctionsUsed: 9, gatewayAttempts: 10,
      lastCorrectionReason: '成员未按约定提交本轮回复', canSkip: true,
    }],
  };
  await flushChain();
  deferChain = false;
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process')).toBeNull();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();

  // 终态后同群新请求的首条进度可早于快照到达：新步不被吞，旧 running 快照不复活旧步。
  // 新请求新尝试：不同 stepId/attemptId，且不依赖任何客户端墙钟。
  await act(async () => {
    socket.notify('agent.event', progress('s-new', 'a-new', 'm-b', '乙', base + 6000, 0));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  deferChain = true;
  await act(async () => {
    socket.notify('agent.event', { sessionId: 'g-rs', groupId: 'g-rs', type: 'group.step.changed', data: {} });
  });
  await waitFor(() => expect(queued.length).toBeGreaterThan(0));
  chainResult = {
    groupId: 'g-rs', sessionId: 'g-rs', status: 'running', steps: [],
    runningSteps: [{
      groupId: 'g-rs', clientSendId: 'send-1', stepId: 's-b', attemptId: 'a-b', memberId: 'm-b',
      memberName: '乙', startedAt: base + 1000, correctionsUsed: 7, gatewayAttempts: 8,
      lastCorrectionReason: '成员未按约定提交本轮回复', canSkip: true,
    }],
  };
  await flushChain();
  deferChain = false;
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 7 次');
  // 新步到达后旧步（s-b/a-b）的迟到事件与旧快照都不能复活，主行与跳过目标仍是新步。
  await act(async () => {
    socket.notify('agent.event', progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 7));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理');
  expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 7 次');
  expect(screen.getAllByTestId('group-skip-step').length).toBeGreaterThan(0);
});

it('切群清空并按群隔离，暂停后新尝试取代旧尝试，迟到旧事件和重连后的旧进度不残留', async () => {
  const mkGroup = (id: string, title: string, startedAt = 1) => ({
    id, title, kind: 'group', agentType: 'general', createdAt: startedAt, updatedAt: startedAt + 1,
    ownerMemberId: 'm-a', busy: true, runningMemberId: 'm-a', runningMemberIds: ['m-a'],
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r', effective: { tools: [] } },
      { id: 'm-b', name: '乙', template: 'general', overrides: null, removedAt: null, configRevision: 'r', effective: { tools: [] } },
    ],
  });
  const g1 = mkGroup('g-rs', '实时进度测试群');
  const g2 = mkGroup('g-other', '另一个群', 10);
  const sockets: Socket[] = [];
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    onclose?: () => void;
    constructor() { sockets.push(this); queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      const responses: Record<string, unknown> = {
        'core.ping': { profile: 'test', dataRoot: 'test-running-steps-2', sessionListEvents: true },
        'template.list': { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }], tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] },
        'session.list': { sessions: [g1, g2] },
        'group.list': { groups: [g1, g2] },
        'group.chain': { groupId: params?.groupId, sessionId: params?.groupId, status: 'running', runningSteps: [], steps: [] },
        'group.work.list': { work: [] },
        'message.query': {
          messages: params?.sessionId === 'g-rs'
            ? [{ id: 'm-1', seq: 1, sessionId: 'g-rs', role: 'user', content: '请核对', author: null, visibility: 'public', clientSendId: 'send-1', createdAt: 1, attachments: [] }]
            : [],
          hasEarlier: false, earlierCursor: null,
        },
        'config.get': { missing: false, providers: { gateway: { models: [] } } },
      };
      const result = responses[method] ?? {};
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  const progress = (groupId: string, stepId: string, attemptId: string, startedAt: number, correctionsUsed: number) => ({
    sessionId: groupId, groupId, memberId: 'm-a', type: 'group.step.progress',
    data: {
      groupId, clientSendId: 'send-1', stepId, attemptId, memberId: 'm-a', memberName: '甲',
      startedAt, elapsedMs: 1000, correctionsUsed, gatewayAttempts: correctionsUsed + 1,
      lastCorrectionReason: correctionsUsed > 0 ? '成员未按约定提交本轮回复' : null, canSkip: true,
    },
  });
  const current = () => sockets[sockets.length - 1];

  render(<App />);
  await waitFor(() => expect(screen.getByTestId('group-send')).toBeTruthy());
  const base = Date.now() - 5000;
  await act(async () => {
    current().notify('agent.event', progress('g-rs', 's-a', 'a-1', base, 4));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('自动纠正第 4 次'));

  // 暂停后重试产生新尝试：同 stepId 新 attempt 取代旧尝试，旧尝试的迟到事件不复活旧计数。
  await act(async () => {
    current().notify('agent.event', progress('g-rs', 's-a', 'a-2', base + 3000, 0));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 4 次'));
  await act(async () => {
    current().notify('agent.event', progress('g-rs', 's-a', 'a-1', base, 4));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理');
  expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 4 次');

  // 切群：清空运行进度并按群隔离，其他群的进度不显示在本群。
  const rows = screen.getAllByTestId('session-row');
  fireEvent.click(rows[1]);
  await waitFor(() => expect(screen.queryByTestId('group-process')).toBeNull());
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  await act(async () => {
    current().notify('agent.event', progress('g-rs', 's-a', 'a-2', base + 3000, 5));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process')).toBeNull();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  // 切回原群：旧进度不恢复，只认新事件。
  fireEvent.click(screen.getAllByTestId('session-row')[0]);
  await waitFor(() => expect(screen.getByTestId('group-send')).toBeTruthy());
  expect(screen.queryByTestId('group-process')).toBeNull();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  await act(async () => {
    current().notify('agent.event', progress('g-rs', 's-a', 'a-3', base + 4000, 0));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理'));

  // 重连：旧连接断线重连后不残留旧进度，后续新事件仍能显示。
  const before = sockets.length;
  await act(async () => { current().onclose?.(); });
  await waitFor(() => expect(sockets.length).toBeGreaterThan(before), { timeout: 4000 });
  await waitFor(() => expect(screen.queryByTestId('group-process')).toBeNull(), { timeout: 4000 });
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  await act(async () => {
    current().notify('agent.event', progress('g-rs', 's-a', 'a-4', base + 5000, 0));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理'));
});


interface SentRequest { method: string; params: Record<string, unknown> }

function raceStep(groupId: string, stepId: string, attemptId: string, memberId: string,
  memberName: string, startedAt: number, correctionsUsed: number) {
  return {
    groupId, clientSendId: 'send-1', stepId, attemptId, memberId, memberName,
    startedAt, correctionsUsed, gatewayAttempts: correctionsUsed + 1,
    lastCorrectionReason: correctionsUsed > 0 ? '成员未按约定提交本轮回复' : null, canSkip: true,
  };
}

/** 单群竞态测试台：直接记录 `group.step.skip` 等 RPC 载荷，可延迟/失败 `group.chain` 回包。 */
async function openRaceGroup(groupId: string) {
  const groupSession = {
    id: groupId, title: '进度竞态群', kind: 'group', agentType: 'general',
    createdAt: 1, updatedAt: 2, ownerMemberId: 'm-a', busy: true,
    runningMemberId: 'm-a', runningMemberIds: ['m-a', 'm-b'],
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
      { id: 'm-b', name: '乙', template: 'general', overrides: null, removedAt: null, configRevision: 'r2', effective: { tools: [] } },
    ],
  };
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-running-steps-race', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [],
    },
    'session.list': { sessions: [groupSession] },
    'group.list': { groups: [groupSession] },
    'group.work.list': { work: [] },
    'group.task.get': { groupId, clientSendId: 'send-1', nextCursor: null },
    'message.query': {
      messages: [{
        id: 'm-1', seq: 1, sessionId: groupId, role: 'user', content: '请核对', author: null,
        visibility: 'public', clientSendId: 'send-1', createdAt: 1, attachments: [],
      }],
      hasEarlier: false, earlierCursor: null,
    },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
  };
  let chainResult: unknown = { groupId, sessionId: groupId, status: 'running', steps: [], runningSteps: [] };
  let deferChain = false;
  const requests: SentRequest[] = [];
  const queued: (() => void)[] = [];
  let socket!: { notify: (method: string, params: unknown) => void };
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      requests.push({ method, params: params ?? {} });
      const reply = (payload: unknown) => this.onmessage?.({ data: JSON.stringify(payload) });
      if (method === 'group.chain' && deferChain) {
        queued.push(() => reply({ jsonrpc: '2.0', id, result: chainResult }));
        return;
      }
      const result = method === 'group.chain' ? chainResult : (responses[method] ?? {});
      queueMicrotask(() => reply({ jsonrpc: '2.0', id, result }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(screen.getByTestId('group-send')).toBeTruthy());
  const flushChain = async () => {
    await act(async () => {
      while (queued.length) queued.shift()?.();
      await Promise.resolve();
    });
  };
  const progress = (stepId: string, attemptId: string, memberId: string, memberName: string,
    startedAt: number, correctionsUsed: number) => ({
    sessionId: groupId, groupId, memberId, type: 'group.step.progress',
    data: raceStep(groupId, stepId, attemptId, memberId, memberName, startedAt, correctionsUsed),
  });
  const event = (type: string, data: unknown = {}) =>
    ({ sessionId: groupId, groupId, type, data });
  const skipRequests = () => requests.filter(item => item.method === 'group.step.skip');
  return {
    notify: (method: string, params: unknown) => socket.notify(method, params),
    requests, queued, skipRequests,
    setChain: (value: unknown) => { chainResult = value; },
    setDefer: (value: boolean) => { deferChain = value; },
    flushChain, progress, event,
  };
}

async function openProcessRow() {
  const toggle = screen.getByTestId('group-process')
    .querySelector('button[data-process-send="send-1"]') as HTMLButtonElement | null;
  if (!toggle) throw new Error('找不到过程行展开按钮');
  if (toggle.getAttribute('aria-expanded') !== 'true') fireEvent.click(toggle);
  await waitFor(() => expect(screen.getByTestId('group-running-steps')).toBeTruthy());
}

/** 只读当前展开的活跃步 DOM：`stepId/attemptId`，逐项对应渲染出来的成员步。 */
function activeStepKeys() {
  return [...screen.getByTestId('group-process').querySelectorAll('[data-running-step]')]
    .map(el => `${el.getAttribute('data-running-step')}/${el.getAttribute('data-running-attempt')}`);
}

it('审查复现 1：A/B 并发→快照只剩 B→终态→新步，反复迟到的 A、B 和旧 running 快照都不复活旧步', async () => {
  const gid = 'g-race-1';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  await act(async () => {
    app.notify('agent.event', app.progress('s-a', 'a-a', 'm-a', '甲', base, 0));
    app.notify('agent.event', app.progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 1));
  });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理'));
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['s-a/a-a', 's-b/a-b']);

  // 快照只剩 B：A 被确认结束并记入失效集，B 继续可见。
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [],
    runningSteps: [raceStep(gid, 's-b', 'a-b', 'm-b', '乙', base + 1000, 1)],
  });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  expect(activeStepKeys()).toEqual(['s-b/a-b']);

  // 链终态：B 被清掉并失效，但撤销记录不能丢。
  app.setChain({ groupId: gid, sessionId: gid, status: 'completed', stopReason: 'completed', steps: [], runningSteps: [] });
  await act(async () => {
    app.notify('agent.event', app.event('group.chain.completed', { stopReason: 'completed' }));
  });
  await waitFor(() => expect(screen.queryByTestId('group-process')).toBeNull());

  // 新请求的新步可以早于快照到达。
  await act(async () => { app.notify('agent.event', app.progress('s-new', 'a-new', 'm-b', '乙', base + 6000, 0)); });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['s-new/a-new']);

  // 反复迟到的 A、B 进度都不能复活旧步。
  for (let round = 0; round < 3; round += 1) {
    await act(async () => {
      app.notify('agent.event', app.progress('s-a', 'a-a', 'm-a', '甲', base, 4 + round));
      app.notify('agent.event', app.progress('s-b', 'a-b', 'm-b', '乙', base + 1000, 5 + round));
    });
    await act(async () => { await Promise.resolve(); });
    expect(activeStepKeys()).toEqual(['s-new/a-new']);
    expect(screen.getByTestId('group-process').textContent).not.toContain('甲 正在处理');
  }

  // 只含已结束旧步的迟到 running 快照整份丢弃，不能冲掉新步。
  app.setDefer(true);
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [],
    runningSteps: [
      raceStep(gid, 's-a', 'a-a', 'm-a', '甲', base, 8),
      raceStep(gid, 's-b', 'a-b', 'm-b', '乙', base + 1000, 9),
    ],
  });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await app.flushChain();
  app.setDefer(false);
  await act(async () => { await Promise.resolve(); });
  expect(activeStepKeys()).toEqual(['s-new/a-new']);

  // 跳过只发一次，载荷精确指向当前新步。
  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); });
  await waitFor(() => expect(app.skipRequests().length).toBe(1));
  expect(app.skipRequests()[0].params).toEqual({ groupId: gid, stepId: 's-new', attemptId: 'a-new' });
  fireEvent.click(screen.getByTestId('group-skip-step'));
  await act(async () => { await Promise.resolve(); });
  expect(app.skipRequests().length).toBe(1);
});

it('审查复现 2：B1 结束后的迟到事件不复活，仅含 B1 的旧 running 快照不能把新步换回 B1', async () => {
  const gid = 'g-race-2';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  await act(async () => { app.notify('agent.event', app.progress('s-b', 'b1', 'm-b', '乙', base, 0)); });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['s-b/b1']);

  // B1 结束：权威快照里没有活跃步。
  app.setChain({ groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [] });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(screen.queryByTestId('group-process')).toBeNull());

  // 迟到 B1 不复活。
  await act(async () => { app.notify('agent.event', app.progress('s-b', 'b1', 'm-b', '乙', base, 6)); });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process')).toBeNull();

  // 新尝试 new/new1 落在同一发送下。
  await act(async () => { app.notify('agent.event', app.progress('s-new', 'n1', 'm-b', '乙', base + 2000, 0)); });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('乙 正在处理'));
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['s-new/n1']);

  // 仅含 B1 的迟到 running 快照（请求延迟到新步出现之后才回）：不能换回 B1，也不能移除新步。
  app.setDefer(true);
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [],
    runningSteps: [raceStep(gid, 's-b', 'b1', 'm-b', '乙', base, 6)],
  });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await app.flushChain();
  app.setDefer(false);
  await act(async () => { await Promise.resolve(); });
  expect(activeStepKeys()).toEqual(['s-new/n1']);
  expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 6 次');

  // 之后迟到的 B1 仍然无效，跳过载荷只指向新步。
  await act(async () => { app.notify('agent.event', app.progress('s-b', 'b1', 'm-b', '乙', base, 8)); });
  await act(async () => { await Promise.resolve(); });
  expect(activeStepKeys()).toEqual(['s-new/n1']);
  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); });
  await waitFor(() => expect(app.skipRequests().length).toBe(1));
  expect(app.skipRequests()[0].params).toEqual({ groupId: gid, stepId: 's-new', attemptId: 'n1' });
});

it('审查复现 3：同一 step 同一 startedAt 的旧尝试迟到事件与旧快照都不能覆盖新尝试', async () => {
  const gid = 'g-race-3';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  await act(async () => { app.notify('agent.event', app.progress('s-x', 'att-1', 'm-a', '甲', base, 0)); });
  await waitFor(() => expect(screen.getByTestId('group-process').textContent).toContain('甲 正在处理'));
  // 新尝试与旧尝试 startedAt 完全相同：靠失效集分辨先后，而不是时间戳大小。
  await act(async () => { app.notify('agent.event', app.progress('s-x', 'att-2', 'm-a', '甲', base, 0)); });
  await act(async () => { await Promise.resolve(); });
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['s-x/att-2']);

  await act(async () => { app.notify('agent.event', app.progress('s-x', 'att-1', 'm-a', '甲', base, 7)); });
  await act(async () => { await Promise.resolve(); });
  expect(activeStepKeys()).toEqual(['s-x/att-2']);
  expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 7 次');

  // 迟到的旧尝试快照也不能换回 att-1。
  app.setDefer(true);
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [],
    runningSteps: [raceStep(gid, 's-x', 'att-1', 'm-a', '甲', base, 7)],
  });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await app.flushChain();
  app.setDefer(false);
  await act(async () => { await Promise.resolve(); });
  expect(activeStepKeys()).toEqual(['s-x/att-2']);
  expect(screen.getByTestId('group-process').textContent).not.toContain('自动纠正第 7 次');

  await act(async () => { fireEvent.click(screen.getByTestId('group-skip-step')); });
  await waitFor(() => expect(app.skipRequests().length).toBe(1));
  expect(app.skipRequests()[0].params).toEqual({ groupId: gid, stepId: 's-x', attemptId: 'att-2' });
});

it('外部成员整轮 gatewayAttempts=1 时，工具进度推进保护在途步不被旧/空快照误删（阶段 Q1）', async () => {
  const gid = 'g-tool-progress';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  // Codex 整轮只有一次 turn/start：gatewayAttempts 恒为 1，只靠序号与工具计数推进。
  const codex = (extra: Record<string, unknown>) => ({
    sessionId: gid, groupId: gid, memberId: 'm-b', type: 'group.step.progress',
    data: {
      groupId: gid, clientSendId: 'send-1', stepId: 's-b', attemptId: 'a-b',
      memberId: 'm-b', memberName: '乙', startedAt: base, elapsedMs: 1000,
      correctionsUsed: 0, gatewayAttempts: 1, lastCorrectionReason: null, canSkip: true,
      ...extra,
    },
  });
  await act(async () => {
    app.notify('agent.event', codex({ progressSeq: 1, phase: 'tool', phaseLabel: '正在执行工具',
      activeTool: 'run_command', toolCallsCompleted: 0, lastActivityAt: base + 100 }));
  });
  await openProcessRow();
  expect(screen.getByTestId('group-running-steps').textContent).toContain('正在执行 run_command');

  // 并发快照（空）在请求期间到达：期间工具完成一次，步必须保留。
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await act(async () => {
    app.notify('agent.event', codex({ progressSeq: 2, phase: 'tool', phaseLabel: '正在执行工具',
      activeTool: 'read_file', toolCallsCompleted: 1, lastActivityAt: base + 200 }));
  });
  app.setChain({ groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [] });
  await app.flushChain();
  app.setDefer(false);
  expect(activeStepKeys()).toEqual(['s-b/a-b']);
  expect(screen.getByTestId('group-running-steps').textContent).toContain('正在执行 read_file');
  expect(screen.getByTestId('group-running-steps').textContent).toContain('已完成 1 次工具');

  // 工具结束回显基底阶段后，迟到的旧工具事件不得把已清空的 activeTool 盖回去。
  await act(async () => {
    app.notify('agent.event', codex({ progressSeq: 3, phase: 'sending', phaseLabel: '正在等待外部模型回复…',
      activeTool: null, toolCallsCompleted: 2, lastActivityAt: base + 300 }));
    app.notify('agent.event', codex({ progressSeq: 2, phase: 'tool', phaseLabel: '正在执行工具',
      activeTool: 'run_command', toolCallsCompleted: 1, lastActivityAt: base + 200 }));
  });
  await act(async () => { await Promise.resolve(); });
  const text = screen.getByTestId('group-running-steps').textContent ?? '';
  expect(text).toContain('正在等待外部模型回复…');
  expect(text).not.toContain('正在执行 run_command');
  expect(text).toContain('已完成 2 次工具');
  expect(screen.getByTestId('group-process').textContent).toContain('乙 正在等待外部模型回复…');
});

it.each([
  { scenario: '重复 B1 不遮挡快照中的 B2', event: 'B1', count: 0, snapshot: 'B2' },
  { scenario: 'B1 计数增加后仍接收更晚的 B2', event: 'B1', count: 1, snapshot: 'B2' },
  { scenario: '本地 B2 不被旧快照 B1 替换', event: 'B2', count: 0, snapshot: 'B1' },
])('$scenario', async ({ event, count, snapshot }) => {
  const gid = 'g-delayed';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  const progress = (attempt: string, corrections = 0) =>
    app.progress('B', attempt, 'm-b', '乙', base + (attempt === 'B2' ? 1 : 0), corrections);
  await act(async () => { app.notify('agent.event', progress('B1')); });
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['B/B1']);
  app.setDefer(true);
  app.setChain({ groupId: gid, status: 'running', steps: [], runningSteps: [progress(snapshot).data] });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await act(async () => { app.notify('agent.event', progress(event, count)); });
  await app.flushChain();
  app.setDefer(false);
  expect(activeStepKeys()).toEqual(['B/B2']);
  fireEvent.click(screen.getByTestId('group-skip-step'));
  await waitFor(() => expect(app.skipRequests()).toHaveLength(1));
  expect(app.skipRequests()[0].params).toEqual({ groupId: gid, stepId: 'B', attemptId: 'B2' });
});

it.each([
  { mixed: false, during: 1, snapshot: 3, expected: 3 },
  { mixed: false, during: 3, snapshot: 4, expected: 4 },
  { mixed: false, during: 3, snapshot: 1, expected: 3 },
  { mixed: true, during: 1, snapshot: 3, expected: 3 },
  { mixed: true, during: 3, snapshot: 4, expected: 4 },
  { mixed: true, during: 3, snapshot: 1, expected: 3 },
])('纠正 2→$during 次，快照 $snapshot 次后应显示 $expected 次，混合快照 $mixed', async ({
  mixed, during, snapshot, expected,
}) => {
  const gid = 'g-count';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  const progress = (count: number) => app.progress('B', 'B1', 'm-b', '乙', base, count);
  const old = app.progress('A', 'old', 'm-a', '甲', base, 0);
  await act(async () => {
    if (mixed) {
      app.notify('agent.event', old);
      app.notify('agent.event', app.progress('A', 'new', 'm-a', '甲', base, 0));
    }
    app.notify('agent.event', progress(2));
  });
  await openProcessRow();
  const row = screen.getByTestId('group-running-steps');
  expect(row.textContent).toContain('纠正 2 次');
  app.setDefer(true);
  app.setChain({ groupId: gid, status: 'running', steps: [],
    runningSteps: mixed ? [old.data, progress(snapshot).data] : [progress(snapshot).data] });
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await act(async () => { app.notify('agent.event', progress(during)); });
  expect(row.textContent).toContain('纠正 ' + Math.max(2, during) + ' 次');
  await app.flushChain();
  app.setDefer(false);
  expect(activeStepKeys()).toEqual(mixed ? ['A/new', 'B/B1'] : ['B/B1']);
  const current = screen.getByTestId('group-running-steps');
  expect(current.textContent).toContain('纠正 ' + expected + ' 次');
  expect(current.textContent).toContain('请求 ' + (expected + 1) + ' 次');
});

it('空快照只保留请求期间实际推进的步', async () => {
  const gid = 'g-omitted';
  const app = await openRaceGroup(gid);
  const base = Date.now() - 5000;
  const a = app.progress('A', 'A1', 'm-a', '甲', base, 1);
  const b = (count: number) => app.progress('B', 'B1', 'm-b', '乙', base, count);
  await act(async () => {
    app.notify('agent.event', a);
    app.notify('agent.event', b(1));
  });
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['A/A1', 'B/B1']);
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await act(async () => {
    app.notify('agent.event', a);
    app.notify('agent.event', b(2));
  });
  await app.flushChain();
  app.setDefer(false);
  expect(activeStepKeys()).toEqual(['B/B1']);
});

it('混合快照保留本地步、忽略失效尝试并接收有效更新与新成员', async () => {
  const gid = 'g-mixed';
  const app = await openRaceGroup(gid);
  const base = Date.now();
  await act(async () => {
    app.notify('agent.event', app.progress('x', 'old', 'm-a', '甲', base, 0));
    app.notify('agent.event', app.progress('x', 'new', 'm-a', '甲', base, 0));
    app.notify('agent.event', app.progress('y', 'live', 'm-b', '乙', base, 1));
  });
  await openProcessRow();
  expect(activeStepKeys()).toEqual(['x/new', 'y/live']);
  for (const count of [3, 4]) {
    app.setChain({ groupId: gid, status: 'running', steps: [], runningSteps: [
      raceStep(gid, 'x', 'old', 'm-a', '甲', base, 9),
      raceStep(gid, 'y', 'live', 'm-b', '乙', base, count),
      raceStep(gid, 'z', 'first', 'm-c', '丙', base, 0),
    ] });
    await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
    await waitFor(() => expect(screen.getByTestId('group-running-steps').textContent).toContain('纠正 ' + count + ' 次'));
    expect(activeStepKeys()).toEqual(['x/new', 'y/live', 'z/first']);
  }
  fireEvent.click(screen.getByTestId('group-skip-step-y'));
  await waitFor(() => expect(app.skipRequests()).toHaveLength(1));
  expect(app.skipRequests()[0].params).toEqual({ groupId: gid, stepId: 'y', attemptId: 'live' });
});

/** 在途后台作业的无正文载荷（阶段 Q2 / D3）。 */
function backgroundJobPayload(groupId: string, overrides: Record<string, unknown> = {}) {
  const now = Date.now();
  return {
    groupId, clientSendId: 'send-1', jobId: 'j-1', kind: 'command',
    memberId: 'm-a', memberName: '甲', startedAt: now - 6000, elapsedMs: 6000,
    lastOutputAt: now - 2000, silentMs: 2000, stdoutBytes: 10, stderrBytes: 0,
    progressSeq: 1, canKill: true, ...overrides,
  };
}

it('后台作业实时进度按 progressSeq 单调合并，终态清除后迟到事件不复活（阶段 Q2）', async () => {
  const gid = 'g-jobs-live';
  const app = await openRaceGroup(gid);
  const jobEvent = (overrides: Record<string, unknown> = {}) =>
    app.event('group.job.progress', backgroundJobPayload(gid, overrides));
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 5, memberName: '甲' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲 · 后台命令'));
  expect(screen.getByRole('button', { name: '停止命令' })).toBeTruthy();
  // 迟到旧事件（序号更低、成员名不同）不得覆盖新状态。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 2, memberName: '乙', memberId: 'm-b' }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲 · 后台命令');
  expect(screen.getByTestId('group-process-jobs').textContent).not.toContain('乙 · 后台');
  // 终态清除事件立即移除，迟到进度不能复活同一作业。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 6, terminal: true }));
  });
  await waitFor(() => expect(screen.queryByTestId('group-process-jobs')).toBeNull());
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 7, memberName: '甲' }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  // 新作业仍可展示。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-2', progressSeq: 1, memberName: '乙', memberId: 'm-b' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('乙 · 后台命令'));
});

it('切群与重连清空在途后台作业并按群隔离，旧群作业不恢复（阶段 Q2）', async () => {
  const mkGroup = (id: string, title: string, startedAt = 1) => ({
    id, title, kind: 'group', agentType: 'general', createdAt: startedAt, updatedAt: startedAt + 1,
    ownerMemberId: 'm-a', busy: true, runningMemberId: 'm-a', runningMemberIds: ['m-a'],
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r', effective: { tools: [] } },
      { id: 'm-b', name: '乙', template: 'general', overrides: null, removedAt: null, configRevision: 'r', effective: { tools: [] } },
    ],
  });
  const g1 = mkGroup('g-job-switch', '后台作业群');
  const g2 = mkGroup('g-job-other', '另一个群', 10);
  const sockets: Socket[] = [];
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    onclose?: () => void;
    constructor() { sockets.push(this); queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      const responses: Record<string, unknown> = {
        'core.ping': { profile: 'test', dataRoot: 'test-job-switch', sessionListEvents: true },
        'template.list': { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }], tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] },
        'session.list': { sessions: [g1, g2] },
        'group.list': { groups: [g1, g2] },
        'group.chain': { groupId: params?.groupId, sessionId: params?.groupId, status: 'running', runningSteps: [], backgroundJobs: [], steps: [] },
        'group.work.list': { work: [] },
        'message.query': {
          messages: params?.sessionId === 'g-job-switch'
            ? [{ id: 'm-1', seq: 1, sessionId: 'g-job-switch', role: 'user', content: '请核对', author: null, visibility: 'public', clientSendId: 'send-1', createdAt: 1, attachments: [] }]
            : [],
          hasEarlier: false, earlierCursor: null,
        },
        'config.get': { missing: false, providers: { gateway: { models: [] } } },
      };
      const result = responses[method] ?? {};
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  const jobEvent = (jobId: string, memberId: string, memberName: string) => ({
    sessionId: 'g-job-switch', groupId: 'g-job-switch', type: 'group.job.progress',
    data: backgroundJobPayload('g-job-switch', { jobId, memberId, memberName, progressSeq: 1 }),
  });
  const current = () => sockets[sockets.length - 1];

  render(<App />);
  await waitFor(() => expect(screen.getByTestId('group-send')).toBeTruthy());
  await act(async () => {
    current().notify('agent.event', jobEvent('j-a', 'm-a', '甲'));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲 · 后台命令'));

  // 切群：清空在途后台作业，迟到的旧群事件不显示在新群。
  fireEvent.click(screen.getAllByTestId('session-row')[1]);
  await waitFor(() => expect(screen.queryByTestId('group-process-jobs')).toBeNull());
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();
  await act(async () => {
    current().notify('agent.event', jobEvent('j-a', 'm-a', '甲'));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  expect(screen.queryByTestId('group-running-steps-bar')).toBeNull();

  // 切回原群：旧作业不恢复，只认新事件。
  fireEvent.click(screen.getAllByTestId('session-row')[0]);
  await waitFor(() => expect(screen.getByTestId('group-send')).toBeTruthy());
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  await act(async () => {
    current().notify('agent.event', jobEvent('j-new', 'm-b', '乙'));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('乙 · 后台命令'));

  // 重连：清空断线前的作业（由重拉的 `group.chain` 快照恢复），旧事件不残留。
  const before = sockets.length;
  await act(async () => { current().onclose?.(); });
  await waitFor(() => expect(sockets.length).toBeGreaterThan(before), { timeout: 4000 });
  await waitFor(() => expect(screen.queryByTestId('group-process-jobs')).toBeNull(), { timeout: 4000 });
  await act(async () => {
    current().notify('agent.event', jobEvent('j-after', 'm-a', '甲'));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲 · 后台命令'));
});

it('command.settled 立即按作业号移除当前群作业，过期快照不留停止按钮且并发作业保留（阶段 Q2）', async () => {
  const gid = 'g-jobs-settled';
  const app = await openRaceGroup(gid);
  const jobEvent = (overrides: Record<string, unknown> = {}) =>
    app.event('group.job.progress', backgroundJobPayload(gid, overrides));
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 1, memberName: '甲' }));
    app.notify('agent.event', jobEvent({ jobId: 'j-2', progressSeq: 1, memberName: '乙', memberId: 'm-b' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs')
    .querySelectorAll('[data-background-job]')).toHaveLength(2));
  expect(screen.getAllByRole('button', { name: '停止命令' })).toHaveLength(2);

  // 延迟 group.chain：结算事件到达后就地移除该作业，不等刷新、也不依赖刷新成功。
  app.setDefer(true);
  await act(async () => {
    app.notify('agent.event', app.event('command.settled', {
      id: 'call-1', runId: 'run-1', message: { id: 'job-settled-j-1' },
      job: { kind: 'job-settled', job_id: 'j-1', status: 'done', reason: null },
    }));
  });
  let row = screen.getByTestId('group-process-jobs');
  expect(row.textContent).not.toContain('甲 · 后台命令');
  // 并发作业不被连坐，仍可单独停止。
  expect(row.textContent).toContain('乙 · 后台命令');
  expect(screen.getAllByRole('button', { name: '停止命令' })).toHaveLength(1);

  // 过期快照仍带已结算作业：刷新回来后不得让它复活，也不留停止按钮。
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [],
    backgroundJobs: [backgroundJobPayload(gid, { jobId: 'j-1', progressSeq: 9, memberName: '甲' })],
  });
  await app.flushChain();
  app.setDefer(false);
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).not.toContain('甲 · 后台命令'));
  row = screen.getByTestId('group-process-jobs');
  expect(row.textContent).toContain('乙 · 后台命令');
  // 迟到进度也不能把它复活。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 12, memberName: '甲' }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.getByTestId('group-process-jobs').textContent).not.toContain('甲 · 后台命令');
});

it('终态先于首帧：先结算的作业不被迟到进度与旧快照复活；视频作业不显示停止命令（阶段 Q2）', async () => {
  const gid = 'g-jobs-terminal-first';
  const app = await openRaceGroup(gid);
  const jobEvent = (overrides: Record<string, unknown> = {}) =>
    app.event('group.job.progress', backgroundJobPayload(gid, overrides));
  // 1) command.settled 先到：从未展示过的作业也要记住终态。
  await act(async () => {
    app.notify('agent.event', app.event('command.settled', {
      id: 'call-first', runId: 'run-1', message: { id: 'job-settled-j-first' },
      job: { kind: 'job-settled', job_id: 'j-first', status: 'done' },
    }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-first', progressSeq: 1, memberName: '甲' }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  // 2) `terminal: true` 事件先到：同理。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-term-first', progressSeq: 2,
      memberName: '乙', memberId: 'm-b', terminal: true }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  // 旧快照仍带这两个作业：不得复活。
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [],
    backgroundJobs: [
      backgroundJobPayload(gid, { jobId: 'j-first', progressSeq: 3, memberName: '甲' }),
      backgroundJobPayload(gid, { jobId: 'j-term-first', progressSeq: 4, memberName: '乙', memberId: 'm-b' }),
    ],
  });
  await app.flushChain();
  app.setDefer(false);
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
  // 3) 视频作业（canKill = false）展示但不出现「停止命令」按钮。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-video', kind: 'video', canKill: false,
      progressSeq: 1, memberName: '甲' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('后台视频'));
  expect(screen.queryByRole('button', { name: '停止命令' })).toBeNull();
});

it('快照更新序号生效、同序只撤销 canKill，旧包与同序包不恢复停止按钮（阶段 Q2 / 审查 9971）', async () => {
  const gid = 'g-jobs-merge-order';
  const app = await openRaceGroup(gid);
  const jobEvent = (overrides: Record<string, unknown> = {}) =>
    app.event('group.job.progress', backgroundJobPayload(gid, overrides));
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 1, memberName: '甲' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲 · 后台命令'));
  expect(screen.getByRole('button', { name: '停止命令' })).toBeTruthy();

  // 请求挂起后再发实时序号 4：该作业因而进入 App 的 `fresh` 集合（请求期间推进过），
  // 随后快照带更高的序号 5 时必须生效——`fresh` 只保护缺项，不能丢弃更新的快照。
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 4, memberName: '甲新' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲新 · 后台命令'));
  expect(screen.getByRole('button', { name: '停止命令' })).toBeTruthy();
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [],
    backgroundJobs: [backgroundJobPayload(gid, { jobId: 'j-1', progressSeq: 5, memberName: '甲快照' })],
  });
  await app.flushChain();
  app.setDefer(false);
  await waitFor(() => expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲快照 · 后台命令'));

  // 同序号快照撤销 canKill：停止按钮消失，其余字段不回退。
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [],
    backgroundJobs: [backgroundJobPayload(gid, { jobId: 'j-1', progressSeq: 5, memberName: '甲旧', canKill: false })],
  });
  await app.flushChain();
  app.setDefer(false);
  await waitFor(() => expect(screen.queryByRole('button', { name: '停止命令' })).toBeNull());
  expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲快照 · 后台命令');

  // 旧包（序号更低）与同序 true 都不能恢复按钮。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 4, memberName: '甲', canKill: true }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByRole('button', { name: '停止命令' })).toBeNull();
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 5, memberName: '甲', canKill: true }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByRole('button', { name: '停止命令' })).toBeNull();
  expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲快照 · 后台命令');
});

it('后台作业快照协调：请求期间的进度受保护、老核心缺字段不清除、链终态清空（阶段 Q2）', async () => {
  const gid = 'g-jobs-snapshot';
  const app = await openRaceGroup(gid);
  const jobEvent = (overrides: Record<string, unknown> = {}) =>
    app.event('group.job.progress', backgroundJobPayload(gid, overrides));
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 1, memberName: '甲' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs')).toBeTruthy());

  // 请求期间实时推进：旧快照不得把成员名写回旧值，也不删刚出现的 j-2。
  // 含外群步骤 ⇒ runningSteps 走「混合快照且 incoming 为空」早退；后台作业仍须照常协调。
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-1', progressSeq: 4, memberName: '甲新' }));
    app.notify('agent.event', jobEvent({ jobId: 'j-2', progressSeq: 1, memberName: '乙', memberId: 'm-b' }));
  });
  app.setChain({
    groupId: gid, sessionId: gid, status: 'running', steps: [],
    runningSteps: [raceStep('other-group', 's-x', 'a-x', 'm-b', '乙', Date.now() - 1000, 0)],
    backgroundJobs: [backgroundJobPayload(gid, { jobId: 'j-1', progressSeq: 2, memberName: '甲旧' })],
  });
  await app.flushChain();
  app.setDefer(false);
  const row = screen.getByTestId('group-process-jobs');
  expect(row.textContent).toContain('甲新 · 后台命令');
  expect(row.textContent).not.toContain('甲旧');
  expect(row.textContent).toContain('乙 · 后台命令');

  // 权威空快照（无请求期间推进）确认结束：全部清除。
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  app.setChain({ groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [], backgroundJobs: [] });
  await app.flushChain();
  app.setDefer(false);
  await waitFor(() => expect(screen.queryByTestId('group-process-jobs')).toBeNull());

  // 老核心缺 backgroundJobs 字段：只做正向增量，不因缺项清除在途作业。
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-3', progressSeq: 1, memberName: '甲' }));
  });
  await waitFor(() => expect(screen.getByTestId('group-process-jobs')).toBeTruthy());
  app.setDefer(true);
  await act(async () => { app.notify('agent.event', app.event('group.step.changed')); });
  await waitFor(() => expect(app.queued.length).toBeGreaterThan(0));
  app.setChain({ groupId: gid, sessionId: gid, status: 'running', steps: [], runningSteps: [] });
  await app.flushChain();
  app.setDefer(false);
  expect(screen.getByTestId('group-process-jobs').textContent).toContain('甲 · 后台命令');

  // 链终态：清空在途后台作业，迟到事件不复活。
  await act(async () => {
    app.notify('agent.event', app.event('group.chain.completed', { stopReason: 'all_passed' }));
  });
  await waitFor(() => expect(screen.queryByTestId('group-process-jobs')).toBeNull());
  await act(async () => {
    app.notify('agent.event', jobEvent({ jobId: 'j-3', progressSeq: 2, memberName: '甲' }));
  });
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByTestId('group-process-jobs')).toBeNull();
});
