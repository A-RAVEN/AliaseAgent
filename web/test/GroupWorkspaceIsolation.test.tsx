// @vitest-environment jsdom
// 群级隔离工作区（change `add-group-workspace-isolation` G1a）Web 组件测试：
//   - GroupLinks 建子群三选一（默认 / 共享当前目录 / 新建隔离工作区），不暴露底层 Git 参数；
//   - GroupView 头部活跃分支标识与已回收只读标识，活跃隔离群禁止直接切换工作目录；
//   - GroupSettingsDialog 内查看分支状态、干净回收、脏树二次确认强制回收、移动端只读边界。
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { GroupView, type GroupViewProps } from '../src/group/GroupView';
import type { CoreClient, GroupMemberSummary, GroupSummary, GroupWorkspaceStatus } from '../src/protocol';
import { PhoneNavigation } from '../src/layout/phoneNavigation';
import type { MemberSnapshotState } from '../src/group/model';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function member(id: string, name: string): GroupMemberSummary {
  return {
    id,
    name,
    template: 'general',
    removedAt: null,
    overrides: null,
    effective: { tools: ['read_file'] },
  };
}

const members = () => [member('a', '甲'), member('b', '乙')];

function groupOf(list: GroupMemberSummary[]): GroupSummary {
  return {
    id: 'g-1',
    title: '测试群',
    agentType: 'general',
    parentSessionId: null,
    createdAt: 1,
    updatedAt: 1,
    kind: 'group',
    overrides: null,
    reactionsEnabled: true,
    maxRounds: null,
    parallelEnabled: true,
    workspace: null,
    ownerMemberId: list.find(m => m.removedAt === null)?.id ?? null,
    members: list,
    busy: false,
    runningMemberId: null,
    runningMemberIds: [],
  };
}

const activeIsolation = {
  mode: 'git_worktree',
  state: 'active' as const,
  branch: 'aliasagent/demo-a1b2c3',
  baseRef: 'main',
  sourceRoot: 'C:\\repo',
  workspacePath: 'C:\\repo-worktrees\\demo',
  createdAt: 100,
  reclaimedAt: null,
};

const reclaimedIsolation = { ...activeIsolation, state: 'reclaimed' as const, reclaimedAt: 200 };

function statusOf(overrides: Partial<GroupWorkspaceStatus> = {}): GroupWorkspaceStatus {
  return {
    groupId: 'g-1',
    mode: 'git_worktree',
    state: 'active',
    sourceRoot: 'C:\\repo',
    workspacePath: 'C:\\repo-worktrees\\demo',
    branch: 'aliasagent/demo-a1b2c3',
    baseRef: 'main',
    createdAt: 100,
    reclaimedAt: null,
    exists: true,
    currentBranch: 'aliasagent/demo-a1b2c3',
    ahead: 2,
    behind: 1,
    dirty: false,
    dirtyCount: 0,
    dirtyFiles: [],
    diffStat: '',
    branchDiffStat: ' src/app.rs | 4 ++--\n 1 file changed, 2 insertions(+), 2 deletions(-)',
    ...overrides,
  };
}

function fakeClient(handler: (method: string, params?: Record<string, unknown>) => unknown) {
  const request = vi.fn(async (method: string, params?: Record<string, unknown>) => handler(method, params));
  return { request, client: { request } as unknown as CoreClient };
}

