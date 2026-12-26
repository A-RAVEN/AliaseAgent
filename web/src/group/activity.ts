import type { WorkEvent } from './WorkEvents';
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
  clientSendId?: string;
  evidenceOrder?: number;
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
    ...(Number.isSafeInteger((value as GroupActivity).evidenceOrder)
      ? { evidenceOrder: (value as GroupActivity).evidenceOrder } : {}),
    ...(typeof (value as GroupActivity).clientSendId === 'string'
      ? { clientSendId: (value as GroupActivity).clientSendId } : {}),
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

export type WorkRecord = WorkEvent & {
  clientSendId?: string | null;
  stepId?: string | null;
  evidenceOrder?: number;
  currentState?: string;
  currentUpdatedAt?: number | null;
  currentRunner?: string | null;
  issue?: 'file_missing';
  summary?: string | null;
  runner?: string | null;
};

// Normal transitions increment updated. Revocation and restart may stop or
// fail a job without changing it. At equal versions those states win.
function newestWork(a: WorkRecord, b: WorkRecord) {
  const state = (e: WorkRecord) => e.currentState ?? e.state;
  if (state(a) === 'deleted') return a;
  if (state(b) === 'deleted') return b;
  const delta = (a.currentUpdatedAt ?? 0) - (b.currentUpdatedAt ?? 0);
  if (delta !== 0) return delta > 0 ? a : b;
  const rank = (e: WorkRecord) => ['failed','done','withdrawn','rejected'].includes(state(e)) ? 2 : state(e) === 'stopping' ? 1 : 0;
  return rank(a) > rank(b) ? a : b;
}

export function mergeWorkEvents(previous: WorkRecord[], incoming: readonly unknown[] = []) {
  const bySeq = new Map(previous.map(event => [event.seq, event]));
  for (const item of incoming) {
    if (!item || typeof item !== 'object') continue;
    const event = item as WorkRecord;
    if (Number.isSafeInteger(event.seq) && typeof event.workId === 'string' &&
        typeof event.action === 'string' && typeof event.state === 'string' &&
        typeof event.title === 'string' && (event.actor === null || typeof event.actor === 'string') &&
        (event.clientSendId == null || typeof event.clientSendId === 'string')) {
      const prior = bySeq.get(event.seq);
      bySeq.set(event.seq, prior ? {
        ...newestWork(prior, event), evidenceOrder: event.evidenceOrder ?? prior.evidenceOrder,
      } : event);
    }
  }
  return [...bySeq.values()].sort((a, b) => a.seq - b.seq);
}

export interface ProcessRow {
  kind: 'process';
  key: string;
  clientSendId?: string;
  position: number;
  calls: GroupActivity[];
  events: WorkRecord[];
  firstFolded?:number;
  reminders?: string[];
  folded?: GroupTimelineItem[];
}

export type GroupTimelineRow =
  | ProcessRow
  | { kind: 'message'; key: string; message: GroupTimelineItem }
  | { kind: 'activity'; key: string; activity: ActivityRow };

export function groupTimelineRows(
  timeline: GroupTimelineItem[],
  activities: GroupActivity[],
  events: WorkRecord[] = [],
  all = false,
): GroupTimelineRow[] {
  const rows: GroupTimelineRow[] = [];
  const groups = new Map<string, ActivityRow>();
  const processes = new Map<string, ProcessRow>();
  const process = (client: string | null | undefined, position: number, fallback?: string) => {
    const key = client ? 'process:' + client : 'work:' + fallback;
    const row: ProcessRow = processes.get(key) ?? {
      kind: 'process', key, clientSendId: client ?? undefined, position, calls: [], events: [],
    };
    row.position = Math.min(position, row.position);
    processes.set(key, row);
    return row;
  };
  for (const event of events) process(event.clientSendId, event.seq, event.workId).events.push(event);
  const legacy: GroupActivity[] = [];
  for (const call of activities) {
    if (call.clientSendId) process(call.clientSendId, call.afterSeq).calls.push(call);
    else legacy.push(call);
  }
  const sorted = legacy.sort((a, b) => a.afterSeq - b.afterSeq || a.order - b.order);
  let messageIndex = 0;
  const addMessage = () => {
    const message = timeline[messageIndex++];
    const p = message.presentation;
    if (message.role === 'assistant' && message.author && message.seq != null && !message.videoIds?.length &&
        !message.attachmentIds?.length && p?.position === 'process' && p.seq === message.seq &&
        p.clientSendId && Number.isSafeInteger(p.order)) {
      const row = process(p.clientSendId, message.seq);
      if (!all) {
        (row.folded ??= []).push(message);
        groups.clear();
        return;
      }
    }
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
  for (const message of timeline) {
    if (message.presentation?.firstFolded && message.seq != null)
      process(message.presentation.clientSendId,message.seq).firstFolded=message.presentation.firstFolded;
    if (message.presentation?.reminders?.length && message.seq != null)
      process(message.presentation.clientSendId,message.seq).reminders=message.presentation.reminders;
    if (message.hasProcess && message.clientSendId && message.seq != null)
      process(message.clientSendId, message.seq);
  }
  if (!processes.size) return rows;
  // A delayed call can start after a different user has sent a new question.
  // Only a receipt, never adjacency, can move it under its own prompt.
  for (const message of timeline) {
    if (message.role !== 'user' || !message.clientSendId || message.seq == null) continue;
    const row = processes.get('process:' + message.clientSendId);
    if (row) row.position = message.seq;
  }
  const position = (row: GroupTimelineRow) => row.kind === 'message' ? row.message.seq ?? -Infinity
    : row.kind === 'activity' ? row.activity.calls[0].afterSeq : row.position;
  return [...rows, ...processes.values()].sort((a, b) => position(a) - position(b));
}

export function currentJobs(events: readonly WorkRecord[]) {
  const latest = new Map<string, WorkRecord>();
  for (const event of events) {
    const prior = latest.get(event.workId);
    if (!prior || prior.seq < event.seq) latest.set(event.workId, event);
  }
  return [...latest.values()].map(event => ({
    ...event, state: event.currentState ?? event.state, runner: event.currentRunner === undefined ? event.runner : event.currentRunner,
  }));
}
