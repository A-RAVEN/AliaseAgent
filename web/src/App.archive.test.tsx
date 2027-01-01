// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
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

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const template = {
  name: 'general',
  provider: 'gateway',
  system_prompt: '',
  tools: ['read_file', 'write_file', 'list_dir', 'group_create_child'],
};

type Call = { method: string; params: Record<string, unknown> };

function installSocket(
  calls: Call[],
  resolve: (method: string, params: Record<string, unknown>) => unknown,
) {
  const sockets: Array<{ close: () => void; triggerDisconnect: () => void }> = [];
  class Socket {
    readyState = 1;
    onopen?: () => void;
    onclose?: (event?: unknown) => void;
    onmessage?: (event: { data: string }) => void;
    constructor() {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    send(data: string) {
      const { id, method, params } = JSON.parse(data);
      const request = (params ?? {}) as Record<string, unknown>;
      calls.push({ method, params: request });
      const result = resolve(method, request);
      queueMicrotask(() =>
        this.onmessage?.({ data: JSON.stringify({ jsonrpc: '2.0', id, result }) }),
      );
    }
    close() {
      this.readyState = 3;
    }
    triggerDisconnect() {
      this.readyState = 3;
      this.onclose?.({ code: 1006, reason: 'disconnect' });
    }
  }
  vi.stubGlobal('WebSocket', Socket);
  return sockets;
}

it('桌面新建群表单透传 rolePresets、remote 与 listWorkspaceDirs，统筹群提交携带 workspaceIsolationEnabled 与预设 overrides', async () => {
  const calls: Call[] = [];
  const created = {
    id: 'g-coord',
    title: '统筹群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm1',
    members: [],
  };
  const responses: Record<string, unknown> = {
    'core.ping': {
      profile: 'test',
      dataRoot: 'test-coord-app',
      sessionListEvents: true,
      atomicGroupCreate: true,
      groupCreateStatus: true,
    },
    'template.list': {
      templates: [template],
      tools: template.tools,
      providers: ['gateway'],
      defaultTools: [],
      thinkingEfforts: [],
      rolePresets: [
        {
          name: 'coordinator-owner',
          label: '统筹群主',
          systemPrompt: '统筹群主提示词',
          tools: ['read_file', 'group_create_child', 'group_workspace_merge'],
        },
        {
          name: 'coordinator-planner',
          label: '规划员',
          systemPrompt: '规划员提示词',
          tools: ['read_file', 'write_file'],
          writablePaths: ['openspec/**'],
        },
      ],
    },
    'session.list': { sessions: [], archivedCount: 0 },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'workspace.listDirs': { path: 'C:\\repo', parent: null, directories: [], exists: true, isDirectory: true },
    'group.create': { group: created },
    'group.list': { groups: [created], archivedCount: 0 },
    'group.chain': { status: 'idle', runningMemberIds: [], steps: [] },
    'group.work.list': { work: [] },
    'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
  };
  installSocket(calls, (method) => responses[method] ?? {});
  render(<App />);
  await waitFor(() => expect(calls.some((call) => call.method === 'session.list')).toBe(true));

  fireEvent.click(screen.getByLabelText('新建会话'));
  await screen.findByText('和谁聊天');
  const toggle = screen.getByLabelText<HTMLInputElement>('开启统筹群模式（多子群并行）');
  expect(toggle.checked).toBe(false);
  fireEvent.click(toggle);

  fireEvent.click(screen.getByTestId('coordinator-workspace-pick'));
  await waitFor(() => expect(calls.some((call) => call.method === 'workspace.listDirs')).toBe(true));
  fireEvent.click(await screen.findByTestId('folder-picker-confirm'));
  await waitFor(() => expect(screen.queryByTestId('folder-picker')).toBeNull());

  const preset = screen.getByLabelText<HTMLSelectElement>('统筹角色预设');
  expect(Array.from(preset.options).map((option) => option.value)).toEqual([
    '',
    'coordinator-owner',
    'coordinator-planner',
  ]);
  fireEvent.change(preset, { target: { value: 'coordinator-owner' } });
  fireEvent.click(screen.getByRole('button', { name: '和 general 开聊' }));

  await waitFor(() => expect(calls.some((call) => call.method === 'group.create')).toBe(true));
  const create = calls.find((call) => call.method === 'group.create')!;
  expect(create.params).toMatchObject({
    workspaceIsolationEnabled: true,
    workspace: 'C:\\repo',
    owner: {
      name: 'general',
      templateName: 'general',
      overrides: {
        toolsSubset: ['read_file', 'group_create_child'],
        systemPromptAppend: '统筹群主提示词',
      },
    },
  });
  expect((create.params.owner as { overrides: Record<string, unknown> }).overrides)
    .not.toHaveProperty('writablePaths');
});

it('桌面端 archivedCount > 0 自动加载归档列表并按父群归组，展开后只读回看并可调用 group.restore', async () => {
  const calls: Call[] = [];
  const parent = {
    id: 'g-parent',
    title: '统筹父群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm1',
    members: [],
  };
  const archivedChild = {
    id: 'g-archived-child',
    title: '旧隔离子群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    parentGroupId: 'g-parent',
    archivedAt: 100,
    archivedByKind: 'caller',
    ownerMemberId: 'm2',
    members: [],
  };
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-archive-app', sessionListEvents: true },
    'template.list': {
      templates: [template],
      tools: template.tools,
      providers: ['gateway'],
      defaultTools: [],
      thinkingEfforts: [],
    },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'group.chain': { status: 'idle', runningMemberIds: [], steps: [] },
    'group.work.list': { work: [] },
    'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
  };
  installSocket(calls, (method, params) => {
    if (method === 'session.list') {
      return params.archivedOnly === true
        ? { sessions: [archivedChild], archivedCount: 1 }
        : { sessions: [parent], archivedCount: 1 };
    }
    if (method === 'group.list') {
      return { groups: [parent, archivedChild], archivedCount: 1 };
    }
    if (method === 'group.restore') return {};
    return responses[method] ?? {};
  });
  render(<App />);

  // 桌面端 archivedCount > 0 即加载一次轻量归档列表，活跃父群下出现折叠触发行。
  await waitFor(() =>
    expect(calls.some((call) => call.method === 'session.list' && call.params.archivedOnly === true)).toBe(true),
  );
  const toggle = await screen.findByTestId('archived-children-toggle');
  expect(toggle.textContent).toContain('已归档子群 (1)');
  expect(toggle.getAttribute('aria-expanded')).toBe('false');
  expect(screen.queryByTestId('archived-child-row')).toBeNull();
  // 挂在活跃父群下的已归档子群不再占用底部独立归档区。
  expect(screen.queryByTestId('archived-section')).toBeNull();

  fireEvent.click(toggle);
  const childRow = screen.getByTestId('archived-child-row');
  expect(childRow.dataset.sessionId).toBe('g-archived-child');
  expect(childRow.querySelector('[data-testid="archived-badge"]')?.textContent).toBe('已归档');

  fireEvent.click(childRow.parentElement!.querySelector('[data-testid="archived-restore"]')!);
  await waitFor(() =>
    expect(calls.some((call) =>
      call.method === 'group.restore' && call.params.groupId === 'g-archived-child',
    )).toBe(true),
  );

  fireEvent.click(childRow);
  await waitFor(() => expect(screen.getByTestId('group-archive-banner')).toBeTruthy());
  expect(screen.getByTestId('group-archive-banner').textContent).toContain('该群已归档');
});