function renderGroup(options: {
  members: GroupMemberSummary[];
  group?: Partial<GroupSummary>;
  client?: CoreClient;
  remote?: boolean;
  onReload?: () => Promise<boolean>;
}) {
  const onReload = options.onReload ?? vi.fn(async () => true);
  const onNavigate = vi.fn(async () => {});
  const onError = vi.fn();
  const client = options.client ?? ({ request: vi.fn(async () => ({})) } as unknown as CoreClient);
  const list = options.members;
  const snapshots: Record<string, MemberSnapshotState> = Object.fromEntries(
    list.map(entry => [entry.id, { status: 'empty', snapshot: null, error: null }]),
  );
  const view = (changes: Partial<GroupViewProps> = {}) => {
    const group: GroupSummary = { ...groupOf(list), ...options.group, ...(changes.group ?? {}) };
    return (
      <PhoneNavigation.Provider value={null}>
        <GroupView
          client={client}
          remote={options.remote}
          members={list}
          timeline={[]}
          lanes={[]}
          snapshots={snapshots}
          templates={['general']}
          thinkingEfforts={['high']}
          toolNames={['read_file']}
          streamingMembers={[]}
          chain={null}
          chainCompletedTick={0}
          hasEarlier={false}
          loadingEarlier={false}
          error={null}
          onLoadEarlier={() => {}}
          onReload={onReload}
          onReloadMemberSnapshot={() => {}}
          onError={onError}
          sessions={[]}
          onNavigate={onNavigate}
          {...changes}
          group={group}
        />
      </PhoneNavigation.Provider>
    );
  };
  const { rerender } = render(view());
  return {
    client,
    onReload,
    onNavigate,
    onError,
    update: (changes: Partial<GroupViewProps> = {}) => rerender(view(changes)),
  };
}

function childCreateCall(request: ReturnType<typeof fakeClient>['request']) {
  return request.mock.calls.find(([method]) => method === 'group.child.create') as
    | [string, Record<string, unknown>]
    | undefined;
}

describe('GroupLinks 建子群三选一', () => {
  it('父群有工作区时展示三选一，默认选应用默认目录并提交 workspace:null', async () => {
    const list = [member('a', '甲')];
    const created = fakeClient(method => method === 'group.child.create'
      ? { group: { id: 'g-child' } }
      : { groups: [] });
    const { onNavigate } = renderGroup({
      members: list,
      group: { workspace: 'C:\\repo\\shared' },
      client: created.client,
    });
    fireEvent.click(screen.getByText('建子群'));
    const options = screen.getByRole('radiogroup', { name: '子群工作目录' });
    expect(within(options).getByLabelText<HTMLInputElement>('应用默认目录').checked).toBe(true);
    expect(within(options).getByLabelText<HTMLInputElement>('共享当前目录').checked).toBe(false);
    expect(within(options).getByLabelText<HTMLInputElement>('新建隔离工作区（Git Worktree）').checked).toBe(false);
    // 不暴露任何底层 Git 参数输入。
    expect(document.querySelector('input[name="baseRef"], input[name="branch"]')).toBeNull();
    fireEvent.submit(screen.getByText('创建子群').closest('form')!);
    await waitFor(() => expect(childCreateCall(created.request)).toBeTruthy());
    const params = childCreateCall(created.request)![1];
    expect(params.workspace).toBeNull();
    expect(params).not.toHaveProperty('workspaceIsolation');
    await waitFor(() => expect(onNavigate).toHaveBeenCalledWith('g-child'));
  });

  it('选共享当前目录提交父群工作区，不发送隔离参数', async () => {
    const list = [member('a', '甲')];
    const created = fakeClient(method => method === 'group.child.create'
      ? { group: { id: 'g-child' } }
      : { groups: [] });
    renderGroup({
      members: list,
      group: { workspace: 'C:\\repo\\shared' },
      client: created.client,
    });
    fireEvent.click(screen.getByText('建子群'));
    fireEvent.click(screen.getByLabelText('共享当前目录'));
    expect(screen.getByLabelText<HTMLInputElement>('共享当前目录').checked).toBe(true);
    fireEvent.submit(screen.getByText('创建子群').closest('form')!);
    await waitFor(() => expect(childCreateCall(created.request)).toBeTruthy());
    const params = childCreateCall(created.request)![1];
    expect(params.workspace).toBe('C:\\repo\\shared');
    expect(params).not.toHaveProperty('workspaceIsolation');
    expect(params).not.toHaveProperty('baseRef');
    expect(params).not.toHaveProperty('branch');
  });

  it('选新建隔离工作区发送 workspace:null 与 workspaceIsolation {mode:"git_worktree"}', async () => {
    const list = [member('a', '甲')];
    const created = fakeClient(method => method === 'group.child.create'
      ? { group: { id: 'g-child' } }
      : { groups: [] });
    renderGroup({
      members: list,
      group: { workspace: 'C:\\repo\\shared' },
      client: created.client,
    });
    fireEvent.click(screen.getByText('建子群'));
    fireEvent.click(screen.getByLabelText('新建隔离工作区（Git Worktree）'));
    expect(screen.getByLabelText<HTMLInputElement>('新建隔离工作区（Git Worktree）').checked).toBe(true);
    fireEvent.submit(screen.getByText('创建子群').closest('form')!);
    await waitFor(() => expect(childCreateCall(created.request)).toBeTruthy());
    const params = childCreateCall(created.request)![1];
    expect(params.workspace).toBeNull();
    expect(params.workspaceIsolation).toEqual({ mode: 'git_worktree' });
    expect(params).not.toHaveProperty('baseRef');
    expect(params).not.toHaveProperty('branch');
  });

  it('父群未设置工作区时不显示三选一，仍按应用默认目录建子群', async () => {
    const list = [member('a', '甲')];
    const created = fakeClient(method => method === 'group.child.create'
      ? { group: { id: 'g-child' } }
      : { groups: [] });
    renderGroup({ members: list, client: created.client });
    fireEvent.click(screen.getByText('建子群'));
    expect(screen.queryByRole('radiogroup', { name: '子群工作目录' })).toBeNull();
    fireEvent.submit(screen.getByText('创建子群').closest('form')!);
    await waitFor(() => expect(childCreateCall(created.request)).toBeTruthy());
    const params = childCreateCall(created.request)![1];
    expect(params.workspace).toBeNull();
    expect(params).not.toHaveProperty('workspaceIsolation');
  });
});

