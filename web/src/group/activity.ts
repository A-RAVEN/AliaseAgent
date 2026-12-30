import type { WorkEvent } from './WorkEvents';
import type { GroupTimelineItem } from './model';
import type { RunningStep } from '../protocol';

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

/**
 * 运行中成员步的解析（change `improve-member-retry-visibility-and-skip` 阶段 O2）。
 * 只接受无正文的计数、标识与公有脱敏原因；字段不全的记录直接丢弃（不伪造进度）。
 */
export function readRunningStep(value: unknown): RunningStep | null {
  if (!value || typeof value !== 'object') return null;
  const raw = value as Partial<RunningStep>;
  if (typeof raw.stepId !== 'string' || raw.stepId.length === 0) return null;
  if (typeof raw.memberId !== 'string' || raw.memberId.length === 0) return null;
  if (typeof raw.startedAt !== 'number' || !Number.isFinite(raw.startedAt)) return null;
  const count = (item: unknown) =>
    typeof item === 'number' && Number.isSafeInteger(item) && item >= 0 ? item : 0;
  return {
    groupId: typeof raw.groupId === 'string' ? raw.groupId : undefined,
    clientSendId: typeof raw.clientSendId === 'string' ? raw.clientSendId : null,
    stepId: raw.stepId,
    attemptId: typeof raw.attemptId === 'string' ? raw.attemptId : '',
    memberId: raw.memberId,
    memberName: typeof raw.memberName === 'string' && raw.memberName ? raw.memberName : raw.memberId,
    startedAt: raw.startedAt,
    ...(typeof raw.elapsedMs === 'number' && Number.isFinite(raw.elapsedMs)
      ? { elapsedMs: Math.max(0, raw.elapsedMs) } : {}),
    correctionsUsed: count(raw.correctionsUsed),
    gatewayAttempts: count(raw.gatewayAttempts),
    lastCorrectionReason: typeof raw.lastCorrectionReason === 'string' ? raw.lastCorrectionReason : null,
    canSkip: raw.canSkip === true,
  };
}

/**
 * 同一个 `stepId` 的单调合并（change `improve-member-retry-visibility-and-skip` 审查 发现 2）：
 *   - 重试会用同一个 `stepId` 开新 `attemptId`：新尝试的 `startedAt` 更新，旧尝试的迟到事件
 *     不得把新尝试打回去（旧尝试由调用方在合并前按 `stepId:attemptId` 失效集过滤，
 *     时间戳相同也能分辨先后，见 `App.tsx` 的 `runningRetired`）；
 *   - 同一次尝试内：计数取最大值、`startedAt` 取最小、原因以计数更高的那次观测为准，
 *     旧事件里的非空原因不得覆盖新原因。
 */
function mergeRunningRecord(prior: RunningStep, step: RunningStep): RunningStep {
  if (prior.attemptId !== step.attemptId) {
    return step.startedAt >= prior.startedAt ? step : prior;
  }
  const incomingWins = step.correctionsUsed > prior.correctionsUsed
    || (step.correctionsUsed === prior.correctionsUsed && step.gatewayAttempts > prior.gatewayAttempts);
  const primary = incomingWins ? step : prior;
  const secondary = incomingWins ? prior : step;
  return {
    ...prior,
    ...step,
    startedAt: Math.min(prior.startedAt, step.startedAt),
    correctionsUsed: Math.max(prior.correctionsUsed, step.correctionsUsed),
    gatewayAttempts: Math.max(prior.gatewayAttempts, step.gatewayAttempts),
    lastCorrectionReason: primary.lastCorrectionReason ?? secondary.lastCorrectionReason ?? null,
    canSkip: primary.canSkip,
    clientSendId: step.clientSendId ?? prior.clientSendId ?? null,
    memberName: step.memberName || prior.memberName,
  };
}

/** 按 `stepId` 合并实时进度：乱序/旧尝试事件不会让计数、原因或开始时间倒退。 */
export function mergeRunningSteps(previous: RunningStep[], incoming: readonly unknown[] = []): RunningStep[] {
  const next = new Map(previous.map((step) => [step.stepId, step]));
  for (const value of incoming) {
    const step = readRunningStep(value);
    if (!step) continue;
    const prior = next.get(step.stepId);
    next.set(step.stepId, prior ? mergeRunningRecord(prior, step) : step);
  }
  return [...next.values()];
}

/**
 * 请求期间确有进展的步（fresh）不因快照缺项而结束。混合快照只提供增量。
 * 同尝试取单调合并结果，跨尝试按开始时间比较，时间相同且本地有进展时保留本地。
 */
export function reconcileRunningSteps(
  snapshot: readonly unknown[] | undefined,
  local: readonly RunningStep[],
  fresh: ReadonlySet<string>,
  partial = false,
): RunningStep[] {
  const protectedSteps = new Map(local.filter(step => fresh.has(step.stepId)).map(step => [step.stepId, step]));
  const incoming = (snapshot ?? []).map(readRunningStep).filter((step): step is RunningStep => {
    if (!step) return false;
    const current = protectedSteps.get(step.stepId);
    return !current || step.attemptId === current.attemptId || step.startedAt > current.startedAt;
  });
  const merged = mergeRunningSteps([...local], incoming);
  if (partial) return merged;
  const inSnapshot = new Set(incoming.map((step) => step.stepId));
  return merged.filter((step) => fresh.has(step.stepId) || inSnapshot.has(step.stepId));
}

/** 某个 `clientSendId` 的全部活跃成员步（同一发送可能并行多名成员）。 */
export function runningStepsOfSend(steps: readonly RunningStep[], clientSendId: string): RunningStep[] {
  return steps.filter((step) => step.clientSendId === clientSendId);
}

/** 未落在当前分页且没有对应过程行的活跃步（用可见兑底状态条展示）。 */
export function orphanRunningSteps(
  steps: readonly RunningStep[],
  showInProcessRow: ReadonlySet<string>,
): RunningStep[] {
  return steps.filter((step) => !step.clientSendId || !showInProcessRow.has(step.clientSendId));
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
