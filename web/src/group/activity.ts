import type { GroupTimelineItem } from './model';

export const activityStatusText = {
  executing: '执行中',
  done: '已完成',
  error: '失败',
  unknown: '状态未知',
  cancelled: '已取消',
};

export interface GroupActivity {
  id: string;
  memberId: string;
  runId: string;
  toolName: string;
  afterSeq: number;
  order: number;
  status: keyof typeof activityStatusText;
}

export function readGroupActivity(value: unknown): GroupActivity | null {
  if (!value || typeof value !== 'object') return null;
  const { id, memberId, runId, toolName, afterSeq, order, status } = value as Partial<GroupActivity>;
  if (typeof id !== 'string' || typeof memberId !== 'string' || typeof runId !== 'string'
    || typeof afterSeq !== 'number' || !Number.isSafeInteger(afterSeq)
    || typeof order !== 'number' || !Number.isSafeInteger(order)
    || !status || !Object.hasOwn(activityStatusText, status)) return null;
  return {
    id, memberId, runId, afterSeq, order, status,
    toolName: typeof toolName === 'string' && /^[a-zA-Z_][a-zA-Z0-9_.:-]{0,95}$/.test(toolName)
      ? toolName : '工具调用',
  };
}

export function mergeGroupActivities(
  previous: GroupActivity[],
  incoming: readonly unknown[] = [],
): GroupActivity[] {
  const next = new Map(previous.map((activity) => [activity.id, activity]));
  for (const value of incoming) {
    const activity = readGroupActivity(value);
    if (!activity) continue;
    const existing = next.get(activity.id);
    if (existing && existing.status !== 'executing' && activity.status === 'executing') continue;
    next.set(activity.id, activity);
  }
  return [...next.values()];
}

export interface ActivityRow {
  key: string;
  memberId: string;
  calls: GroupActivity[];
}

export type GroupTimelineRow =
  | { kind: 'message'; key: string; message: GroupTimelineItem }
  | { kind: 'activity'; key: string; activity: ActivityRow };

export function groupTimelineRows(
  timeline: GroupTimelineItem[],
  activities: GroupActivity[],
): GroupTimelineRow[] {
  const rows: GroupTimelineRow[] = [];
  const groups = new Map<string, ActivityRow>();
  const sorted = [...activities].sort((a, b) => a.afterSeq - b.afterSeq || a.order - b.order);
  let messageIndex = 0;
  const addMessage = () => {
    const message = timeline[messageIndex++];
    rows.push({ kind: 'message', key: 'message:' + (message.seq ?? 'legacy-' + messageIndex), message });
    groups.clear();
  };
  for (const call of sorted) {
    while (messageIndex < timeline.length
      && (timeline[messageIndex].seq ?? -Infinity) <= call.afterSeq) addMessage();
    const groupKey = JSON.stringify([call.memberId, call.runId, call.afterSeq]);
    const existing = groups.get(groupKey);
    if (existing) {
      existing.calls.push(call);
      continue;
    }
    const activity = { key: 'activity:' + groupKey, memberId: call.memberId, calls: [call] };
    groups.set(groupKey, activity);
    rows.push({ kind: 'activity', key: activity.key, activity });
  }
  while (messageIndex < timeline.length) addMessage();
  return rows;
}