it('desktop reconnect clears stale archivedSessions when archivedCount drops to 0 and reloads on count change', async () => {
  const calls: Call[] = [];
  const parent = {
    id: 'g-parent',
    title: '统筹父群',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    ownerMemberId: 'm1',
    members: [],
  };
  const archivedChild1 = {
    id: 'g-archived-1',
    title: '旧子群1',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 2,
    parentGroupId: 'g-parent',
    archivedAt: 100,
    archivedByKind: 'caller',
    ownerMemberId: 'm2',
    members: [],
  };
  const archivedChild2 = {
    id: 'g-archived-2',
    title: '旧子群2',
    kind: 'group',
    agentType: 'general',
    createdAt: 1,
    updatedAt: 3,
    parentGroupId: 'g-parent',
    archivedAt: 110,
    archivedByKind: 'caller',
    ownerMemberId: 'm3',
    members: [],
  };
  let phase: 'one' | 'two' | 'zero' = 'one';
  const responses: Record<string, unknown> = {
    'core.ping': { profile: 'test', dataRoot: 'test-archive-reconnect', sessionListEvents: true },
    'template.list': {
      templates: [template],
      tools: template.tools,
      providers: ['gateway'],
      defaultTools: [],
      thinkingEfforts: [],
    },
    'config.get': { missing: false, providers: { gateway: { models: [] } } },
    'group.chain': { status: 'idle', runningMemberIds: [], steps: [] },
    'group.work.list': { work: [] },
    'message.query': { messages: [], hasEarlier: false, earlierCursor: null },
  };
  const sockets = installSocket(calls, (method, params) => {
    if (method === 'session.list') {
      if (phase === 'one') {
        return params.archivedOnly === true
          ? { sessions: [archivedChild1], archivedCount: 1 }
          : { sessions: [parent], archivedCount: 1 };
      }
      if (phase === 'two') {
        return params.archivedOnly === true
          ? { sessions: [archivedChild1, archivedChild2], archivedCount: 2 }
          : { sessions: [parent], archivedCount: 2 };
      }
      return { sessions: [parent], archivedCount: 0 };
    }
    if (method === 'group.list') {
      return { groups: [parent], archivedCount: phase === 'zero' ? 0 : phase === 'one' ? 1 : 2 };
    }
    return responses[method] ?? {};
  });

  render(<App />);
  const toggle1 = await screen.findByTestId('archived-children-toggle');
  expect(toggle1.textContent).toContain('已归档子群 (1)');

  // Reconnect with count 1 -> 2 must trigger fresh archivedOnly reload
  phase = 'two';
  sockets[sockets.length - 1]!.triggerDisconnect();
  await waitFor(
    () => expect(screen.getByTestId('archived-children-toggle').textContent).toContain('已归档子群 (2)'),
    { timeout: 5000 },
  );

  // Reconnect with count 2 -> 0 must clear stale archivedSessions so toggle disappears
  phase = 'zero';
  sockets[sockets.length - 1]!.triggerDisconnect();
  await waitFor(
    () => expect(screen.queryByTestId('archived-children-toggle')).toBeNull(),
    { timeout: 5000 },
  );
});
