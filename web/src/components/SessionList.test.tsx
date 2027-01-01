// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Session } from '../protocol';
import { SessionList } from './SessionList';

vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: () => number }) => ({
    getTotalSize: () => count * estimateSize(),
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, start: index * estimateSize() })),
  }),
}));

afterEach(cleanup);

const session: Session = {
  id: 'session',
  title: '原会话',
  agentType: 'general',
  parentSessionId: null,
  createdAt: 0,
  updatedAt: 0,
  kind: 'single',
  overrides: null,
  reactionsEnabled: false,
  maxRounds: null,
  parallelEnabled: false,
  workspace: null,
  ownerMemberId: null,
};

function setup() {
  const props = {
    sessions: [session],
    currentSessionId: session.id,
    onSelect: vi.fn(),
    onCreate: vi.fn(),
    onRename: vi.fn(),
    onDelete: vi.fn(),
  };
  const view = render(<SessionList {...props} />);
  const edit = () => {
    fireEvent.click(screen.getByRole('button', { name: `重命名 ${session.title}` }));
    return screen.getByRole<HTMLInputElement>('textbox', { name: '会话名称' });
  };
  return { ...props, edit, disconnect: () => view.rerender(<SessionList {...props} disabled />) };
}

describe('SessionList 内联重命名', () => {
  it('点击取消丢弃草稿并保留原会话和选中状态', () => {
    const { edit, onRename, onSelect } = setup();
    const field = edit();
    fireEvent.change(field, { target: { value: '不保存的草稿' } });
    fireEvent.blur(field);
    fireEvent.click(screen.getByRole('button', { name: '取消' }));

    expect(onRename).not.toHaveBeenCalled();
    expect(onSelect).not.toHaveBeenCalled();
    expect(screen.getByTestId('session-row').getAttribute('aria-current')).toBe('true');
    expect(edit().value).toBe(session.title);
  });

  it('点击保存提交去除首尾空白的名称，同时保持选中会话', () => {
    const { edit, onRename, onSelect } = setup();
    fireEvent.change(edit(), { target: { value: ' 新会话名称 ' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    expect(onRename).toHaveBeenCalledExactlyOnceWith(session.id, '新会话名称');
    expect(onSelect).not.toHaveBeenCalled();
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(screen.getByTestId('session-row').getAttribute('aria-current')).toBe('true');
  });

  it('输入法确认不提交，随后普通 Enter 提交，Escape 取消', () => {
    const { edit, onRename } = setup();
    const field = edit();
    fireEvent.change(field, { target: { value: '中文组词' } });
    const composingEnter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true });
    Object.defineProperty(composingEnter, 'isComposing', { value: true });
    fireEvent(field, composingEnter);
    fireEvent.keyDown(field, { key: 'Enter', keyCode: 229 });
    expect(onRename).not.toHaveBeenCalled();
    expect(field.value).toBe('中文组词');

    fireEvent.keyDown(field, { key: 'Enter' });
    expect(onRename).toHaveBeenCalledExactlyOnceWith(session.id, '中文组词');
    fireEvent.keyDown(edit(), { key: 'Escape' });
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(onRename).toHaveBeenCalledTimes(1);
  });

  it('空白或断线时不可提交，仍可取消', () => {
    const { edit, onRename, disconnect } = setup();
    const field = edit();
    fireEvent.change(field, { target: { value: '   ' } });
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存' }).disabled).toBe(true);
    fireEvent.keyDown(field, { key: 'Enter' });
    fireEvent.change(field, { target: { value: '未联网的草稿' } });
    disconnect();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存' }).disabled).toBe(true);
    fireEvent.keyDown(field, { key: 'Enter' });
    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(onRename).not.toHaveBeenCalled();
  });
});

describe('会话树', () => {
  const group = (id: string, parentGroupId: string | null = null): Session =>
    ({ ...session, id, title: id, kind: 'group', parentGroupId });
  const sessions = [group('孙群', '子群'), group('独立'), group('子群', '开发群'),
    group('同级', '开发群'), group('开发群'), group('可见', '不可见')];
  const ids = () => screen.getAllByTestId('session-row').map(row => row.dataset.sessionId);
  const button = (name: string) => screen.getByRole('button', { name });
  function show() {
    const props = { sessions, currentSessionId: '独立', onSelect: vi.fn(), onCreate: vi.fn(),
      onRename: vi.fn(), onDelete: vi.fn() };
    const view = render(<SessionList {...props} />);
    return { ...props, update: (currentSessionId: string, items = sessions) =>
      view.rerender(<SessionList {...props} sessions={items} currentSessionId={currentSessionId} />) };
  }

  it('分支按最近活动提升，缺失上级的群留在根层，点击子群使用其自身 ID', () => {
    const { onSelect } = show();
    expect(ids()).toEqual(['开发群', '子群', '孙群', '同级', '独立', '可见']);
    expect(screen.getAllByTestId('session-row').map(row => row.parentElement?.dataset.depth))
      .toEqual(['0', '1', '2', '1', '0', '0']);
    expect(screen.getByTestId('session-list').innerHTML).not.toContain('不可见');
    fireEvent.click(screen.getByText('孙群'));
    expect(onSelect).toHaveBeenCalledWith('孙群');
  });

  it('折叠不切换群，保持内层状态，外部选中展开路径，刷新不重置折叠', () => {
    const { onSelect, update } = show();
    fireEvent.click(button('折叠 子群'));
    fireEvent.click(button('折叠 开发群'));
    expect(ids()).toEqual(['开发群', '独立', '可见']);
    fireEvent.click(button('展开 开发群'));
    expect(ids()).not.toContain('孙群');
    fireEvent.click(button('折叠 开发群'));
    expect(onSelect).not.toHaveBeenCalled();
    update('孙群');
    expect(screen.getByText('孙群').closest('button')?.getAttribute('aria-current')).toBe('true');
    fireEvent.click(button('折叠 开发群'));
    update('孙群', [...sessions]);
    expect(ids()).not.toContain('孙群');
    update('孙群', [group('子群','独立'),...sessions.filter(g => g.id !== '子群')]);
    expect(ids()).toEqual(['独立', '子群', '孙群', '开发群', '可见']);
  });

  it('断开异常循环，每个群可访问一次，忽略旧的子运行字段', () => {
    const { update } = show();
    update('甲', [group('甲','乙'),group('乙','甲'),{...group('普通群'),parentSessionId:'甲'}]);
    expect(ids()).toEqual(['乙','甲','普通群']);
    fireEvent.click(button('折叠 乙'));
    expect(ids()).toEqual(['乙','普通群']);
  });

  it('渲染四态状态指示并在父群折叠时上卷子群状态（idle 不渲染多余 DOM）', () => {
    const items: Session[] = [
      { ...group('idle群'), latestPublicSeq: 5 },
      { ...group('工作群'), busy: true, runningCount: 2, latestPublicSeq: 5 },
      { ...group('失败群'), needsAttention: true, attentionKey: 'k-fail', latestPublicSeq: 5 },
      { ...group('未读群'), latestPublicSeq: 10 },
      { ...group('父群'), latestPublicSeq: 2 },
      { ...group('子群忙', '父群'), busy: true, runningCount: 1, latestPublicSeq: 3 },
    ];
    const readState = {
      baselineInitialized: true,
      readSeq: { idle群: 5, 工作群: 5, 失败群: 5, 未读群: 4, 父群: 2, 子群忙: 3 },
      dismissedAttention: {},
    };
    render(
      <SessionList
        sessions={items}
        currentSessionId="idle群"
        onSelect={vi.fn()}
        onCreate={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        readState={readState}
      />,
    );
    const indicatorFor = (id: string) =>
      screen
        .getAllByTestId('session-row')
        .find((el) => el.dataset.sessionId === id)
        ?.querySelector('[data-testid="session-status-indicator"]');

    expect(indicatorFor('idle群')).toBeNull();
    const workingIndicator = indicatorFor('工作群');
    expect(workingIndicator?.getAttribute('data-status')).toBe('working');
    expect(workingIndicator?.getAttribute('aria-label')).toContain('2 位成员');
    expect(workingIndicator?.querySelector('.status-spinner-running')).toBeTruthy();
    expect(workingIndicator?.textContent).toContain('2 运行中');
    expect(workingIndicator?.innerHTML).not.toContain('animate-pulse');
    expect(indicatorFor('失败群')?.getAttribute('data-status')).toBe('attention');
    expect(indicatorFor('未读群')?.getAttribute('data-status')).toBe('unread');
    expect(indicatorFor('父群')).toBeNull();

    // 子群忙单成员显示「运行中」可见胶囊
    const childWorking = indicatorFor('子群忙');
    expect(childWorking?.getAttribute('data-status')).toBe('working');
    expect(childWorking?.textContent).toContain('运行中');
    expect(childWorking?.textContent).not.toContain('1 运行中');

    // 折叠父群后，子群忙的状态上卷到父群并保留可见胶囊与旋转指示器
    fireEvent.click(button('折叠 父群'));
    const rolledUp = indicatorFor('父群');
    expect(rolledUp?.getAttribute('data-status')).toBe('working');
    expect(rolledUp?.getAttribute('data-from-descendant')).toBe('true');
    expect(rolledUp?.getAttribute('aria-label')).toBe('含子群正在工作');
    expect(rolledUp?.querySelector('.status-spinner-running')).toBeTruthy();
    expect(rolledUp?.textContent).toContain('运行中');
  });
});

describe('已归档（N）折叠区', () => {
  const active = (id: string, title: string): Session => ({ ...session, id, title, kind: 'group' });
  const archived = (id: string, title: string): Session => ({
    ...active(id, title),
    archivedAt: 100,
    archivedByKind: 'caller',
    createdByCallerName: 'Codex',
  });
  const baseProps = {
    sessions: [active('活跃群', '活跃群')],
    currentSessionId: '活跃群',
    onSelect: vi.fn(),
    onCreate: vi.fn(),
    onRename: vi.fn(),
    onDelete: vi.fn(),
  };

  it('archivedCount 为 0 时不渲染任何归档占位（零空闲噪声）', () => {
    render(<SessionList {...baseProps} archivedCount={0} />);
    expect(screen.queryByTestId('archived-section')).toBeNull();
    expect(screen.queryByText(/已归档/)).toBeNull();
    // 未传 archivedCount（旧核心）同样不渲染。
    cleanup();
    render(<SessionList {...baseProps} />);
    expect(screen.queryByTestId('archived-section')).toBeNull();
  });

  it('archivedCount > 0 时在虚拟列表外渲染折叠区，展开才加载并按需回调恢复', () => {
    const onLoadArchived = vi.fn();
    const onRestoreArchived = vi.fn();
    render(
      <SessionList
        {...baseProps}
        archivedCount={1}
        archivedSessions={[archived('旧群', '旧群')]}
        onLoadArchived={onLoadArchived}
        onRestoreArchived={onRestoreArchived}
      />,
    );
    const section = screen.getByTestId('archived-section');
    // 折叠区必须在虚拟滚动容器（session-list）之外，绝不混入行数组。
    expect(screen.getByTestId('session-list').contains(section)).toBe(false);
    expect(screen.getByTestId('archived-toggle').textContent).toContain('已归档（1）');
    expect(screen.queryByTestId('archived-row')).toBeNull();
    expect(onLoadArchived).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('archived-toggle'));
    expect(onLoadArchived).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('archived-row').dataset.sessionId).toBe('旧群');
    // 主列表的活跃行不受归档区影响。
    expect(screen.getAllByTestId('session-row').map(row => row.dataset.sessionId)).toEqual(['活跃群']);

    fireEvent.click(screen.getByTestId('archived-restore'));
    expect(onRestoreArchived).toHaveBeenCalledExactlyOnceWith('旧群');
    expect(baseProps.onSelect).not.toHaveBeenCalled();
  });

  it('当前会话指向已归档群时自动展开并高亮该项', () => {
    const onLoadArchived = vi.fn();
    const onSelect = vi.fn();
    render(
      <SessionList
        {...baseProps}
        currentSessionId="旧群"
        onSelect={onSelect}
        archivedCount={1}
        archivedSessions={[archived('旧群', '旧群')]}
        onLoadArchived={onLoadArchived}
      />,
    );
    const row = screen.getByTestId('archived-row');
    expect(row.dataset.sessionId).toBe('旧群');
    expect(row.getAttribute('aria-current')).toBe('true');
    expect(screen.getByTestId('archived-toggle').getAttribute('aria-expanded')).toBe('true');
    fireEvent.click(row);
    expect(onSelect).toHaveBeenCalledWith('旧群');
  });
});

