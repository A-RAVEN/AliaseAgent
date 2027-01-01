// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import App from './App';
import { inspectEditor } from './workspaceEditor';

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

it('workspace.show { target: promptLibrary } 直达场景素材库且可被 inspect 命中', async () => {
  const methods: string[] = [];
  const reports: unknown[] = [];
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-library', sessionListEvents: true },
    'template.list': { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] },
    'session.list': { sessions: [] },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'scene.list': { scenes: [{ id: 'dev', name: '开发' }] },
    'prompt.search': { items: [] },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: {data:string}) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id } = JSON.parse(data);
      methods.push(method);
      if (method === 'workspace.report') reports.push(JSON.parse(data).params);
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result: responses[method] ?? {} }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(methods).toContain('workspace.attach'));
  // 纯 CLI 目标：无必填 id，直接打开场景素材库。
  await act(async () => socket.notify('workspace.show', { target: 'promptLibrary' }));
  await screen.findByRole('heading', { name: '场景素材库' });
  await act(async () => socket.notify('workspace.inspect', { token: 'lib', editor: { target: 'promptLibrary' } }));
  expect(reports).toEqual([{ token: 'lib', state: expect.objectContaining({ matched: true }) }]);
  expect(methods).not.toContain('prompt.save');
  expect(methods).not.toContain('prompt.archive');
});

it('workspace.show templateEditor create 不卸载带未保存内容的素材库，干净素材库仍可被替换为新建表单', async () => {
  const methods: string[] = [];
  const reports: Array<Record<string, unknown>> = [];
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-library-dirty', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: ['read_file'], providers: ['gateway'], defaultTools: [], thinkingEfforts: [],
      allowedModalities: ['text'],
      executionTargets: [{ provider: 'gateway', recommendedTools: ['read_file'] }],
      toolGroups: [{ id: 'all', label: '可选工具', tools: [{ name: 'read_file', summary: '读取' }] }],
      effectiveNote: '',
    },
    'session.list': { sessions: [] },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'scene.list': { scenes: [{ id: 'dev', name: '开发' }] },
    'prompt.search': { items: [] },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      methods.push(method);
      if (method === 'workspace.report') reports.push(params);
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result: responses[method] ?? {} }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  const settle = async () => { for (let i = 0; i < 8; i += 1) await new Promise(resolve => setTimeout(resolve, 0)); };
  render(<App />);
  await waitFor(() => expect(methods).toContain('workspace.attach'));

  // ① 未保存的新场景名阻断新建模板导航。
  await act(async () => socket.notify('workspace.show', { target: 'promptLibrary' }));
  await screen.findByRole('heading', { name: '场景素材库' });
  fireEvent.change(screen.getByLabelText('新场景名称'), { target: { value: '未保存场景' } });
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create' }));
  await act(settle);
  expect(screen.getByRole('heading', { name: '场景素材库' })).toBeTruthy();
  expect(screen.getByLabelText<HTMLInputElement>('新场景名称').value).toBe('未保存场景');
  expect(screen.queryByTestId('template-form-name')).toBeNull();

  // ② 未保存的素材正文阻断。
  await screen.findByRole('button', { name: '新建素材' });
  fireEvent.change(screen.getByLabelText('新场景名称'), { target: { value: '' } });
  fireEvent.click(screen.getByRole('button', { name: '新建素材' }));
  fireEvent.change(screen.getByLabelText('Markdown 正文'), { target: { value: '未保存正文' } });
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create' }));
  await act(settle);
  expect(screen.getByRole('heading', { name: '场景素材库' })).toBeTruthy();
  expect(screen.getByLabelText<HTMLTextAreaElement>('Markdown 正文').value).toBe('未保存正文');
  expect(screen.queryByTestId('template-form-name')).toBeNull();
  await act(async () => socket.notify('workspace.inspect', { token: 'lib-cleancheck', editor: { target: 'promptLibrary' } }));
  await waitFor(() => expect(reports.find(entry => entry.token === 'lib-cleancheck')).toBeTruthy());
  expect(reports.find(entry => entry.token === 'lib-cleancheck')?.state).toMatchObject({ matched: true, dirty: true });

  // ③ 清空未保存内容后：素材库干净，新建模板可关闭素材库并打开新建表单。
  fireEvent.click(screen.getByRole('button', { name: '取消' }));
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create', focus: 'name' }));
  const name = await screen.findByTestId('template-form-name');
  await waitFor(() => expect(document.activeElement).toBe(name));
  expect(screen.queryByRole('heading', { name: '场景素材库' })).toBeNull();
  await act(async () => socket.notify('workspace.inspect', { token: 'create', editor: { target: 'templateEditor', action: 'create' } }));
  await waitFor(() => expect(reports.find(entry => entry.token === 'create')).toBeTruthy());
  expect(reports.find(entry => entry.token === 'create')?.state).toMatchObject({
    matched: true, dirty: false, focused: 'name',
  });
  expect(methods).not.toContain('template.save');
});

