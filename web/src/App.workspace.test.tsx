// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import App from './App';

vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: (index: number) => number }) => ({
    getTotalSize: () => count * 64,
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({
        index,
        key: index,
        start: index * estimateSize(index),
        end: (index + 1) * estimateSize(index),
        size: estimateSize(index),
      })),
    measureElement: () => {},
    scrollToOffset: () => {},
    getOffsetForIndex: (index: number) => [index * 64, 'start'],
  }),
}));

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('工作区从连接登记到模板定位和只读核对，拒绝覆盖未保存编辑', async () => {
  const methods: string[] = [];
  const reports: unknown[] = [];
  const responses: Record<string, unknown> = {
    'core.ping': {profile:'test', dataRoot:'test-editor', sessionListEvents:true},
    'template.list': {templates:[{name:'general',provider:'gateway',system_prompt:'',tools:[]}],
      tools:[], providers:['gateway'], defaultTools:[], thinkingEfforts:[]},
    'session.list': { sessions:[] },
    'config.get': { missing:false, providers:{gateway:{models:[]}} },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: {data:string}) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const {method,id,params} = JSON.parse(data);
      methods.push(method);
      if (method === 'workspace.report') reports.push(params);
      queueMicrotask(() => this.onmessage?.({data:JSON.stringify({jsonrpc:'2.0',id,result:responses[method] ?? {}})}));
    }
    close() { this.readyState = 3; }
    notify(method:string, params:unknown) {
      this.onmessage?.({data:JSON.stringify({jsonrpc:'2.0',method,params})});
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(methods).toContain('workspace.attach'));
  const editor = {target:'templateEditor',id:'general'};
  await act(async () => socket.notify('workspace.show',{...editor,focus:'systemPrompt'}));
  const field = await screen.findByTestId('template-form-system-prompt');
  expect(document.activeElement).toBe(field);
  fireEvent.change(field, {target:{value:'未发布的正文'}});
  await act(async () => socket.notify('workspace.show',{target:'groupCreate'}));
  await act(async () => socket.notify('workspace.inspect',{token:'one',editor}));
  expect(reports).toEqual([{token:'one',state:expect.objectContaining({matched:true,dirty:true,focused:'systemPrompt'})}]);
  expect(JSON.stringify(reports)).not.toContain('未发布的正文');
  expect(methods).not.toContain('template.save');
  expect(methods).not.toContain('group.create');
});

it('群聊 external.phase 按 memberId 隔离展示并在输出或结束时清除', async () => {
  const methods: string[] = [];
  const groupSession = {
    id: 'g-phase',
    title: '外部阶段测试群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm-a',
    busy: true,
    runningMemberId: 'm-a',
    runningMemberIds: ['m-a', 'm-b'],
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
      { id: 'm-b', name: '乙', template: 'general', overrides: null, removedAt: null, configRevision: 'r2', effective: { tools: [] } },
    ],
  };
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-phase', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: [],
      providers: ['gateway'],
      defaultTools: [],
      thinkingEfforts: [],
    },
    'session.list': { sessions: [groupSession] },
    'group.list': { groups: [groupSession] },
    'group.chain': { status: 'running', runningMemberIds: ['m-a', 'm-b'], steps: [] },
    'group.work.list': { work: [] },
    'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id } = JSON.parse(data);
      methods.push(method);
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result: responses[method] ?? {} }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(methods).toContain('group.list'));

  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 'g-phase', groupId: 'g-phase', memberId: 'm-a',
      type: 'agent.streaming', data: { streaming: true },
    });
    socket.notify('agent.event', {
      sessionId: 'g-phase', groupId: 'g-phase', memberId: 'm-b',
      type: 'agent.streaming', data: { streaming: true },
    });
    socket.notify('agent.event', {
      sessionId: 'g-phase', groupId: 'g-phase', memberId: 'm-a',
      type: 'external.phase', data: { phase: 'starting', label: '正在启动外部执行器…' },
    });
  });

  await waitFor(() => {
    expect(screen.getByTestId('member-streaming-m-a').textContent).toBe('正在启动外部执行器…');
  });
  expect(screen.getByTestId('member-streaming-m-b').textContent).toBe('正在反应…');
  expect(screen.getByTestId('reaction-active').textContent).toContain('正在启动外部执行器…');

  // 收到 m-a 的正文 chunk 后，m-a 阶段文案清除、m-b 不受影响
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 'g-phase', groupId: 'g-phase', memberId: 'm-a',
      type: 'assistant.chunk', data: { text: '开始回答' },
    });
  });
  await waitFor(() => {
    expect(screen.getByTestId('member-streaming-m-a').textContent).toBe('正在反应…');
  });
  expect(screen.getByTestId('member-streaming-m-b').textContent).toBe('正在反应…');
  expect(screen.getByTestId('reaction-active').textContent).not.toContain('正在启动外部执行器…');
});

it('单聊 external.phase 经 App 转发到流式指示器并在正文输出或结束时清除', async () => {
  const methods: string[] = [];
  const singleSession = {
    id: 's-phase',
    title: '单聊外部阶段测试',
    kind: 'single',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    busy: false,
  };
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-single-phase', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: [],
      providers: ['gateway'],
      defaultTools: [],
      thinkingEfforts: [],
    },
    'session.list': { sessions: [singleSession] },
    'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id } = JSON.parse(data);
      methods.push(method);
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result: responses[method] ?? {} }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(methods).toContain('message.query'));

  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'agent.streaming',
      data: { streaming: true },
    });
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'external.phase',
      data: { phase: 'starting', label: '正在启动外部执行器…' },
    });
  });

  await waitFor(() => {
    expect(screen.getByTestId('streaming-indicator').textContent).toBe('正在启动外部执行器…');
  });

  // 阶段推进更新指示器文案
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'external.phase',
      data: { phase: 'sending', label: '正在等待外部模型回复…' },
    });
  });
  await waitFor(() => {
    expect(screen.getByTestId('streaming-indicator').textContent).toBe('正在等待外部模型回复…');
  });

  // 收到带 displayPart 的正文 chunk 后，阶段文案清除、回复文本渲染
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'assistant.chunk',
      data: {
        text: '你好世界',
        displayPart: { id: 'sp-1', kind: 'text', turnId: 'u1', order: 0, text: '你好世界' },
      },
    });
  });
  await waitFor(() => {
    expect(screen.queryByText('正在等待外部模型回复…')).toBeNull();
    expect(screen.getByText('你好世界')).toBeTruthy();
  });

  // 落定首轮并开始第二轮：推送阶段文案后在 agent.streaming=false 时移除指示器
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'assistant.message',
      data: {
        id: 'a1',
        seq: 2,
        role: 'assistant',
        content: '你好世界',
        isFinal: true,
        displayTurnId: 'u1',
        displayParts: [{ id: 'sp-1', kind: 'text', turnId: 'u1', order: 0, text: '你好世界' }],
      },
    });
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'agent.streaming',
      data: { streaming: false },
    });
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'user.message',
      data: { id: 'u2', seq: 3, role: 'user', content: '第二问' },
    });
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'agent.streaming',
      data: { streaming: true },
    });
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'external.phase',
      data: { phase: 'thread', label: '正在建立外部会话…' },
    });
  });
  await waitFor(() => {
    expect(screen.getByTestId('streaming-indicator').textContent).toBe('正在建立外部会话…');
  });

  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 's-phase',
      type: 'agent.streaming',
      data: { streaming: false },
    });
  });
  await waitFor(() => {
    expect(screen.queryByTestId('streaming-indicator')).toBeNull();
  });
});