describe('隔离子群只读 Worktree 标记', () => {
  const worktreeSession = (
    id: string,
    state: 'active' | 'reclaimed',
    extra: Partial<Session> = {},
  ): Session => ({
    ...session,
    id,
    title: id,
    kind: 'group',
    workspaceIsolation: {
      mode: 'git_worktree',
      state,
      branch: `aliasagent/${id}`,
      baseRef: 'main',
      sourceRoot: 'C:\\repo',
      workspacePath: `C:\\repo-worktrees\\${id}`,
      createdAt: 1,
      reclaimedAt: state === 'reclaimed' ? 2 : null,
    },
    ...extra,
  });

  it('活跃隔离子群显示「隔离」与 title 分支提示，已回收显示「已回收」，不挤占既有状态指示', () => {
    const active = worktreeSession('子群A', 'active', {
      busy: true,
      runningCount: 1,
      latestPublicSeq: 5,
    });
    const reclaimed = worktreeSession('子群B', 'reclaimed');
    const plain: Session = { ...session, id: '普通群', title: '普通群', kind: 'group' };
    const isolatedDir: Session = {
      ...session,
      id: '目录群',
      title: '目录群',
      kind: 'group',
      workspaceIsolation: { mode: 'isolated_dir', state: 'active', branch: 'aliasagent/目录群' },
    };
    render(
      <SessionList
        sessions={[active, reclaimed, plain, isolatedDir]}
        currentSessionId="子群A"
        onSelect={vi.fn()}
        onCreate={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        readState={{
          baselineInitialized: true,
          readSeq: { 子群A: 5, 子群B: 0, 普通群: 0, 目录群: 0 },
          dismissedAttention: {},
        }}
      />,
    );
    const rowFor = (id: string) =>
      screen.getAllByTestId('session-row').find(row => row.dataset.sessionId === id)!;
    const badgeFor = (id: string) => rowFor(id).querySelector('[data-testid="session-worktree-badge"]');

    const activeRow = rowFor('子群A');
    expect(badgeFor('子群A')?.textContent).toBe('隔离');
    expect(badgeFor('子群A')?.getAttribute('data-state')).toBe('active');
    expect(activeRow.getAttribute('title')).toContain('隔离分支 aliasagent/子群A');
    expect(activeRow.querySelector('[data-testid="session-status-indicator"]')?.getAttribute('data-status')).toBe('working');

    const reclaimedRow = rowFor('子群B');
    expect(badgeFor('子群B')?.textContent).toBe('已回收');
    expect(badgeFor('子群B')?.getAttribute('data-state')).toBe('reclaimed');
    expect(reclaimedRow.getAttribute('title')).toContain('工作区已回收');

    expect(badgeFor('普通群')).toBeNull();
    expect(badgeFor('目录群')).toBeNull();
    expect(rowFor('普通群').getAttribute('title')).not.toContain('隔离');
    expect(screen.getByTestId('session-list').innerHTML).not.toContain('C:\\repo');
    expect(screen.getByTestId('session-list').innerHTML).not.toContain('repo-worktrees');
  });
});

describe('活跃父群下按 parentGroupId 折叠已归档子群', () => {
  const group = (id: string, extra: Partial<Session> = {}): Session => ({
    ...session,
    id,
    title: id,
    kind: 'group',
    ...extra,
  });
  const archivedChild = (id: string, parentGroupId: string, extra: Partial<Session> = {}): Session => ({
    ...group(id, { parentGroupId }),
    archivedAt: 100,
    archivedByKind: 'caller',
    ...extra,
  });
  type Props = Parameters<typeof SessionList>[0];
  const baseSessions = () => [group('统筹群'), group('活跃子群', { parentGroupId: '统筹群' })];
  const baseArchived = () => [
    archivedChild('旧子群A', '统筹群'),
    archivedChild('旧子群B', '统筹群'),
    group('独立旧群'),
  ];
  const renderList = (props: Partial<Props> = {}) => {
    const onSelect = vi.fn();
    const onLoadArchived = vi.fn();
    const onRestoreArchived = vi.fn();
    const view = render(
      <SessionList
        sessions={baseSessions()}
        currentSessionId="统筹群"
        onSelect={onSelect}
        onCreate={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        archivedCount={3}
        archivedSessions={baseArchived()}
        onLoadArchived={onLoadArchived}
        onRestoreArchived={onRestoreArchived}
        {...props}
      />,
    );
    return { ...view, onSelect, onLoadArchived, onRestoreArchived };
  };
  const listed = () => Array.from(document.querySelectorAll<HTMLElement>(
    '[data-testid="session-row"],[data-testid="archived-children-toggle"],[data-testid="archived-child-row"]',
  )).map((el) => el.dataset.sessionId ?? `toggle:${el.dataset.parentId}`);

  it('默认折叠挂在父群子列表末尾，展开后可只读回看与恢复，独立归档群留在底部区', () => {
    const { onSelect, onRestoreArchived } = renderList();
    expect(listed()).toEqual(['统筹群', '活跃子群', 'toggle:统筹群']);
    expect(screen.queryByTestId('archived-child-row')).toBeNull();
    const toggle = screen.getByTestId('archived-children-toggle');
    expect(toggle.textContent).toContain('已归档子群 (2)');
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    // 底部区只列其余独立归档群，不重复列出已挂到活跃父群下的子群。
    expect(screen.getByTestId('archived-toggle').textContent).toContain('已归档（1）');
    expect(screen.queryByTestId('archived-row')).toBeNull();
    fireEvent.click(screen.getByTestId('archived-toggle'));
    expect(screen.getAllByTestId('archived-row').map((row) => row.dataset.sessionId)).toEqual(['独立旧群']);

    fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(listed()).toEqual(['统筹群', '活跃子群', 'toggle:统筹群', '旧子群A', '旧子群B']);
    const rows = screen.getAllByTestId('archived-child-row');
    expect(rows.map((row) => row.dataset.sessionId)).toEqual(['旧子群A', '旧子群B']);
    expect(rows.every((row) =>
      row.querySelector('[data-testid="archived-badge"]')?.textContent === '已归档')).toBe(true);
    expect(screen.getAllByTestId('archived-restore')).toHaveLength(3);

    fireEvent.click(rows[0]);
    expect(onSelect).toHaveBeenCalledExactlyOnceWith('旧子群A');
    expect(onRestoreArchived).not.toHaveBeenCalled();
    const restoreB = rows[1].parentElement?.querySelector<HTMLButtonElement>('[data-testid="archived-restore"]');
    fireEvent.click(restoreB!);
    expect(onRestoreArchived).toHaveBeenCalledExactlyOnceWith('旧子群B');

    // 折叠父群时归档折叠行随子列表一起隐藏，再展开恢复原展开态。
    fireEvent.click(screen.getByRole('button', { name: '折叠 统筹群' }));
    expect(listed()).toEqual(['统筹群']);
    fireEvent.click(screen.getByRole('button', { name: '展开 统筹群' }));
    expect(listed()).toContain('旧子群B');
  });

  it('默认折叠不污染活跃未读状态；导航到已归档子群时自动展开父群与折叠行', () => {
    const archivedA = archivedChild('旧子群A', '统筹群', { latestPublicSeq: 99 });
    const readState = {
      baselineInitialized: true,
      readSeq: { 统筹群: 0, 活跃子群: 0 },
      dismissedAttention: {},
    };
    const pane = (currentSessionId: string) => (
      <SessionList
        sessions={[
          group('统筹群', { latestPublicSeq: 0 }),
          group('活跃子群', { parentGroupId: '统筹群', latestPublicSeq: 0 }),
        ]}
        currentSessionId={currentSessionId}
        onSelect={vi.fn()}
        onCreate={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        readState={readState}
        archivedCount={1}
        archivedSessions={[archivedA]}
      />
    );
    const { rerender } = render(pane('活跃子群'));
    expect(listed()).toEqual(['统筹群', '活跃子群', 'toggle:统筹群']);
    expect(screen.queryByTestId('archived-child-row')).toBeNull();
    // 已归档子群的未读序号不参与活跃状态聚合。
    expect(screen.getByTestId('session-list').querySelectorAll('[data-testid="session-status-indicator"]')).toHaveLength(0);
    // 只有子群归档时底部独立归档区不占位。
    expect(screen.queryByTestId('archived-section')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: '折叠 统筹群' }));
    expect(screen.queryByTestId('archived-children-toggle')).toBeNull();
    rerender(pane('旧子群A'));
    expect(screen.getByTestId('archived-child-row').dataset.sessionId).toBe('旧子群A');
    expect(screen.getByTestId('archived-child-row').getAttribute('aria-current')).toBe('true');
    expect(screen.getByTestId('archived-children-toggle').getAttribute('aria-expanded')).toBe('true');
  });

  it('未提供 onRestoreArchived（配对移动端）时不渲染任何恢复按钮，只读行仍可点选', () => {
    const onSelect = vi.fn();
    render(
      <SessionList
        sessions={baseSessions()}
        currentSessionId="统筹群"
        onSelect={onSelect}
        onCreate={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        archivedCount={2}
        archivedSessions={[archivedChild('旧子群A', '统筹群'), group('独立旧群')]}
      />,
    );
    fireEvent.click(screen.getByTestId('archived-children-toggle'));
    fireEvent.click(screen.getByTestId('archived-toggle'));
    expect(screen.getByTestId('archived-child-row').dataset.sessionId).toBe('旧子群A');
    expect(screen.getByTestId('archived-row').dataset.sessionId).toBe('独立旧群');
    expect(screen.queryAllByTestId('archived-restore')).toHaveLength(0);
    fireEvent.click(screen.getByTestId('archived-child-row'));
    expect(onSelect).toHaveBeenCalledExactlyOnceWith('旧子群A');
  });
});