it('素材库仅输入未添加的标签后取消草稿即恢复新建模板与建群导航，保存失败则保留正文标签并继续拦截', async () => {
  const methods: string[] = [];
  const reports: Array<Record<string, unknown>> = [];
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-tag-cleanup', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }],
      tools: ['read_file'], providers: ['gateway'], defaultTools: [], thinkingEfforts: [],
      allowedModalities: ['text'],
      executionTargets: [{ provider: 'gateway', recommendedTools: ['read_file'] }],
      toolGroups: [{ id: 'all', label: '可选工具', tools: [{ name: 'read_file', summary: '读取' }] }],
      effectiveNote: '',
    },
    'session.list': { sessions: [] },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'scene.list': { scenes: [{ id: 'dev', name: '开发' }] },
    'prompt.search': { items: [] },
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      methods.push(method);
      if (method === 'workspace.report') reports.push(params);
      const reply = method === 'prompt.save'
        ? { jsonrpc: '2.0', id, error: { code: -32000, message: '磁盘已满' } }
        : { jsonrpc: '2.0', id, result: responses[method] ?? {} };
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify(reply) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  const settle = async () => { for (let i = 0; i < 8; i += 1) await new Promise(resolve => setTimeout(resolve, 0)); };
  render(<App />);
  await waitFor(() => expect(methods).toContain('workspace.attach'));

  // ① 新建素材只输入未添加的标签：新建模板与建群都被拦住。
  await act(async () => socket.notify('workspace.show', { target: 'promptLibrary' }));
  await screen.findByRole('heading', { name: '场景素材库' });
  fireEvent.click(await screen.findByRole('button', { name: '新建素材' }));
  fireEvent.change(screen.getByLabelText('标签'), { target: { value: '未添加的标签' } });
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create' }));
  await act(settle);
  expect(screen.getByRole('heading', { name: '场景素材库' })).toBeTruthy();
  expect(screen.queryByTestId('template-form-name')).toBeNull();
  await act(async () => socket.notify('workspace.show', { target: 'groupCreate' }));
  await act(settle);
  expect(screen.getByRole('heading', { name: '场景素材库' })).toBeTruthy();
  expect(screen.queryByLabelText('显示名')).toBeNull();

  // ② 取消草稿后残留标签不再拦路：状态恢复干净，新建模板入口直接换页。
  fireEvent.click(screen.getByRole('button', { name: '取消' }));
  await act(async () => socket.notify('workspace.inspect', { token: 'cleared', editor: { target: 'promptLibrary' } }));
  await waitFor(() => expect(reports.find(entry => entry.token === 'cleared')).toBeTruthy());
  expect(reports.find(entry => entry.token === 'cleared')?.state).toMatchObject({ matched: true, dirty: false, pending: false });
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create', focus: 'name' }));
  const name = await screen.findByTestId('template-form-name');
  await waitFor(() => expect(document.activeElement).toBe(name));
  expect(screen.queryByRole('heading', { name: '场景素材库' })).toBeNull();

  // ③ 再开素材库，写正文与未添加的标签后保存失败：保留输入并继续拦截新建模板与建群。
  await act(async () => socket.notify('workspace.show', { target: 'promptLibrary' }));
  fireEvent.click(await screen.findByRole('button', { name: '新建素材' }));
  fireEvent.change(screen.getByLabelText('Markdown 正文'), { target: { value: '保留正文' } });
  fireEvent.change(screen.getByLabelText('标签'), { target: { value: '保留标签' } });
  fireEvent.click(screen.getByRole('button', { name: '保存素材' }));
  await screen.findByText(/磁盘已满/);
  expect(screen.getByLabelText<HTMLTextAreaElement>('Markdown 正文').value).toBe('保留正文');
  expect(screen.getByLabelText<HTMLInputElement>('标签').value).toBe('保留标签');
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create' }));
  await act(settle);
  expect(screen.getByRole('heading', { name: '场景素材库' })).toBeTruthy();
  expect(screen.queryByTestId('template-form-name')).toBeNull();
  await act(async () => socket.notify('workspace.show', { target: 'groupCreate' }));
  await act(settle);
  expect(screen.getByRole('heading', { name: '场景素材库' })).toBeTruthy();
  expect(screen.queryByLabelText('显示名')).toBeNull();
  expect(methods).not.toContain('group.create');
  expect(screen.getByLabelText<HTMLInputElement>('标签').value).toBe('保留标签');
});

