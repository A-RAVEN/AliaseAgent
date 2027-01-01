// @vitest-environment jsdom
// 统筹群顶栏只读 Worktree 状态徽标（change `add-coordinator-worktree-status-badges`）：
//   - 纯函数分支短名与状态摘要；
//   - 活跃隔离子群展示实时只读状态（+N / 落后 / 未提交 / 干净 / 目录缺失）；
//   - reclaimed 首帧展示「已回收」且零 group.workspace.status RPC；
//   - 单子群失败静默回退分支短名、手动刷新、并发有界与过期响应丢弃；
//   - 桌面与 remote=true 移动端只读无写按钮、零本机路径泄漏。
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type {
  CoreClient,
  GroupSummary,
  GroupWorkspaceIsolation,
  GroupWorkspaceStatus,
  Session,
} from '../protocol';
import {
  formatBranchShort,
  isWorktreeIsolation,
  summarizeWorktreeStatus,
  useChildWorktreeStatuses,
} from './ChildWorktreeBadges';
import { GroupLinks } from './GroupLinks';

afterEach(cleanup);

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const sessionBase: Session = {
  id: 'base',
  title: 'base',
  agentType: 'general',
  parentSessionId: null,
  createdAt: 0,
  updatedAt: 0,
  kind: 'group',
  overrides: null,
  reactionsEnabled: false,
  maxRounds: null,
  parallelEnabled: false,
  workspace: null,
  ownerMemberId: null,
};

function isolationOf(
  branch: string,
  state: 'active' | 'reclaimed' = 'active',
  overrides: Partial<GroupWorkspaceIsolation> = {},
): GroupWorkspaceIsolation {
  return {
    mode: 'git_worktree',
    state,
    branch,
    baseRef: 'main',
    sourceRoot: 'C:\\repo',
    workspacePath: 'C:\\repo-worktrees\\demo',
    createdAt: 100,
    reclaimedAt: state === 'reclaimed' ? 200 : null,
    ...overrides,
  };
}

function statusOf(
  groupId: string,
  overrides: Partial<GroupWorkspaceStatus> = {},
): GroupWorkspaceStatus {
  return {
    groupId,
    mode: 'git_worktree',
    state: 'active',
    sourceRoot: 'C:\\repo',
    workspacePath: 'C:\\repo-worktrees\\demo',
    branch: `aliasagent/${groupId}`,
    baseRef: 'main',
    createdAt: 100,
    reclaimedAt: null,
    exists: true,
    currentBranch: `aliasagent/${groupId}`,
    ahead: 0,
    behind: 0,
    dirty: false,
    dirtyCount: 0,
    dirtyFiles: [],
    diffStat: '',
    branchDiffStat: '',
    ...overrides,
  };
}

function parentGroup(overrides: Partial<GroupSummary> = {}): GroupSummary {
  return {
    id: 'parent',
    title: '统筹群',
    agentType: 'general',
    parentSessionId: null,
    createdAt: 0,
    updatedAt: 0,
    kind: 'group',
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: true,
    workspace: null,
    ownerMemberId: null,
    members: [],
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
    ...overrides,
  };
}

function childSession(id: string, overrides: Partial<Session> = {}): Session {
  return {
    ...sessionBase,
    id,
    title: id,
    parentGroupId: 'parent',
    ...overrides,
  };
}

function clientOf(
  handler: (method: string, params?: Record<string, unknown>) => unknown | Promise<unknown>,
) {
  const request = vi.fn(
    async (method: string, params?: Record<string, unknown>) => await handler(method, params),
  );
  return { request, client: { request } as unknown as CoreClient };
}

function renderLinks(options: {
  children: Session[];
  client: CoreClient;
  remote?: boolean;
  onError?: (message: string) => void;
}) {
  const props = {
    group: parentGroup(),
    sessions: options.children,
    client: options.client,
    templates: [] as string[],
    remote: options.remote,
    onNavigate: vi.fn(async () => {}),
    onReload: vi.fn(async () => true),
    onError: options.onError ?? vi.fn(),
  };
  const view = render(<GroupLinks {...props} />);
  return {
    ...props,
    view,
    update: (next: Partial<typeof props>) => view.rerender(<GroupLinks {...props} {...next} />),
  };
}

