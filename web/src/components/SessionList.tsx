// 会话侧栏（change `web-management-ui` 任务 1.3 / design D7）：
// 新建会话 · 删除（确认浮层）· 重命名（内联）。
//
// 虚拟滚动沿用 change `web-chat-screen`（几百~几千会话只渲染可视区，行高 36px：
// text-sm(20) + py-2(8×2)）。删除确认不占虚拟行（侧栏内的浮层），行高保持恒定。
//
// change `gui-polish-batch` D3：模板切换入口搬到单聊输入区（`Composer`），本组件的
// 模板 props、页脚模板下拉 / 群说明 / 失败提示区块全部移除；页脚槽只剩 `ChatShell`
// 的 `sidebarFooter`（全局设置菜单 + 用户头像块）。
import { useVirtualizer } from '@tanstack/react-virtual';
import { ArchiveRestore, ChevronRight, Pencil, Plus, RotateCcw, Trash2 } from 'lucide-react';
import { useLayoutEffect, useMemo, useRef, useState } from 'react';

import { sessionKindBadge, sessionKindLabel } from '../layout/model';
import type { CallerSummary, Session } from '../protocol';
import { ancestors, sessionTree } from './sessionTree';
import {
  aggregateSessionVisualStates,
  emptySessionReadState,
  statusDescription,
  type SessionReadState,
} from './sidebarStatus';

/** 行高：text-sm(20) + py-2(8×2) = 36。 */
const ROW_HEIGHT = typeof window !== 'undefined' && window.matchMedia?.('(pointer: coarse)')?.matches ? 48 : 36;

type SessionBranch = ReturnType<typeof sessionTree>['roots'][number];
type ListRow =
  | { kind: 'session'; key: string; node: SessionBranch; depth: number; last: boolean }
  | { kind: 'archived-toggle'; key: string; parentId: string; children: Session[]; depth: number }
  | { kind: 'archived-child'; key: string; parentId: string; session: Session; depth: number };

/**
 * 扁平虚拟行：在 `sessionTree` 的行序之上，为已展开的活跃父群在其子列表末尾追加
 * 「已归档子群 (N)」折叠触发行（默认折叠）；展开后紧随插入只读已归档子群行。
 * 归档行不进入 `sessionTree` / `visualStates`，因此不污染活跃列表与未读红点。
 */
function listRows(
  roots: SessionBranch[],
  collapsed: ReadonlySet<string>,
  archivedByParent: ReadonlyMap<string, Session[]>,
  expandedArchived: ReadonlySet<string>,
): ListRow[] {
  const rows: ListRow[] = [];
  const visit = (branch: SessionBranch, depth: number, last: boolean) => {
    rows.push({ kind: 'session', key: branch.session.id, node: branch, depth, last });
    if (collapsed.has(branch.session.id)) return;
    branch.children.forEach((child, index) =>
      visit(child, depth + 1, index === branch.children.length - 1));
    const archived = archivedByParent.get(branch.session.id);
    if (!archived?.length) return;
    const expanded = expandedArchived.has(branch.session.id);
    rows.push({
      kind: 'archived-toggle',
      key: `archived-toggle:${branch.session.id}`,
      parentId: branch.session.id,
      children: archived,
      depth: depth + 1,
    });
    if (!expanded) return;
    archived.forEach((session) => rows.push({
      kind: 'archived-child',
      key: `archived:${session.id}`,
      parentId: branch.session.id,
      session,
      depth: depth + 2,
    }));
  };
  roots.forEach((root, index) => visit(root, 0, index === roots.length - 1));
  return rows;
}