it('建群页内嵌新增模板时 CLI 新建模板不换页卸载，父草稿与子草稿都保留；父级草稿也不被覆盖', async () => {
  const methods: string[] = [];
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-nested-editor', sessionListEvents: true },
    'template.list': {
      templates: [{ name: 'general', provider: 'gateway', model: 'm', system_prompt: '', tools: [] }],
      tools: ['read_file'], providers: ['gateway'], defaultTools: [], thinkingEfforts: [],
      allowedModalities: ['text'],
      executionTargets: [{ provider: 'gateway', recommendedTools: ['read_file'] }],
      toolGroups: [{ id: 'all', label: '可选工具', tools: [{ name: 'read_file', summary: '读取' }] }],
      effectiveNote: '',
    },
    'session.list': { sessions: [] },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'scene.list': { scenes: [] },
    'prompt.search': { items: [] },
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
  const settle = async () => { for (let i = 0; i < 8; i += 1) await new Promise(resolve => setTimeout(resolve, 0)); };
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(true);
  render(<App />);
  await waitFor(() => expect(methods).toContain('workspace.attach'));

  fireEvent.click(screen.getByLabelText('新建会话'));
  await screen.findByText('和谁聊天');
  // 修改群主显示名，建立建群父草稿。
  fireEvent.change(screen.getByLabelText('显示名'), { target: { value: '甲' } });
  // 打开嵌套的「新增模板」（建群流程内的新建模板表单）。
  fireEvent.click(screen.getAllByRole('button', { name: '新增模板' })[0]);
  await screen.findByTestId('template-form-name');
  expect(screen.getByTestId('templates-page').dataset.workspaceNested).toBe('true');
  expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });

  // 嵌套表单干净且 provider 匹配时，CLI 新建模板也不能切换面板。
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create', provider: 'gateway' }));
  await act(settle);
  expect(screen.getByTestId('template-form-name')).toBeTruthy();
  expect(screen.getByText('和谁聊天')).toBeTruthy();

  // 写下子草稿后再发相同请求，子草稿不被覆盖。
  fireEvent.change(screen.getByTestId('template-form-name'), { target: { value: '子草稿模板' } });
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create' }));
  await act(settle);
  expect(screen.getByTestId<HTMLInputElement>('template-form-name').value).toBe('子草稿模板');
  expect(screen.getByText('和谁聊天')).toBeTruthy();

  // 关闭嵌套表单回到建群页：父草稿仍在。
  fireEvent.click(screen.getByTestId('template-form-cancel'));
  expect(confirm).toHaveBeenCalled();
  expect(screen.queryByTestId('template-form-name')).toBeNull();
  expect(screen.getByLabelText<HTMLInputElement>('显示名').value).toBe('甲');

  // 建群页自身脏草稿时，直接 CLI 新建模板也被阻断。
  await act(async () => socket.notify('workspace.show', { target: 'templateEditor', action: 'create', provider: 'gateway' }));
  await act(settle);
  expect(screen.getByLabelText<HTMLInputElement>('显示名').value).toBe('甲');
  expect(screen.queryByTestId('template-form-name')).toBeNull();
  expect(methods).not.toContain('group.create');
  expect(methods).not.toContain('template.save');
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

