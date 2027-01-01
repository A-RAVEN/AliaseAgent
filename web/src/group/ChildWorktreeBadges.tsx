// 统筹群顶栏子群条的只读 Worktree 状态徽标（change `add-coordinator-worktree-status-badges`）。
//
// 只消费 `workspaceIsolation` 与既有只读 RPC `group.workspace.status` 的脱敏字段；
// 永不渲染 `sourceRoot` / `workspacePath`，也不渲染任何写操作（合并 / 回收 / 强删）按钮。
import { useCallback, useEffect, useRef, useState } from 'react';
import type {
  CoreClient,
  GroupWorkspaceIsolation,
  GroupWorkspaceStatus,
  Session,
} from '../protocol';

/** 单次刷新的最大并发只读 RPC 数（避免给磁盘 IO 施压）。 */
const MAX_CONCURRENT_STATUS_QUERIES = 4;

export type WorktreeTone = 'muted' | 'warn' | 'accent' | 'ok';

export interface WorktreeSummary {
  tone: WorktreeTone;
  text: string;
}

const toneClass: Record<WorktreeTone, string> = {
  muted: 'text-muted',
  warn: 'text-warn',
  accent: 'text-accent',
  ok: 'text-ok',
};

/** 仅 `git_worktree` 模式属于本文的隔离 Worktree，其余（含普通群）一律不展示徽标。 */
export function isWorktreeIsolation(
  isolation?: GroupWorkspaceIsolation | null,
): isolation is GroupWorkspaceIsolation {
  return isolation?.mode === 'git_worktree';
}

/** 去掉 `aliasagent/` 前缀展示紧凑分支名；完整分支名保留在 `title` 中。 */
export function formatBranchShort(branch?: string | null): string | null {
  const value = branch?.trim();
  if (!value) return null;
  if (value.startsWith('aliasagent/')) {
    const short = value.slice('aliasagent/'.length);
    return short || value;
  }
  return value;
}

/**
 * 纯只读摘要：`reclaimed` 首帧直接给出「已回收」；活跃空间首帧回退分支短名，
 * 拿到 `group.workspace.status` 后展示领先 / 落后 / 未提交 / 干净 / 目录缺失。
 */
export function summarizeWorktreeStatus(
  isolation: Pick<GroupWorkspaceIsolation, 'state' | 'branch'>,
  liveStatus?: GroupWorkspaceStatus | null,
): WorktreeSummary {
  if (isolation.state === 'reclaimed') return { tone: 'muted', text: '已回收' };
  const branchShort = formatBranchShort(isolation.branch);
  if (!liveStatus) return { tone: 'muted', text: branchShort ?? '隔离' };
  if (liveStatus.exists === false) return { tone: 'warn', text: '目录缺失' };
  if (liveStatus.dirty) {
    let text = `未提交 ${liveStatus.dirtyCount}`;
    if (liveStatus.ahead > 0) text += ` · +${liveStatus.ahead}`;
    return { tone: 'warn', text };
  }
  if (liveStatus.ahead > 0) {
    let text = `+${liveStatus.ahead}`;
    if (liveStatus.behind > 0) text += ` · 落后 ${liveStatus.behind}`;
    return { tone: 'accent', text };
  }
  let text = '干净';
  if (liveStatus.behind > 0) text += ` · 落后 ${liveStatus.behind}`;
  return { tone: 'ok', text };
}

export interface ChildWorktreeStatuses {
  /** 仅包含本次父群下成功返回的活跃隔离子群只读状态；失败的子群缺席（界面静默回退分支短名）。 */
  statuses: Record<string, GroupWorkspaceStatus>;
  refreshing: boolean;
  /** 手动重拉（也会丢弃上一轮尚未返回的过期响应）。 */
  refresh: () => void;
}

interface StatusEntry {
  groupId: string;
  status: GroupWorkspaceStatus;
}

/**
 * 仅针对活跃 `git_worktree` 子群发起有界、取消安全的只读状态查询：
 * - 单次最多并发 4 个 `group.workspace.status`；
 * - 切换父群 / 卸载 / 再次刷新时丢弃过期响应；
 * - 单个子群失败静默降级（不进入 statuses），不触发全局错误。
 */