function badgeOf(groupId: string): HTMLElement {
  const badge = screen
    .getAllByTestId('child-worktree-badge')
    .find(element => element.dataset.groupId === groupId);
  if (!badge) throw new Error(`未找到 ${groupId} 的 Worktree 徽标`);
  return badge;
}

function expectNoLocalPaths(container: HTMLElement, needles: string[]) {
  const html = container.innerHTML;
  const text = container.textContent ?? '';
  const titles = [...container.querySelectorAll('[title]')].map(element => element.getAttribute('title') ?? '');
  for (const needle of needles) {
    expect(text, `正文不得泄漏本机路径 ${needle}`).not.toContain(needle);
    expect(html, `DOM 不得泄漏本机路径 ${needle}`).not.toContain(needle);
    for (const title of titles) {
      expect(title, `title 不得泄漏本机路径 ${needle}`).not.toContain(needle);
    }
  }
}

function expectNoWorktreeWriteButtons(container: HTMLElement) {
  const labels = [...container.querySelectorAll('button')].map(button => button.textContent ?? '');
  expect(labels.filter(label => /合并|回收|强删|强制/.test(label))).toEqual([]);
  expect(screen.queryByTestId('workspace-reclaim')).toBeNull();
  expect(screen.queryByTestId('workspace-merge')).toBeNull();
  expect(screen.queryByTestId('workspace-force-confirm')).toBeNull();
}