it('冷启动 ?openGroup 在 loadSessions 收到会话列表后定位目标群并清理 URL，无效 ID 回退首会话', async () => {
  const mkGroup = (id: string, title: string) => ({
    id,
    title,
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm-a',
    busy: false,
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
    ],
  });
  const g1 = mkGroup('g-first', '第一群');
  const g2 = mkGroup('g-target', '目标委托群');
  const makeSocketClass = (failFirstSessionList: boolean, openedGroups: string[]) => {
    let sessionListCalls = 0;
    return class Socket {
      readyState = 1;
      onopen?: () => void;
      onmessage?: (event: { data: string }) => void;
      constructor() { queueMicrotask(() => this.onopen?.()); }
      send(data: string) {
        const { method, id, params } = JSON.parse(data);
        if (method === 'group.chain' && params?.groupId) openedGroups.push(params.groupId);
        if (method === 'session.list' && failFirstSessionList && sessionListCalls++ === 0) {
          queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, error: { code: -32603, message: 'transient' } }) }));
          return;
        }
        const responses: Record<string, unknown> = {
          'core.ping': { profile: 'test', dataRoot: 'test-opengroup', sessionListEvents: true },
          'template.list': { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }], tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] },
          'session.list': { sessions: [g1, g2] },
          'group.list': { groups: [g1, g2] },
          'group.chain': { status: 'idle', runningMemberIds: [], steps: [] },
          'group.work.list': { work: [] },
          'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
          'config.get': { missing: false, providers: { gateway: { models: [] } } },
        };
        queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result: responses[method] ?? {} }) }));
      }
      close() { this.readyState = 3; }
    };
  };

  // Case 1: valid ?openGroup=g-target with another query param preserved & openGroup cleaned up
  window.history.replaceState(null, '', '/?openGroup=g-target&foo=1');
  const opened1: string[] = [];
  vi.stubGlobal('WebSocket', makeSocketClass(false, opened1));
  render(<App />);
  await waitFor(() => expect(opened1).toContain('g-target'));
  expect(window.location.search).toBe('?foo=1');
  cleanup();

  // Case 2: invalid ?openGroup=missing falls back cleanly to sessions[0] (g-first) and cleans URL
  window.history.replaceState(null, '', '/?openGroup=missing');
  const opened2: string[] = [];
  vi.stubGlobal('WebSocket', makeSocketClass(false, opened2));
  render(<App />);
  await waitFor(() => expect(opened2).toContain('g-first'));
  expect(window.location.search).toBe('');
  cleanup();
  window.history.replaceState(null, '', '/');
});