export function useChildWorktreeStatuses(
  groupId: string,
  children: Session[],
  client: Pick<CoreClient, 'request'>,
): ChildWorktreeStatuses {
  const activeKey = JSON.stringify(
    children
      .filter(child =>
        isWorktreeIsolation(child.workspaceIsolation) &&
        child.workspaceIsolation.state === 'active',
      )
      .map(child => child.id),
  );
  const [tick, setTick] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const [entries, setEntries] = useState<Record<string, StatusEntry>>({});
  const generation = useRef(0);
  const clientRef = useRef(client);
  clientRef.current = client;

  const refresh = useCallback(() => setTick(value => value + 1), []);

  useEffect(() => {
    const current = ++generation.current;
    const activeIds = JSON.parse(activeKey) as string[];
    const activeSet = new Set(activeIds);
    // 切换父群、子群转为已回收或离开当前活跃集时，丢弃不再适用的旧状态。
    setEntries(previous => {
      const kept: Record<string, StatusEntry> = {};
      let changed = false;
      for (const [childId, entry] of Object.entries(previous)) {
        if (entry.groupId === groupId && activeSet.has(childId)) kept[childId] = entry;
        else changed = true;
      }
      return changed ? kept : previous;
    });
    if (activeIds.length === 0) {
      setRefreshing(false);
      return;
    }
    setRefreshing(true);
    const queue = [...activeIds];
    let index = 0;
    const worker = async () => {
      while (index < queue.length) {
        if (generation.current !== current) return;
        const childId = queue[index++];
        try {
          const status = await clientRef.current.request<GroupWorkspaceStatus>(
            'group.workspace.status',
            { groupId: childId },
          );
          if (generation.current !== current) return;
          setEntries(previous => ({ ...previous, [childId]: { groupId, status } }));
        } catch {
          if (generation.current !== current) return;
          setEntries(previous => {
            if (previous[childId]?.groupId !== groupId) return previous;
            const next = { ...previous };
            delete next[childId];
            return next;
          });
        }
      }
    };
    void Promise.all(
      Array.from(
        { length: Math.min(MAX_CONCURRENT_STATUS_QUERIES, queue.length) },
        () => worker(),
      ),
    ).then(() => {
      if (generation.current === current && index >= queue.length) setRefreshing(false);
    });
    return () => {
      if (generation.current === current) generation.current += 1;
    };
  }, [groupId, activeKey, tick]);

  const statuses: Record<string, GroupWorkspaceStatus> = {};
  for (const [childId, entry] of Object.entries(entries)) {
    if (entry.groupId === groupId) statuses[childId] = entry.status;
  }
  return { statuses, refreshing, refresh };
}

export interface ChildWorktreeBadgeProps {
  isolation: GroupWorkspaceIsolation;
  status?: GroupWorkspaceStatus | null;
  groupId?: string;
}

/** 紧凑只读状态胶囊：仅用分支 / 状态脱敏字段，绝不拼接本机路径。 */
export function ChildWorktreeBadge({ isolation, status, groupId }: ChildWorktreeBadgeProps) {
  const summary = summarizeWorktreeStatus(isolation, status);
  const fullBranch = isolation.branch ?? status?.currentBranch ?? null;
  const branchShort = formatBranchShort(fullBranch);
  const showBranch = !!branchShort && branchShort !== summary.text;
  const text = showBranch ? `${branchShort} · ${summary.text}` : summary.text;
  const title = isolation.state === 'reclaimed'
    ? `隔离工作区已回收${fullBranch ? ` · ${fullBranch}` : ''}`
    : `隔离分支 ${fullBranch ?? '未知'} · ${summary.text}`;
  return (
    <span
      data-testid="child-worktree-badge"
      data-group-id={groupId}
      data-state={isolation.state}
      data-tone={summary.tone}
      title={title}
      className={'inline-flex shrink-0 items-center rounded-card border border-line bg-surface px-2 py-1 text-xs ' + toneClass[summary.tone]}
    >
      {text}
    </span>
  );
}