export interface SessionListProps {
  sessions: Session[];
  currentSessionId: string | null;
  onSelect: (sessionId: string) => void;
  /** 打开建群草稿。 */
  onCreate: () => void;
  /** 重命名（核心 `session.rename`）；页面负责继续拼 `session.title`。 */
  onRename: (sessionId: string, title: string) => void;
  /** 删除（核心 `session.delete` / 群聊 `group.delete`）；确认浮层由本组件负责。 */
  onDelete: (session: Session) => void;
  /** 断线 / 忙碌时禁用写操作。 */
  disabled?: boolean;
  /** 侧栏已读水位与已确认告警状态（可选，缺省时按空状态计算）。 */
  readState?: SessionReadState;
  /** 当前文档是否可见（后台标签页时当前群收到新消息暂不消退）。 */
  documentVisible?: boolean;
  /**
   * 已归档群总数（change `add-isolated-caller-group-lifecycle` D6）：`0`/缺省时
   * 侧栏不渲染任何归档占位，零空闲噪声。
   */
  archivedCount?: number;
  /** 已归档群列表（展开时按需由 App 加载）。 */
  archivedSessions?: Session[];
  /** 展开已归档区时按需拉取（已加载过则由 App 直接给出数据）。 */
  onLoadArchived?: () => void;
  /** 把已归档群恢复到主列表（核心 `group.restore`）。 */
  onRestoreArchived?: (sessionId: string) => void;
  /** 已归档列表正在加载。 */
  archivedLoading?: boolean;
  /** 已登记的外部 Agent 调用者（仅桌面端传入，供一键直聊与在线点展示）。 */
  externalCallers?: CallerSummary[];
  /** 一键打开/复用该外部调用者的 1 对 1 直聊房。 */
  onOpenDirectCaller?: (callerId: string) => void;
}