describe('formatBranchShort 与 summarizeWorktreeStatus', () => {
  it('去掉 aliasagent/ 前缀展示短名，空分支返回 null，其他分支保持原样', () => {
    expect(formatBranchShort('aliasagent/demo-a1b2c3')).toBe('demo-a1b2c3');
    expect(formatBranchShort('  aliasagent/demo  ')).toBe('demo');
    expect(formatBranchShort('feature/abc')).toBe('feature/abc');
    expect(formatBranchShort('aliasagent/')).toBe('aliasagent/');
    expect(formatBranchShort('')).toBeNull();
    expect(formatBranchShort('   ')).toBeNull();
    expect(formatBranchShort(null)).toBeNull();
    expect(formatBranchShort(undefined)).toBeNull();
    expect(isWorktreeIsolation(isolationOf('aliasagent/demo'))).toBe(true);
    expect(isWorktreeIsolation({ mode: 'isolated_dir', state: 'active' })).toBe(false);
    expect(isWorktreeIsolation(null)).toBe(false);
  });

  it('已回收只给「已回收」，即使携带实时状态也不展示实时数字', () => {
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo', 'reclaimed'), statusOf('g')))
      .toEqual({ tone: 'muted', text: '已回收' });
  });

  it('活跃空间首帧回退分支短名（无分支时用「隔离」），实时状态覆盖各状态文案与色调', () => {
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'))).toEqual({ tone: 'muted', text: 'demo' });
    expect(summarizeWorktreeStatus({ state: 'active', branch: null })).toEqual({ tone: 'muted', text: '隔离' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g', { exists: false })))
      .toEqual({ tone: 'warn', text: '目录缺失' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g', { dirty: true, dirtyCount: 2 })))
      .toEqual({ tone: 'warn', text: '未提交 2' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g', { dirty: true, dirtyCount: 2, ahead: 3 })))
      .toEqual({ tone: 'warn', text: '未提交 2 · +3' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g', { ahead: 2 })))
      .toEqual({ tone: 'accent', text: '+2' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g', { ahead: 2, behind: 1 })))
      .toEqual({ tone: 'accent', text: '+2 · 落后 1' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g')))
      .toEqual({ tone: 'ok', text: '干净' });
    expect(summarizeWorktreeStatus(isolationOf('aliasagent/demo'), statusOf('g', { behind: 4 })))
      .toEqual({ tone: 'ok', text: '干净 · 落后 4' });
  });
});

describe('GroupLinks 隔离子群只读 Worktree 徽标', () => {
  it('活跃隔离子群展示只读实时状态，已回收首帧展示已回收且不发 RPC，普通/非 Worktree 子群保持原链接', async () => {
    const children = [
      childSession('active-a', { workspaceIsolation: isolationOf('aliasagent/demo-a1b2c3') }),
      childSession('active-b', { workspaceIsolation: isolationOf('aliasagent/dirty-b') }),
      childSession('active-c', { workspaceIsolation: isolationOf('aliasagent/clean-c') }),
      childSession('active-d', { workspaceIsolation: isolationOf('aliasagent/missing-d') }),
      childSession('reclaimed-e', { workspaceIsolation: isolationOf('aliasagent/reclaimed-e', 'reclaimed') }),
      childSession('plain-f'),
      childSession('isolated-g', {
        workspaceIsolation: { mode: 'isolated_dir', state: 'active', branch: 'aliasagent/isolated-g' },
      }),
    ];
    const { request, client } = clientOf((method, params) => {
      if (method !== 'group.workspace.status') return {};
      const id = String(params?.groupId);
      if (id === 'active-a') return statusOf(id, { ahead: 2, behind: 1, currentBranch: 'aliasagent/demo-a1b2c3' });
      if (id === 'active-b') return statusOf(id, { dirty: true, dirtyCount: 3, ahead: 1 });
      if (id === 'active-c') return statusOf(id);
      if (id === 'active-d') return statusOf(id, { exists: false, currentBranch: null });
      return statusOf(id);
    });
    const { view } = renderLinks({ children, client });

    await waitFor(() => expect(badgeOf('active-b').textContent).toBe('dirty-b · 未提交 3 · +1'));
    expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3 · +2 · 落后 1');
    expect(badgeOf('active-a').dataset.tone).toBe('accent');
    expect(badgeOf('active-a').dataset.state).toBe('active');
    expect(badgeOf('active-a').title).toContain('aliasagent/demo-a1b2c3');
    expect(badgeOf('active-b').dataset.tone).toBe('warn');
    expect(badgeOf('active-c').textContent).toBe('clean-c · 干净');
    expect(badgeOf('active-c').dataset.tone).toBe('ok');
    expect(badgeOf('active-d').textContent).toBe('missing-d · 目录缺失');
    expect(badgeOf('active-d').dataset.tone).toBe('warn');
    expect(badgeOf('reclaimed-e').textContent).toBe('reclaimed-e · 已回收');
    expect(badgeOf('reclaimed-e').dataset.state).toBe('reclaimed');
    expect(badgeOf('reclaimed-e').dataset.tone).toBe('muted');
    expect(badgeOf('reclaimed-e').title).toContain('aliasagent/reclaimed-e');
    expect(screen.getAllByTestId('child-worktree-badge')).toHaveLength(5);
    expect(screen.getByText('子群 · plain-f')).toBeTruthy();
    expect(screen.getByText('子群 · isolated-g')).toBeTruthy();

    const statusCalls = request.mock.calls.filter(([method]) => method === 'group.workspace.status');
    expect(
      statusCalls
        .map(([, params]) => String((params as Record<string, unknown> | undefined)?.groupId ?? ''))
        .sort(),
    ).toEqual(['active-a', 'active-b', 'active-c', 'active-d']);
    expect(statusCalls.every(([, params]) => Object.keys(params ?? {}).join(',') === 'groupId')).toBe(true);
    expect(screen.getByTestId('refresh-child-worktrees').textContent).toBe('刷新分支状态');
    expect(screen.getByTestId('refresh-child-worktrees').getAttribute('aria-busy')).toBeNull();
    expectNoWorktreeWriteButtons(view.container);
    expectNoLocalPaths(view.container, ['C:\\repo', 'repo-worktrees']);
  });

  it('首帧先展示分支短名，实时状态返回后再替换，且不产生额外请求', async () => {
    const pending = deferred<GroupWorkspaceStatus>();
    const { request, client } = clientOf(method => (method === 'group.workspace.status' ? pending.promise : {}));
    const children = [childSession('active-a', { workspaceIsolation: isolationOf('aliasagent/demo-a1b2c3') })];
    renderLinks({ children, client });

    expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3');
    expect(badgeOf('active-a').dataset.tone).toBe('muted');
    expect(badgeOf('active-a').title).toContain('aliasagent/demo-a1b2c3');
    expect(request).toHaveBeenCalledTimes(1);

    await act(async () => {
      pending.resolve(statusOf('active-a', { ahead: 4 }));
      await pending.promise;
    });
    await waitFor(() => expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3 · +4'));
    expect(badgeOf('active-a').dataset.tone).toBe('accent');
    expect(request).toHaveBeenCalledTimes(1);
  });

  it('单个子群查询失败时静默回退分支短名，不影响其他子群且不触发 onError', async () => {
    const onError = vi.fn();
    const { request, client } = clientOf((method, params) => {
      if (method !== 'group.workspace.status') return {};
      const id = String(params?.groupId);
      if (id === 'broken') throw new Error('状态读取失败');
      return statusOf(id, { ahead: 2 });
    });
    const children = [
      childSession('broken', { workspaceIsolation: isolationOf('aliasagent/broken-branch') }),
      childSession('healthy', { workspaceIsolation: isolationOf('aliasagent/healthy-branch') }),
    ];
    const { view } = renderLinks({ children, client, onError });

    await waitFor(() => expect(badgeOf('healthy').textContent).toBe('healthy-branch · +2'));
    await waitFor(() => expect(screen.getByTestId('refresh-child-worktrees').getAttribute('aria-busy')).toBeNull());
    expect(badgeOf('broken').textContent).toBe('broken-branch');
    expect(badgeOf('broken').dataset.tone).toBe('muted');
    expect(onError).not.toHaveBeenCalled();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(request.mock.calls.filter(([method]) => method === 'group.workspace.status')).toHaveLength(2);
    expectNoLocalPaths(view.container, ['C:\\repo', 'repo-worktrees']);
  });

  it('点击刷新分支状态重新拉取只读状态，刷新失败时回退分支短名', async () => {
    let round = 0;
    const { request, client } = clientOf((method, params) => {
      if (method !== 'group.workspace.status') return {};
      round += 1;
      const id = String(params?.groupId);
      if (round === 1) return statusOf(id, { ahead: 1 });
      if (round === 2) return statusOf(id, { ahead: 0, behind: 0, dirty: false });
      throw new Error('刷新失败');
    });
    const children = [childSession('active-a', { workspaceIsolation: isolationOf('aliasagent/demo-a1b2c3') })];
    renderLinks({ children, client });

    await waitFor(() => expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3 · +1'));
    fireEvent.click(screen.getByTestId('refresh-child-worktrees'));
    await waitFor(() => expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3 · 干净'));
    expect(badgeOf('active-a').dataset.tone).toBe('ok');

    fireEvent.click(screen.getByTestId('refresh-child-worktrees'));
    await waitFor(() => expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3'));
    expect(badgeOf('active-a').dataset.tone).toBe('muted');
    expect(request.mock.calls).toEqual([
      ['group.workspace.status', { groupId: 'active-a' }],
      ['group.workspace.status', { groupId: 'active-a' }],
      ['group.workspace.status', { groupId: 'active-a' }],
    ]);
  });

  it('remote=true 移动端只展示只读徽标与只读刷新，无写按钮且不泄漏本机路径', async () => {
    const secretRoot = 'C:\\secret-source-root';
    const secretWorktree = 'C:\\secret-worktree-path';
    const { request, client } = clientOf((method, params) => {
      if (method !== 'group.workspace.status') return {};
      return statusOf(String(params?.groupId), {
        ahead: 1,
        sourceRoot: secretRoot,
        workspacePath: secretWorktree,
        dirtyFiles: [secretWorktree + '\\file.txt'],
        branchDiffStat: secretWorktree + '\\file.txt | 1 +',
      });
    });
    const children = [
      childSession('active-a', {
        workspaceIsolation: isolationOf('aliasagent/demo-a1b2c3', 'active', {
          sourceRoot: secretRoot,
          workspacePath: secretWorktree,
        }),
      }),
      childSession('reclaimed-e', {
        workspaceIsolation: isolationOf('aliasagent/reclaimed-e', 'reclaimed', {
          sourceRoot: secretRoot,
          workspacePath: secretWorktree,
        }),
      }),
    ];
    const { view } = renderLinks({ children, client, remote: true });

    await waitFor(() => expect(badgeOf('active-a').textContent).toBe('demo-a1b2c3 · +1'));
    expect(badgeOf('reclaimed-e').textContent).toBe('reclaimed-e · 已回收');
    fireEvent.click(screen.getByTestId('refresh-child-worktrees'));
    await waitFor(() =>
      expect(request.mock.calls.filter(([method]) => method === 'group.workspace.status')).toHaveLength(2),
    );
    expect(request.mock.calls.every(([method]) => method === 'group.workspace.status')).toBe(true);
    expectNoWorktreeWriteButtons(view.container);
    expectNoLocalPaths(view.container, [secretRoot, secretWorktree, 'secret']);
  });

  it('仅已回收隔离子群时不发起 group.workspace.status，也不显示刷新按钮', () => {
    const { request, client } = clientOf(() => ({}));
    const children = [
      childSession('reclaimed-e', { workspaceIsolation: isolationOf('aliasagent/reclaimed-e', 'reclaimed') }),
    ];
    renderLinks({ children, client });

    expect(badgeOf('reclaimed-e').textContent).toBe('reclaimed-e · 已回收');
    expect(request).not.toHaveBeenCalled();
    expect(screen.queryByTestId('refresh-child-worktrees')).toBeNull();
  });

  it('活跃子群状态查询并发有界（最多 4 个在途）并逐个完成', async () => {
    const pending = new Map<string, ReturnType<typeof deferred<GroupWorkspaceStatus>>>();
    const started: string[] = [];
    let inFlight = 0;
    let peak = 0;
    const request = vi.fn((method: string, params?: Record<string, unknown>) => {
      if (method !== 'group.workspace.status') return Promise.resolve({});
      const id = String(params?.groupId ?? '');
      started.push(id);
      inFlight += 1;
      peak = Math.max(peak, inFlight);
      const item = deferred<GroupWorkspaceStatus>();
      pending.set(id, item);
      return item.promise.then(status => {
        inFlight -= 1;
        return status;
      });
    });
    const client = { request } as unknown as CoreClient;
    const children = Array.from({ length: 6 }, (_, index) =>
      childSession(`child-${index}`, { workspaceIsolation: isolationOf(`aliasagent/child-${index}`) }),
    );
    renderLinks({ children, client });

    await waitFor(() => expect(started).toHaveLength(4));
    expect(peak).toBe(4);
    expect(inFlight).toBe(4);

    pending.get(started[0])!.resolve(statusOf(started[0], { ahead: 1 }));
    await waitFor(() => expect(started).toHaveLength(5));
    expect(peak).toBe(4);

    const releaseAll = () => {
      for (const [id, item] of [...pending]) {
        item.resolve(statusOf(id, { ahead: 1 }));
        pending.delete(id);
      }
    };
    releaseAll();
    await waitFor(() => expect(started).toHaveLength(6));
    releaseAll();
    await waitFor(() =>
      expect(
        screen.getAllByTestId('child-worktree-badge').every(badge => badge.textContent?.endsWith('· +1')),
      ).toBe(true),
    );
    expect(peak).toBe(4);
    expect(inFlight).toBe(0);
  });

  it('重复刷新时丢弃过期响应，只采用最新一轮结果', async () => {
    const pending: Array<ReturnType<typeof deferred<GroupWorkspaceStatus>>> = [];
    const request = vi.fn((_method: string, _params?: Record<string, unknown>) => {
      const item = deferred<GroupWorkspaceStatus>();
      pending.push(item);
      return item.promise;
    });
    const client = { request } as unknown as CoreClient;
    const children = [childSession('child-1', { workspaceIsolation: isolationOf('aliasagent/child-1') })];
    render(<HookProbe groupId="parent-1" children={children} client={client} />);

    await waitFor(() => expect(pending).toHaveLength(1));
    fireEvent.click(screen.getByTestId('probe-refresh'));
    await waitFor(() => expect(pending).toHaveLength(2));

    await act(async () => {
      pending[0].resolve(statusOf('child-1', { ahead: 9 }));
      await Promise.resolve();
    });
    expect(screen.getByTestId('probe-statuses').textContent).toBe('{}');

    await act(async () => {
      pending[1].resolve(statusOf('child-1', { ahead: 1 }));
      await Promise.resolve();
    });
    await waitFor(() => expect(screen.getByTestId('probe-statuses').textContent).toContain('"ahead":1'));
    expect(screen.getByTestId('probe-statuses').textContent).not.toContain('"ahead":9');
  });
});

function HookProbe({
  groupId,
  children,
  client,
}: {
  groupId: string;
  children: Session[];
  client: CoreClient;
}) {
  const { statuses, refresh, refreshing } = useChildWorktreeStatuses(groupId, children, client);
  return (
    <div>
      <span data-testid="probe-statuses">{JSON.stringify(statuses)}</span>
      <span data-testid="probe-refreshing">{refreshing ? 'true' : 'false'}</span>
      <button type="button" data-testid="probe-refresh" onClick={refresh}>refresh</button>
    </div>
  );
}