describe('GroupView 群头部隔离标识与工作区切换限制', () => {
  it('活跃隔离群头部展示紧凑分支标识，禁止直接切换工作目录，仍可正常发送', () => {
    const { client } = renderGroup({
      members: members(),
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: activeIsolation },
    });
    const badge = screen.getByTestId('group-isolation-badge');
    expect(badge.dataset.state).toBe('active');
    expect(badge.textContent).toBe('隔离分支 · aliasagent/demo-a1b2c3');
    const edit = screen.getByTestId('group-workspace-edit') as HTMLButtonElement;
    expect(edit.disabled).toBe(true);
    expect(edit.getAttribute('aria-disabled')).toBe('true');
    expect(edit.title).toContain('隔离工作区');
    expect(edit.title).toContain('安全回收');
    expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(false);
    expect(client.request).not.toHaveBeenCalledWith('group.workspace.status', expect.anything());
  });

  it('已回收隔离群头部展示只读历史标识、禁用发送，仍保留重新绑定工作目录入口', () => {
    renderGroup({
      members: members(),
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: reclaimedIsolation },
    });
    const badge = screen.getByTestId('group-isolation-badge');
    expect(badge.dataset.state).toBe('reclaimed');
    expect(badge.textContent).toBe('工作区已回收（只读历史）');
    expect((screen.getByTestId('group-send') as HTMLButtonElement).disabled).toBe(true);
    const edit = screen.getByTestId('group-workspace-edit') as HTMLButtonElement;
    expect(edit.disabled).toBe(false);
  });
});