export function SessionList({
  sessions,
  currentSessionId,
  onSelect,
  onCreate,
  onRename,
  onDelete,
  disabled = false,
  readState,
  documentVisible = true,
  archivedCount = 0,
  archivedSessions = [],
  onLoadArchived,
  onRestoreArchived,
  archivedLoading = false,
  externalCallers = [],
  onOpenDirectCaller,
}: SessionListProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [menu, setMenu] = useState<string | null>(null);
  const [archivedOpen, setArchivedOpen] = useState(false);
  const allGroups = sessions.every(item => item.kind === 'group');
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState('');

  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set());
  const [expandedArchived, setExpandedArchived] = useState<Set<string>>(() => new Set());
  const tree = useMemo(() => sessionTree(sessions), [sessions]);
  const activeGroupIds = useMemo(
    () => new Set(sessions.filter((item) => item.kind === 'group').map((item) => item.id)),
    [sessions],
  );
  // 已归档子群按 `parentGroupId` 归到活跃父群；父群不在活跃列表的归档群留在底部折叠区。
  const archivedByParent = useMemo(() => {
    const grouped = new Map<string, Session[]>();
    for (const item of archivedSessions) {
      const parentId = item.parentGroupId ?? null;
      if (!parentId || !activeGroupIds.has(parentId)) continue;
      const existing = grouped.get(parentId);
      if (existing) existing.push(item);
      else grouped.set(parentId, [item]);
    }
    return grouped;
  }, [archivedSessions, activeGroupIds]);
  const independentArchived = useMemo(
    () => archivedSessions.filter((item) => {
      const parentId = item.parentGroupId ?? null;
      return !parentId || !activeGroupIds.has(parentId);
    }),
    [archivedSessions, activeGroupIds],
  );
  // 归档列表未加载前（archivedSessions 为空）保留归档总数占位，与既有底部折叠区一致。
  const archivedLoaded = archivedSessions.length > 0;
  const bottomArchived = archivedLoaded ? independentArchived : archivedSessions;
  const bottomArchivedCount = archivedLoaded ? independentArchived.length : archivedCount;
  const showArchived = bottomArchivedCount > 0;
  const rows = useMemo(
    () => listRows(tree.roots, collapsed, archivedByParent, expandedArchived),
    [tree, collapsed, archivedByParent, expandedArchived],
  );
  const effectiveReadState = readState ?? emptySessionReadState();
  const visualStates = useMemo(
    () =>
      aggregateSessionVisualStates(
        tree.nodes,
        collapsed,
        effectiveReadState,
        currentSessionId,
        documentVisible,
      ),
    [tree, collapsed, effectiveReadState, currentSessionId, documentVisible],
  );
  const selectedParents = useMemo(() => ancestors(tree, currentSessionId), [tree, currentSessionId]);
  const lastPath = useRef<string | null>(null);
  const lastArchivedChild = useRef<string | null>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getItemKey: index => rows[index].key,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 6,
  });
  const visible = virtualizer.getVirtualItems();
  useLayoutEffect(() => {
    if (menu && !visible.some(item => {
      const row = rows[item.index];
      return row?.kind === 'session' && row.node.session.id === menu;
    })) setMenu(null);
  },[visible,rows,menu]);

  // A navigation or reparent reveals the selection. A refresh must not undo
  // the user's choice to close the branch containing the current chat.
  useLayoutEffect(() => {
    if (!currentSessionId || !tree.nodes.has(currentSessionId)) {
      lastPath.current = null;
      return;
    }
    const path = JSON.stringify([currentSessionId, ...selectedParents]);
    if (lastPath.current === path) return;
    if (selectedParents.some(id => collapsed.has(id))) {
      setCollapsed(new Set([...collapsed].filter(id => !selectedParents.includes(id))));
      return;
    }
    lastPath.current = path;
    const index = rows.findIndex(row => row.kind === 'session' && row.node.session.id === currentSessionId);
    if (index >= 0 && scrollRef.current?.clientHeight) virtualizer.scrollToIndex(index, { align: 'auto' });
  }, [collapsed, currentSessionId, rows, selectedParents, tree, virtualizer]);

  function toggle(id: string) {
    setCollapsed(previous => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function toggleArchivedParent(id: string) {
    setExpandedArchived(previous => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  // 选中的群已在底部归档区（包括 `workspace.show` 跳转过来）时自动展开并高亮该项。
  const currentArchived = currentSessionId !== null && independentArchived.some((item) => item.id === currentSessionId);
  // 选中的是挂在活跃父群下的已归档子群：展开父群与该父群的「已归档子群」折叠行。
  const currentArchivedChild = useMemo(
    () => currentSessionId === null ? null : archivedSessions.find(
      (item) => item.id === currentSessionId && !!item.parentGroupId && activeGroupIds.has(item.parentGroupId),
    ) ?? null,
    [currentSessionId, archivedSessions, activeGroupIds],
  );
  useLayoutEffect(() => {
    if (!currentArchived || archivedOpen) return;
    setArchivedOpen(true);
    onLoadArchived?.();
  }, [archivedOpen, currentArchived, onLoadArchived]);
  useLayoutEffect(() => {
    const child = currentArchivedChild;
    if (!child || !child.parentGroupId) {
      lastArchivedChild.current = null;
      return;
    }
    if (lastArchivedChild.current === child.id) return;
    lastArchivedChild.current = child.id;
    const parentId = child.parentGroupId;
    setCollapsed((previous) => {
      if (!previous.has(parentId)) return previous;
      const next = new Set(previous);
      next.delete(parentId);
      return next;
    });
    setExpandedArchived((previous) => {
      if (previous.has(parentId)) return previous;
      const next = new Set(previous);
      next.add(parentId);
      return next;
    });
  }, [currentArchivedChild]);

  const pendingDelete = sessions.find((session) => session.id === pendingDeleteId) ?? null;

  const beginRename = (session: Session) => {
    if (disabled) return;
    setPendingDeleteId(null);
    setEditingId(session.id);
    setDraftTitle(session.title);
  };

  const cancelRename = () => {
    setEditingId(null);
    setDraftTitle('');
  };

  const commitRename = () => {
    const title = draftTitle.trim();
    const sessionId = editingId;
    if (disabled || !sessionId || title.length === 0) return;
    cancelRename();
    onRename(sessionId, title);
  };

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between px-3 py-2">
        <h2 className="text-xs font-semibold uppercase tracking-wide text-muted">会话</h2>
        <div className="flex items-center gap-1">
        <button
          type="button"
          data-testid="session-create"
          title="新建会话"
          aria-label="新建会话"
          disabled={disabled}
          onClick={() => {
            setPendingDeleteId(null);
            setEditingId(null);
            onCreate();
          }}
          className="flex h-11 w-11 items-center justify-center rounded-card text-muted hover:bg-surface-2 hover:text-fg disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Plus size={16} aria-hidden="true" />
        </button>
        </div>
      </div>

      <div ref={scrollRef} data-testid="session-list" onScroll={() => setMenu(null)} className="min-h-0 flex-1 overflow-y-auto px-2 py-1">
        {sessions.length === 0 ? (
          <p className="px-2 text-sm text-muted">没有会话：点上面的 + 新建一个。</p>
        ) : (
          <div style={{ height: virtualizer.getTotalSize(), position: 'relative', width: '100%' }}>
            {visible.map((virtualItem) => {
              const row = rows[virtualItem.index];
              if (!row) return null;
              const rowStyle = (paddingLeft: number) => ({
                paddingLeft,
                position: 'absolute' as const,
                top: 0,
                left: 0,
                width: '100%',
                height: ROW_HEIGHT,
                transform: `translateY(${virtualItem.start}px)`,
              });
              if (row.kind === 'archived-toggle') {
                const expanded = expandedArchived.has(row.parentId);
                const indent = Math.min(row.depth, 4) * 16;
                return (
                  <div
                    key={row.key}
                    data-depth={row.depth}
                    data-parent-id={row.parentId}
                    style={rowStyle(indent)}
                    className="session-branch flex items-center rounded-card hover:bg-surface-2"
                  >
                    <button
                      type="button"
                      data-testid="archived-children-toggle"
                      data-parent-id={row.parentId}
                      aria-expanded={expanded}
                      aria-label={`${expanded ? '折叠' : '展开'} 已归档子群 (${row.children.length})`}
                      title={`${expanded ? '折叠' : '展开'}已归档子群（${row.children.length}）`}
                      onClick={() => toggleArchivedParent(row.parentId)}
                      className="flex h-full min-w-0 flex-1 items-center gap-1 rounded-card px-2 text-left text-xs text-muted hover:bg-surface-2 hover:text-fg"
                    >
                      <ChevronRight size={14} aria-hidden="true" className={expanded ? 'rotate-90' : ''} />
                      <span className="min-w-0 flex-1 truncate">{`已归档子群 (${row.children.length})`}</span>
                      <ArchiveRestore size={14} aria-hidden="true" />
                    </button>
                  </div>
                );
              }
              if (row.kind === 'archived-child') {
                const archived = row.session;
                const selected = archived.id === currentSessionId;
                const indent = Math.min(row.depth, 4) * 16;
                return (
                  <div
                    key={row.key}
                    data-depth={row.depth}
                    data-parent-id={row.parentId}
                    style={rowStyle(indent)}
                    className={'session-branch flex items-center rounded-card ' +
                      (selected ? 'bg-surface-2' : 'hover:bg-surface-2')}
                  >
                    <button
                      type="button"
                      data-testid="archived-child-row"
                      data-session-id={archived.id}
                      aria-current={selected ? 'true' : undefined}
                      title={`${archived.title}（已归档）`}
                      onClick={() => onSelect(archived.id)}
                      className={
                        selected
                          ? 'h-full min-w-0 flex-1 truncate px-2 text-left text-sm font-medium text-fg'
                          : 'h-full min-w-0 flex-1 truncate px-2 text-left text-sm text-muted hover:text-fg'
                      }
                    >
                      <span className="flex min-w-0 items-center gap-1">
                        <span data-testid="archived-badge" className="shrink-0 text-xs text-muted">已归档</span>
                        <span data-testid="session-title" className="min-w-0 flex-1 truncate">{archived.title}</span>
                      </span>
                    </button>
                    {onRestoreArchived && (
                      <button
                        type="button"
                        data-testid="archived-restore"
                        title="恢复到列表"
                        aria-label={'恢复 ' + archived.title}
                        disabled={disabled}
                        onClick={() => onRestoreArchived(archived.id)}
                        className="flex h-8 w-7 shrink-0 items-center justify-center rounded-card text-muted hover:text-accent disabled:opacity-30"
                      >
                        <RotateCcw size={13} aria-hidden="true" />
                      </button>
                    )}
                  </div>
                );
              }
              const { node, depth, last } = row;
              const { session, children, parent } = node;
              const expanded = !collapsed.has(session.id);
              const indent = Math.min(depth, 4) * 16;
              const containsSelection = !expanded && selectedParents.includes(session.id);
              const selected = session.id === currentSessionId;
              const editing = session.id === editingId;
              const badge = allGroups ? null : sessionKindBadge(session);
              const isolation = session.workspaceIsolation?.mode === 'git_worktree' ? session.workspaceIsolation : null;
              const worktreeLabel = isolation ? (isolation.state === 'reclaimed' ? '已回收' : '隔离') : null;
              const worktreeTitle = isolation
                ? isolation.state === 'reclaimed'
                  ? '工作区已回收'
                  : isolation.branch ? `隔离分支 ${isolation.branch}` : '隔离工作区'
                : '';
              const agg = visualStates.get(session.id) ?? { state: 'idle' as const, fromDescendant: false, runningCount: 0 };
              const statusText = statusDescription(agg);
              const isHighlighted = selected || agg.state === 'unread' || agg.state === 'attention';
              return (
                <div
                  key={session.id}
                  data-depth={depth}
                  style={{
                    paddingLeft: editing ? 0 : indent,
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    height: ROW_HEIGHT,
                    transform: `translateY(${virtualItem.start}px)`,
                  }}
                  className={'session-branch flex items-center rounded-card ' +
                    (selected ? 'bg-surface-2' : 'hover:bg-surface-2')}
                >
                  {!editing && parent && (
                    <span aria-hidden="true" style={{ left: indent - 4 }}
                      className={'pointer-events-none absolute top-0 w-2 border-l border-line ' +
                        (last ? 'h-1/2 rounded-bl border-b' : 'h-full')}>
                      {!last && <span className="absolute top-1/2 w-2 border-t border-line" />}
                    </span>
                  )}
                  {editing ? (
                    <>
                      <input
                        data-testid="session-rename-input"
                        aria-label="会话名称"
                        autoFocus
                        value={draftTitle}
                        onChange={(event) => setDraftTitle(event.target.value)}
                        onKeyDown={(event) => {
                          if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
                          if (event.key === 'Enter') {
                            event.preventDefault();
                            commitRename();
                          } else if (event.key === 'Escape') {
                            event.preventDefault();
                            cancelRename();
                          }
                        }}
                        className="h-8 min-w-0 flex-1 rounded-card border border-accent bg-surface px-2 text-sm text-fg outline-none"
                      />
                      <button
                        type="button"
                        data-testid="session-rename-save"
                        disabled={disabled || draftTitle.trim().length === 0}
                        onClick={commitRename}
                        className="shrink-0 rounded-card px-2 py-2 text-xs text-accent hover:bg-surface-2 disabled:opacity-40"
                      >
                        保存
                      </button>
                      <button
                        type="button"
                        data-testid="session-rename-cancel"
                        onClick={cancelRename}
                        className="shrink-0 rounded-card px-2 py-2 text-xs text-muted hover:bg-surface-2 hover:text-fg"
                      >
                        取消
                      </button>
                    </>
                  ) : (
                    <>
                      {children.length > 0 ? (
                        <button type="button" aria-expanded={expanded}
                          aria-label={(expanded ? '折叠 ' : '展开 ') + session.title}
                          title={(expanded ? '折叠' : '展开') + '子群（' + children.length + '）'}
                          onClick={() => toggle(session.id)}
                          className={'flex h-full w-6 shrink-0 items-center justify-center rounded-card hover:text-fg ' +
                            (containsSelection ? 'text-accent' : 'text-muted')}>
                          <ChevronRight size={15} aria-hidden="true" className={expanded ? 'rotate-90' : ''} />
                        </button>
                      ) : <span aria-hidden="true" className="w-6 shrink-0" />}
                      <button
                        type="button"
                        data-testid="session-row"
                        aria-description={parent ? '上级群 ' + parent.session.title + '，第 ' + (depth + 1) + ' 层' : undefined}
                        data-kind={session.kind}
                        data-session-id={session.id}
                        aria-current={selected ? 'true' : undefined}
                        title={(parent ? parent.session.title + ' / ' : '') + `${session.title}（${sessionKindLabel(session)} · ${session.agentType}${statusText ? ` · ${statusText}` : ''}${worktreeTitle ? ` · ${worktreeTitle}` : ''}）`}
                        onClick={() => onSelect(session.id)}
                        className={
                          isHighlighted
                            ? 'h-full min-w-0 flex-1 truncate text-left text-sm font-medium text-fg'
                            : 'h-full min-w-0 flex-1 truncate text-left text-sm text-muted hover:text-fg'
                        }
                      >
                        <span className="flex min-w-0 items-center gap-1">
                          {badge !== null && (
                            <span
                              data-testid="session-kind-badge"
                              className="shrink-0 text-xs text-accent"
                            >
                              {badge}
                            </span>
                          )}
                          {session.directExternal && session.directParticipant && (
                            <span
                              data-testid={`session-direct-presence-${session.id}`}
                              data-online={session.directParticipant.online ? 'true' : 'false'}
                              title={session.directParticipant.online ? '在线' : '离线'}
                              aria-label={session.directParticipant.online ? '在线' : '离线'}
                              className={`inline-block h-2 w-2 shrink-0 rounded-full ${session.directParticipant.online ? 'bg-ok' : 'bg-muted'}`}
                            />
                          )}
                          <span
                            data-testid="session-title"
                            className="min-w-0 flex-1 truncate"
                          >
                            {session.title}
                          </span>
                          {worktreeLabel && isolation && (
                            <span
                              data-testid="session-worktree-badge"
                              data-state={isolation.state}
                              className={'shrink-0 text-xs ' + (isolation.state === 'reclaimed' ? 'text-muted' : 'text-accent')}
                            >
                              {worktreeLabel}
                            </span>
                          )}
                          {agg.state !== 'idle' && (
                            <span
                              data-testid="session-status-indicator"
                              data-status={agg.state}
                              data-from-descendant={agg.fromDescendant ? 'true' : undefined}
                              aria-label={statusText ?? undefined}
                              title={statusText ?? undefined}
                              className="ml-1 flex shrink-0 items-center gap-1"
                            >
                              {agg.state === 'working' && (
                                <span
                                  data-testid="session-working-badge"
                                  className="inline-flex items-center gap-1 rounded-full border border-accent/40 bg-accent/15 px-1 py-0 text-xs leading-none font-medium text-accent"
                                >
                                  <span
                                    className="status-spinner-running inline-block h-2.5 w-2.5 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent"
                                    aria-hidden="true"
                                  />
                                  <span aria-hidden="true">
                                    {agg.runningCount > 1 ? `${agg.runningCount} 运行中` : '运行中'}
                                  </span>
                                </span>
                              )}
                              {agg.state === 'attention' && (
                                <span
                                  className="inline-block h-2 w-2 rounded-full bg-danger"
                                  aria-hidden="true"
                                />
                              )}
                              {agg.state === 'unread' && (
                                <span
                                  className="inline-block h-2 w-2 rounded-full bg-accent"
                                  aria-hidden="true"
                                />
                              )}
                            </span>
                          )}
                        </span>
                      </button>
                      <button type="button" aria-label={'更多操作 ' + session.title} aria-expanded={menu === session.id}
                        className="session-more min-h-11 min-w-11 text-muted" onClick={() => setMenu(menu === session.id ? null : session.id)}>•••</button>
                      <button
                        type="button"
                        data-testid="session-rename"
                        title="重命名"
                        aria-label={`重命名 ${session.title}`}
                        disabled={disabled}
                        onClick={() => beginRename(session)}
                        className="session-action flex h-8 w-7 shrink-0 items-center justify-center rounded-card text-muted hover:text-fg disabled:opacity-30"
                      >
                        <Pencil size={14} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        data-testid="session-delete"
                        title="删除"
                        aria-label={`删除 ${session.title}`}
                        disabled={disabled}
                        onClick={() => {
                          setEditingId(null);
                          setPendingDeleteId(session.id);
                        }}
                        className="session-action flex h-8 w-7 shrink-0 items-center justify-center rounded-card text-muted hover:text-danger disabled:opacity-30"
                      >
                        <Trash2 size={14} aria-hidden="true" />
                      </button>
                    </>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {onOpenDirectCaller && externalCallers.filter((caller) => !caller.revokedAt).length > 0 && (
        <div className="shrink-0 border-t border-line px-2 py-1" data-testid="direct-callers-section">
          <div className="px-2 pb-1 text-xs font-semibold uppercase tracking-wide text-muted">外部 Agent 直聊</div>
          <div className="max-h-36 space-y-1 overflow-y-auto">
            {externalCallers
              .filter((caller) => !caller.revokedAt)
              .map((caller) => (
                <button
                  key={caller.callerId}
                  type="button"
                  data-testid={`open-direct-caller-${caller.callerId}`}
                  data-online={caller.online ? 'true' : 'false'}
                  disabled={disabled}
                  onClick={() => onOpenDirectCaller(caller.callerId)}
                  title={`与 ${caller.name} 1 对 1 直聊（${caller.online ? '在线' : '离线'}）`}
                  className="flex w-full items-center gap-2 rounded-card px-2 py-1 text-left text-xs text-muted hover:bg-surface-2 hover:text-fg disabled:opacity-40"
                >
                  <span
                    aria-hidden="true"
                    className={`inline-block h-2 w-2 shrink-0 rounded-full ${caller.online ? 'bg-ok' : 'bg-muted'}`}
                  />
                  <span className="min-w-0 flex-1 truncate text-fg">{caller.name}</span>
                  <span className="shrink-0 text-muted">{caller.online ? '在线' : '离线'}</span>
                </button>
              ))}
          </div>
        </div>
      )}

      {/* 已归档（N）：放在虚拟滚动容器 `scrollRef` 的**外部下方**（change
          `add-isolated-caller-group-lifecycle` D6）——绝不混入 `useVirtualizer` 的行数组，
          主列表 36/48px 行高、`sessionTree` 与状态上卷不受影响。`archivedCount === 0` 时零渲染。
          挂在活跃父群下的已归档子群已在父群行内展示，底部只列其余独立已归档群。 */}
      {showArchived && (
        <div className="shrink-0 border-t border-line px-2 py-1" data-testid="archived-section">
          <button
            type="button"
            data-testid="archived-toggle"
            aria-expanded={archivedOpen}
            onClick={() => {
              const next = !archivedOpen;
              setArchivedOpen(next);
              if (next) onLoadArchived?.();
            }}
            className="flex w-full items-center gap-1 rounded-card px-2 py-2 text-left text-xs text-muted hover:bg-surface-2 hover:text-fg"
          >
            <ChevronRight size={14} aria-hidden="true" className={archivedOpen ? 'rotate-90' : ''} />
            <span className="min-w-0 flex-1 truncate">已归档（{bottomArchivedCount}）</span>
            <ArchiveRestore size={14} aria-hidden="true" />
          </button>
          {archivedOpen && (
            <div className="max-h-64 overflow-y-auto" data-testid="archived-list">
              {archivedLoading && bottomArchived.length === 0 && (
                <p className="px-2 py-1 text-xs text-muted">正在加载已归档群…</p>
              )}
              {!archivedLoading && bottomArchived.length === 0 && (
                <p className="px-2 py-1 text-xs text-muted">没有可回看的已归档群。</p>
              )}
              {bottomArchived.map((session) => {
                const selected = session.id === currentSessionId;
                return (
                  <div
                    key={session.id}
                    className={'flex items-center rounded-card ' + (selected ? 'bg-surface-2' : 'hover:bg-surface-2')}
                  >
                    <button
                      type="button"
                      data-testid="archived-row"
                      data-session-id={session.id}
                      aria-current={selected ? 'true' : undefined}
                      onClick={() => onSelect(session.id)}
                      className={
                        selected
                          ? 'min-h-8 min-w-0 flex-1 truncate px-2 py-1 text-left text-sm font-medium text-fg'
                          : 'min-h-8 min-w-0 flex-1 truncate px-2 py-1 text-left text-sm text-muted hover:text-fg'
                      }
                    >
                      {session.title}
                    </button>
                    {onRestoreArchived && (
                      <button
                        type="button"
                        data-testid="archived-restore"
                        title="恢复到列表"
                        aria-label={'恢复 ' + session.title}
                        disabled={disabled}
                        onClick={() => onRestoreArchived(session.id)}
                        className="flex h-8 w-7 shrink-0 items-center justify-center rounded-card text-muted hover:text-accent disabled:opacity-30"
                      >
                        <RotateCcw size={13} aria-hidden="true" />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {menu && sessions.filter(s => s.id === menu).map(item => (
        <div key={item.id} role="dialog" aria-label={item.title + ' 更多操作'} className="absolute inset-x-2 bottom-2 z-20 rounded-panel border border-line bg-surface p-3 shadow-e2"
          onKeyDown={e => { if (e.key === 'Escape') setMenu(null); }}>
          <p className="truncate text-sm">{item.title}</p>
          <div className="flex justify-between gap-2">
            <button type="button" className="min-h-11" onClick={() => { setMenu(null); beginRename(item); }}>重命名</button>
            <button type="button" className="min-h-11 text-danger" onClick={() => { setMenu(null);setPendingDeleteId(item.id); }}>删除</button>
            <button type="button" className="min-h-11" onClick={() => setMenu(null)}>取消</button>
          </div>
        </div>
      ))}
      {pendingDelete && (
        <div
          data-testid="delete-confirm"
          className="absolute inset-x-2 top-8 z-10 rounded-card border border-danger/40 bg-surface p-3 text-xs text-fg shadow-e2"
        >
          <p className="mb-2">
            {pendingDelete.kind === 'group'
              ? `删除群聊「${pendingDelete.title}」？该群的成员、消息与摘要都会删除。`
              : `删除会话「${pendingDelete.title}」？该会话的运行实例与数据库记录都会被删除。`}
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              data-testid="delete-cancel"
              onClick={() => setPendingDeleteId(null)}
              className="rounded-card border border-line px-2 py-1 text-muted hover:text-fg"
            >
              取消
            </button>
            <button
              type="button"
              data-testid="delete-confirm-button"
              onClick={() => {
                const target = pendingDelete;
                setPendingDeleteId(null);
                onDelete(target);
              }}
              className="rounded-card bg-danger px-2 py-1 font-semibold text-bg"
            >
              删除
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