it('非选中群收到 session.activity 仅 O(1) 更新侧栏状态不触发重拉，且 workspace.attach 先发空对象兼容旧核心', async () => {
  const mkGroup = (id: string, title: string, seq: number) => ({
    id,
    title,
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm-a',
    busy: false,
    runningCount: 0,
    latestPublicSeq: seq,
    needsAttention: false,
    attentionKey: null,
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
    ],
  });
  const gA = mkGroup('g-a', '群A', 10);
  const gB = mkGroup('g-b', '群B', 20);
  const attachParams: unknown[] = [];
  const groupListCalls: string[] = [];
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      if (method === 'workspace.attach') attachParams.push(params);
      if (method === 'group.list') groupListCalls.push('group.list');
      const responses: Record<string, unknown> = {
        'core.ping': { profile: 'test', dataRoot: `test-l2-${Math.random()}`, sessionListEvents: true },
        'template.list': { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }], tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] },
        'session.list': { sessions: [gA, gB] },
        'group.list': { groups: [gA, gB] },
        'group.chain': { status: 'idle', runningMemberIds: [], steps: [] },
        'group.work.list': { work: [] },
        'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
        'config.get': { missing: false, providers: { gateway: { models: [] } } },
      };
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result: responses[method] ?? {} }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(attachParams.length).toBeGreaterThanOrEqual(2));
  // First attach MUST be empty {} for old-core compatibility, second syncs activeSessionId='g-a'.
  expect(attachParams[0]).toEqual({});
  expect(attachParams[1]).toEqual({ activeSessionId: 'g-a' });

  const callsBefore = groupListCalls.length;
  // Non-selected group g-b receives working -> unread activity without triggering loadGroup/group.list
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 'g-b',
      type: 'session.activity',
      data: { busy: true, runningCount: 1 },
    });
  });
  const rowB = () =>
    screen.getAllByTestId('session-row').find((el) => el.dataset.sessionId === 'g-b');
  await waitFor(() =>
    expect(rowB()?.querySelector('[data-testid="session-status-indicator"]')?.getAttribute('data-status')).toBe('working'),
  );
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 'g-b',
      type: 'session.activity',
      data: { busy: false, runningCount: 0, latestPublicSeq: 25 },
    });
  });
  await waitFor(() =>
    expect(rowB()?.querySelector('[data-testid="session-status-indicator"]')?.getAttribute('data-status')).toBe('unread'),
  );
  expect(groupListCalls.length).toBe(callsBefore);
});

it('workspace.show 命中已归档群时回退查归档列表、自动展开侧栏归档区并展示归档横幅', async () => {
  const methods: string[] = [];
  const archivedQueries: unknown[] = [];
  const archivedGroup = {
    id: 'g-archived',
    title: '已归档群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm-a',
    busy: false,
    archivedAt: 100,
    archivedByKind: 'caller',
    archivedById: 'caller-1',
    createdByCallerId: 'caller-1',
    createdByCallerName: 'Codex',
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
    ],
  };
  const activeGroup = {
    ...archivedGroup,
    id: 'g-active',
    title: '活跃群',
    archivedAt: null,
    archivedByKind: null,
    archivedById: null,
    createdByCallerId: null,
    createdByCallerName: null,
  };
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      methods.push(method);
      let result: unknown = {};
      if (method === 'session.list') {
        if (params?.archivedOnly === true) {
          archivedQueries.push(params);
          result = { sessions: [archivedGroup], archivedCount: 1 };
        } else {
          result = { sessions: [activeGroup], archivedCount: 1 };
        }
      } else if (method === 'group.list') {
        // 含归档查询：两个群都在，已归档群不被当成「当前群已不可见」。
        result = { groups: [activeGroup, archivedGroup], archivedCount: 1 };
      } else if (method === 'core.ping') {
        result = { profile: 'test', dataRoot: 'test-archived', sessionListEvents: true };
      } else if (method === 'template.list') {
        result = { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }], tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] };
      } else if (method === 'group.chain') {
        result = { status: 'idle', runningMemberIds: [], steps: [] };
      } else if (method === 'group.work.list') {
        result = { work: [] };
      } else if (method === 'message.query') {
        result = { messages: [], hasEarlier: false, earlierCursor: null };
      } else if (method === 'config.get') {
        result = { missing: false, providers: { gateway: { models: [] } } };
      }
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(methods).toContain('group.list'));
  // 桌面端 archivedCount > 0 即拉一次轻量归档列表供活跃父群归组；折叠区仍默认收起。
  expect(screen.getAllByTestId('session-row').map((row) => row.dataset.sessionId)).toEqual(['g-active']);
  expect(screen.getByTestId('archived-toggle').textContent).toContain('已归档（1）');
  await waitFor(() => expect(archivedQueries).toHaveLength(1));
  expect(screen.queryByTestId('archived-row')).toBeNull();

  await act(async () => socket.notify('workspace.show', { target: 'group', id: 'g-archived' }));

  await waitFor(() => expect(screen.getByTestId('group-archive-banner')).toBeTruthy());
  expect(archivedQueries.length).toBeGreaterThanOrEqual(1);
  // 侧栏自动展开并高亮该已归档群，主区不误报「当前群已不可见」。
  const row = screen.getByTestId('archived-row');
  expect(row.dataset.sessionId).toBe('g-archived');
  expect(row.getAttribute('aria-current')).toBe('true');
  expect(screen.getByTestId('archived-toggle').getAttribute('aria-expanded')).toBe('true');
  expect(screen.getByTestId('group-archive-banner').textContent).toContain('该群已归档（由 Codex 归档）');
  expect(screen.queryByTestId('group-view-error')).toBeNull();
});