describe('群设置隔离工作区块：查看状态与安全回收', () => {
  it('桌面端查看分支状态并干净回收，提交归档与删分支选项并显示删除分支告警', async () => {
    const created = fakeClient(method => {
      if (method === 'group.workspace.status') return statusOf();
      if (method === 'group.workspace.reclaim') {
        return {
          groupId: 'g-1',
          state: 'reclaimed',
          reclaimedAt: 555,
          alreadyReclaimed: false,
          archived: true,
          branchDeleted: false,
          branchDeleteWarning: '工作区已回收，但保留了未删除的分支 "aliasagent/demo-a1b2c3"：分支未合并',
        };
      }
      return {};
    });
    const onReload = vi.fn(async () => true);
    const list = members();
    const { update } = renderGroup({
      members: list,
      client: created.client,
      onReload,
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: activeIsolation },
    });
    fireEvent.click(screen.getByTestId('group-settings'));
    const section = screen.getByTestId('group-workspace-isolation');
    expect(within(section).getByTestId('workspace-isolation-summary').textContent)
      .toBe('隔离分支 · aliasagent/demo-a1b2c3');
    fireEvent.click(within(section).getByTestId('workspace-status-refresh'));
    await waitFor(() => expect(created.request).toHaveBeenCalledWith('group.workspace.status', { groupId: 'g-1' }));
    const panel = await within(section).findByTestId('workspace-status');
    expect(panel.textContent).toContain('当前分支：aliasagent/demo-a1b2c3');
    expect(panel.textContent).toContain('领先 2 个提交');
    expect(panel.textContent).toContain('落后 1 个提交');
    expect(within(section).getByTestId('workspace-branch-diff').textContent).toContain('src/app.rs');
    expect(within(section).getByTestId('workspace-dirty-summary').textContent).toContain('未提交改动：0 个文件');
    expect(within(section).queryByTestId('workspace-dirty-warning')).toBeNull();
    fireEvent.click(within(section).getByTestId('workspace-reclaim-archive'));
    fireEvent.click(within(section).getByTestId('workspace-reclaim-delete-branch'));
    fireEvent.click(within(section).getByTestId('workspace-reclaim'));
    await waitFor(() => expect(created.request).toHaveBeenCalledWith('group.workspace.reclaim', {
      groupId: 'g-1', force: false, deleteBranch: true, archiveGroup: true,
    }));
    const result = await within(section).findByTestId('workspace-reclaim-result');
    expect(result.textContent).toContain('工作区已回收');
    expect(result.textContent).toContain('群已同时归档');
    expect(within(section).getByTestId('workspace-branch-warning').textContent).toContain('保留了未删除的分支');
    await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
    // 重拉后群进入已回收只读态：头部与设置区块同步更新，回收按钮与控件移除。
    update({
      group: {
        ...groupOf(list),
        workspace: 'C:\\repo-worktrees\\demo',
        workspaceIsolation: { ...reclaimedIsolation, reclaimedAt: 555 },
        archivedAt: 555,
        archivedByKind: 'user',
      },
    });
    await waitFor(() => expect(screen.getByTestId('group-isolation-badge').textContent).toBe('工作区已回收（只读历史）'));
    expect(screen.getByTestId('workspace-isolation-summary').textContent).toBe('工作区已回收（只读历史）');
    expect(screen.queryByTestId('workspace-reclaim')).toBeNull();
    expect(screen.queryByTestId('workspace-reclaim-controls')).toBeNull();
  });

  it('脏树警示存在未提交改动，未勾选二次确认时阻止回收，确认后才传 force:true', async () => {
    const dirtyStatus = statusOf({
      dirty: true,
      dirtyCount: 2,
      dirtyFiles: ['src/app.rs', 'notes.md'],
      diffStat: ' src/app.rs | 2 +-\n notes.md | 1 +\n 2 files changed, 2 insertions(+), 1 deletion(-)',
    });
    const created = fakeClient(method => {
      if (method === 'group.workspace.status') return dirtyStatus;
      if (method === 'group.workspace.reclaim') {
        return {
          groupId: 'g-1',
          state: 'reclaimed',
          reclaimedAt: 777,
          alreadyReclaimed: false,
          archived: false,
          branchDeleted: false,
        };
      }
      return {};
    });
    const onReload = vi.fn(async () => true);
    renderGroup({
      members: members(),
      client: created.client,
      onReload,
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: activeIsolation },
    });
    fireEvent.click(screen.getByTestId('group-settings'));
    fireEvent.click(screen.getByTestId('workspace-status-refresh'));
    const warning = await screen.findByTestId('workspace-dirty-warning');
    expect(warning.textContent).toContain('存在 2 个未提交改动');
    expect(screen.getByTestId('workspace-dirty-files').textContent).toContain('src/app.rs');
    expect(screen.getByTestId('workspace-dirty-files').textContent).toContain('notes.md');
    expect(screen.getByTestId('workspace-dirty-summary').textContent).toContain('未提交改动：2 个文件');
    const blocked = screen.getByTestId('workspace-reclaim') as HTMLButtonElement;
    expect(blocked.disabled).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('workspace-force-confirm').checked).toBe(false);
    fireEvent.click(blocked);
    expect(created.request.mock.calls.filter(([method]) => method === 'group.workspace.reclaim')).toHaveLength(0);
    fireEvent.click(screen.getByTestId('workspace-force-confirm'));
    expect((screen.getByTestId('workspace-reclaim') as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(screen.getByTestId('workspace-reclaim'));
    await waitFor(() => expect(created.request).toHaveBeenCalledWith('group.workspace.reclaim', {
      groupId: 'g-1', force: true, deleteBranch: false, archiveGroup: false,
    }));
    await waitFor(() => expect(onReload).toHaveBeenCalledOnce());
  });

  it('移动端仅展示只读分支/已回收状态与仅电脑端可管理提示，不显示回收按钮', async () => {
    const created = fakeClient(method => method === 'group.workspace.status' ? statusOf() : {});
    const list = members();
    const { update } = renderGroup({
      members: list,
      client: created.client,
      remote: true,
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: activeIsolation },
    });
    fireEvent.click(screen.getByTestId('group-settings'));
    const section = screen.getByTestId('group-workspace-isolation');
    expect(within(section).getByTestId('workspace-isolation-summary').textContent)
      .toBe('隔离分支 · aliasagent/demo-a1b2c3');
    expect(within(section).getByTestId('workspace-isolation-remote').textContent).toContain('仅电脑端可管理');
    expect(within(section).queryByTestId('workspace-reclaim')).toBeNull();
    expect(within(section).queryByTestId('workspace-reclaim-controls')).toBeNull();
    expect(within(section).queryByTestId('workspace-force-confirm')).toBeNull();
    expect(within(section).queryByTestId('workspace-reclaim-archive')).toBeNull();
    fireEvent.click(within(section).getByTestId('workspace-status-refresh'));
    await within(section).findByTestId('workspace-status');
    expect(created.request).toHaveBeenCalledWith('group.workspace.status', { groupId: 'g-1' });
    expect(created.request.mock.calls.filter(([method]) => method === 'group.workspace.reclaim')).toHaveLength(0);
    expect(within(section).queryByTestId('workspace-reclaim')).toBeNull();
    update({
      group: {
        ...groupOf(list),
        workspace: 'C:\\repo-worktrees\\demo',
        workspaceIsolation: reclaimedIsolation,
      },
    });
    await waitFor(() => expect(screen.getByTestId('group-isolation-badge').textContent).toBe('工作区已回收（只读历史）'));
    expect(screen.getByTestId('workspace-isolation-summary').textContent).toBe('工作区已回收（只读历史）');
    expect(screen.getByTestId('workspace-isolation-remote').textContent).toContain('仅电脑端可管理');
    expect(screen.queryByTestId('workspace-reclaim')).toBeNull();
  });

  it('单成员隔离群也提供群设置入口，可在设置内查看状态与回收', async () => {
    const created = fakeClient(method => method === 'group.workspace.status' ? statusOf() : {});
    renderGroup({
      members: [member('a', '甲')],
      client: created.client,
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: activeIsolation },
    });
    const settings = screen.getByTestId('group-settings');
    expect(settings.textContent).toBe('群设置');
    fireEvent.click(settings);
    expect(screen.getByTestId('group-workspace-isolation')).toBeTruthy();
    expect(screen.getByTestId('workspace-reclaim')).toBeTruthy();
  });

  it('查看分支状态失败时内联报错，不伪造状态摘要', async () => {
    const created = fakeClient(method => {
      if (method === 'group.workspace.status') throw new Error('读取失败');
      return {};
    });
    renderGroup({
      members: members(),
      client: created.client,
      group: { workspace: 'C:\\repo-worktrees\\demo', workspaceIsolation: activeIsolation },
    });
    fireEvent.click(screen.getByTestId('group-settings'));
    fireEvent.click(screen.getByTestId('workspace-status-refresh'));
    const alert = await screen.findByTestId('workspace-isolation-error');
    expect(alert.textContent).toContain('读取分支状态失败');
    expect(alert.textContent).toContain('读取失败');
    expect(screen.queryByTestId('workspace-status')).toBeNull();
  });

  it('统筹群开关：桌面端可勾选发送 workspaceIsolationEnabled，移动端只读禁用', async () => {
    const created = fakeClient(() => ({}));
    const onReload = vi.fn().mockResolvedValue(undefined);
    const { update } = renderGroup({
      members: members(),
      client: created.client,
      onReload,
      group: { workspace: 'C:\\repo', workspaceIsolationEnabled: false },
    });
    fireEvent.click(screen.getByTestId('group-settings'));
    const toggle = screen.getByTestId<HTMLInputElement>('workspace-isolation-toggle');
    expect(toggle.checked).toBe(false);
    expect(toggle.disabled).toBe(false);
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(created.request).toHaveBeenCalledWith('group.update', {
        groupId: 'g-1',
        workspaceIsolationEnabled: true,
      }),
    );
    await waitFor(() => expect(onReload).toHaveBeenCalledOnce());

    // Mobile remote view keeps the toggle strictly disabled.
    update({ remote: true, group: { ...groupOf(members()), workspace: 'C:\\repo', workspaceIsolationEnabled: true } });
    const mobileToggle = screen.getByTestId<HTMLInputElement>('workspace-isolation-toggle');
    expect(mobileToggle.checked).toBe(true);
    expect(mobileToggle.disabled).toBe(true);
  });

  it('成员写路径白名单展示与编辑：改 peerNotes 时绝不丢失 writablePaths，移动端只读且保留白名单', async () => {
    const created = fakeClient(() => ({ configRevision: 'rev-2' }));
    const onReload = vi.fn().mockResolvedValue(undefined);
    const planner: GroupMemberSummary = {
      ...member('p', '规划员'),
      overrides: {
        peerNotes: '原备注',
        writablePaths: ['openspec/**', 'Docs/**', '*.md'],
      },
    };
    const list = [member('a', '群主'), planner];
    const { update } = renderGroup({
      members: list,
      client: created.client,
      onReload,
      group: { workspace: 'C:\\repo', workspaceIsolationEnabled: true },
    });
    expect(screen.getByTestId('member-writable-paths-p').textContent).toContain('openspec/**, Docs/**, *.md');
    fireEvent.click(screen.getByTestId('member-edit-p'));
    fireEvent.change(screen.getByTestId('peer-notes-p'), { target: { value: '新备注' } });
    fireEvent.click(screen.getByTestId('member-save-p'));
    await waitFor(() =>
      expect(created.request).toHaveBeenCalledWith(
        'group.member.update',
        expect.objectContaining({
          groupId: 'g-1',
          memberId: 'p',
          overrides: expect.objectContaining({
            peerNotes: '新备注',
            writablePaths: ['openspec/**', 'Docs/**', '*.md'],
          }),
        }),
      ),
    );

    // Desktop edits writablePaths explicitly (including empty [] for read-only).
    fireEvent.change(screen.getByTestId('writable-paths-p'), { target: { value: '' } });
    fireEvent.click(screen.getByTestId('member-save-p'));
    await waitFor(() =>
      expect(created.request).toHaveBeenCalledWith(
        'group.member.update',
        expect.objectContaining({
          groupId: 'g-1',
          memberId: 'p',
          overrides: expect.objectContaining({ writablePaths: [] }),
        }),
      ),
    );

    // Mobile remote disables writablePaths editing controls while preserving original writablePaths on save.
    created.request.mockClear();
    update({ remote: true, group: { ...groupOf(list), workspace: 'C:\\repo', workspaceIsolationEnabled: true } });
    expect(screen.getByTestId<HTMLInputElement>('writable-paths-enabled-p').disabled).toBe(true);
    expect(screen.getByTestId<HTMLInputElement>('writable-paths-p').disabled).toBe(true);
    expect(screen.getByTestId('writable-paths-remote-note-p').textContent).toContain('仅电脑端可修改');
    fireEvent.change(screen.getByTestId('peer-notes-p'), { target: { value: '移动端备注' } });
    fireEvent.click(screen.getByTestId('member-save-p'));
    await waitFor(() =>
      expect(created.request).toHaveBeenCalledWith(
        'group.member.update',
        expect.objectContaining({
          groupId: 'g-1',
          memberId: 'p',
          overrides: expect.objectContaining({
            peerNotes: '移动端备注',
            writablePaths: ['openspec/**', 'Docs/**', '*.md'],
          }),
        }),
      ),
    );
  });
});