it('当前已打开的群被外部软归档与恢复时就地同步归档横幅、发送禁用态与侧栏归档区', async () => {
  let isArchived = false;
  const makeGroup = (archived: boolean) => ({
    id: 'g-live-archive',
    title: '实测归档群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm-a',
    busy: false,
    archivedAt: archived ? 200 : null,
    archivedByKind: archived ? 'caller' : null,
    archivedById: archived ? 'caller-1' : null,
    createdByCallerId: 'caller-1',
    createdByCallerName: 'Antigravity',
    members: [
      { id: 'm-a', name: '甲', template: 'general', overrides: null, removedAt: null, configRevision: 'r1', effective: { tools: [] } },
    ],
  });
  let socket!: Socket;
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    send(data: string) {
      const { method, id, params } = JSON.parse(data);
      const current = makeGroup(isArchived);
      let result: unknown = {};
      if (method === 'session.list') {
        if (params?.archivedOnly === true) {
          result = { sessions: isArchived ? [current] : [], archivedCount: isArchived ? 1 : 0 };
        } else {
          result = { sessions: isArchived ? [] : [current], archivedCount: isArchived ? 1 : 0 };
        }
      } else if (method === 'group.list') {
        result = { groups: [current], archivedCount: isArchived ? 1 : 0 };
      } else if (method === 'core.ping') {
        result = { profile: 'test', dataRoot: 'test-live-archive', sessionListEvents: true };
      } else if (method === 'template.list') {
        result = { templates: [{ name: 'general', provider: 'gateway', system_prompt: '', tools: [] }], tools: [], providers: ['gateway'], defaultTools: [], thinkingEfforts: [] };
      } else if (method === 'group.chain') {
        result = { status: 'idle', runningMemberIds: [], steps: [] };
      } else if (method === 'group.work.list') {
        result = { work: [] };
      } else if (method === 'message.query') {
        result = { messages: [], hasEarlier: false, earlierCursor: null };
      } else if (method === 'config.get') {
        result = { missing: false, providers: { gateway: { models: [] } } };
      }
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result }) }));
    }
    close() { this.readyState = 3; }
    notify(method: string, params: unknown) {
      this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', method, params }) });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  render(<App />);
  await waitFor(() => expect(screen.getByTestId('group-caller-origin')).toBeTruthy());
  expect(screen.queryByTestId('group-archive-banner')).toBeNull();
  expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);

  // 1) 当前已打开的群被外部 CLI 软归档：发出 session.list.changed（即使无 workspace.show）
  isArchived = true;
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 'g-live-archive',
      type: 'session.list.changed',
      data: { archived: true },
    });
  });
  await waitFor(() => expect(screen.getByTestId('group-archive-banner')).toBeTruthy());
  expect(screen.getByTestId('group-archive-banner').textContent).toContain('该群已归档（由 Antigravity 归档）');
  expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByTestId('archived-row').dataset.sessionId).toBe('g-live-archive');

  // 2) 外部 CLI 恢复该群：发出 session.list.changed 后横幅消失、发送重新可用
  isArchived = false;
  await act(async () => {
    socket.notify('agent.event', {
      sessionId: 'g-live-archive',
      type: 'session.list.changed',
      data: { restored: true },
    });
  });
  await waitFor(() => expect(screen.queryByTestId('group-archive-banner')).toBeNull());
  expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);
  expect(screen.getAllByTestId('session-row').map((row) => row.dataset.sessionId)).toEqual(['g-live-archive']);
});
