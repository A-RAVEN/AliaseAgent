import type { WorkEvent } from './WorkEvents';
import type { GroupTimelineItem } from './model';
import type { RunningStep } from '../protocol';
import { readBackgroundJob, type BackgroundJob } from '../protocol';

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

/**
 * 工具名白名单（与核心 `public_tool_name()` 同源）：只允许安全标识字符，
 * 不含路径分隔符、空格、引号、控制字符或参数。
 */
const PUBLIC_TOOL_NAME = /^[a-zA-Z_][a-zA-Z0-9_.:-]{0,95}$/;

/**
 * 阶段 → 公开文案的完整白名单：与核心 `external.rs`（`starting`/`thread`/`sending`/`recovered`）
 * 与 `group.rs`（`tool`）逐字一致。除这五条外不接受任何字符串，防止把自由文本当成阶段外露。
 */
const RUNNING_PHASE_LABELS: Record<string, string> = {
  starting: '正在启动外部执行器…',
  thread: '正在建立外部会话…',
  sending: '正在等待外部模型回复…',
  recovered: '原外部会话已失效，已新建会话并补喂近期可见记录',
  tool: '正在执行工具',
};

/** 阶段白名单：核心只发这五个无正文阶段值。 */
function publicPhase(value: unknown): string | null {
  return typeof value === 'string' && Object.hasOwn(RUNNING_PHASE_LABELS, value) ? value : null;
}

/** 阶段文案：必须与已知阶段成对一致，否则置 null（宁可不显示，也不显示非白名单文本）。 */
function publicPhaseLabel(phase: string | null, value: unknown): string | null {
  if (!phase || typeof value !== 'string') return null;
  return RUNNING_PHASE_LABELS[phase] === value ? value : null;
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
    toolName: typeof toolName === 'string' && PUBLIC_TOOL_NAME.test(toolName)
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
  // 阶段与工具进度（阶段 Q1）：可选字段，先校验再使用，绝不相信任意字符串。
  const progressSeq = typeof raw.progressSeq === 'number' && Number.isSafeInteger(raw.progressSeq)
    && raw.progressSeq >= 0 ? raw.progressSeq : undefined;
  const lastActivityAt = typeof raw.lastActivityAt === 'number' && Number.isSafeInteger(raw.lastActivityAt)
    && raw.lastActivityAt >= 0 ? raw.lastActivityAt : undefined;
  const phase = publicPhase(raw.phase);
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
    ...(progressSeq === undefined ? {} : { progressSeq }),
    phase,
    phaseLabel: publicPhaseLabel(phase, raw.phaseLabel),
    activeTool: typeof raw.activeTool === 'string' && PUBLIC_TOOL_NAME.test(raw.activeTool)
      ? raw.activeTool : null,
    toolCallsCompleted: count(raw.toolCallsCompleted),
    ...(lastActivityAt === undefined ? {} : { lastActivityAt }),
  };
}

/** 计数类字段取双方最大值；只有一方带该字段时保留那一方（老核心缺字段）。 */
function maxCount(prior: number | undefined, next: number | undefined) {
  if (prior === undefined) return next;
  if (next === undefined) return prior;
  return Math.max(prior, next);
}

/**
 * 同一次尝试内两份进度快照的权威先后判定（阶段 Q1）。
 *   - 双方都带 `progressSeq`：以严格递增的序号为权威，同序号以先到的为准；
 *   - 任一方缺省（老核心或历史夹具）：回退比较
 *     `(correctionsUsed, toolCallsCompleted, gatewayAttempts, lastActivityAt)`，严格大于才算推进。
 */
function runningProgressWins(step: RunningStep, prior: RunningStep): boolean {
  if (step.progressSeq !== undefined && prior.progressSeq !== undefined) {
    return step.progressSeq > prior.progressSeq;
  }
  const a = [step.correctionsUsed, step.toolCallsCompleted ?? 0, step.gatewayAttempts, step.lastActivityAt ?? 0];
  const b = [prior.correctionsUsed, prior.toolCallsCompleted ?? 0, prior.gatewayAttempts, prior.lastActivityAt ?? 0];
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return a[i] > b[i];
  }
  return false;
}

/**
 * 该进度事件是否真的推进了进度（`App.tsx` 的 `runningSeen` 判定）。
 * 外部执行器整轮 `gatewayAttempts` 停在 1 时，靠序号/工具计数/活动时间/阶段变化推进，
 * 让并发群里其他成员的旧快照不能误删这个仍在跑的步。
 */
export function runningProgressAdvanced(prior: RunningStep, next: RunningStep): boolean {
  return next.correctionsUsed > prior.correctionsUsed
    || next.gatewayAttempts > prior.gatewayAttempts
    || (next.toolCallsCompleted ?? 0) > (prior.toolCallsCompleted ?? 0)
    || (next.progressSeq ?? 0) > (prior.progressSeq ?? 0)
    || (next.lastActivityAt ?? 0) > (prior.lastActivityAt ?? 0)
    || (next.phase ?? null) !== (prior.phase ?? null)
    || (next.phaseLabel ?? null) !== (prior.phaseLabel ?? null)
    || (next.activeTool ?? null) !== (prior.activeTool ?? null);
}

/**
 * 同一个 `stepId` 的单调合并（change `improve-member-retry-visibility-and-skip` 审查 发现 2）：
 *   - 重试会用同一个 `stepId` 开新 `attemptId`：新尝试的 `startedAt` 更新，旧尝试的迟到事件
 *     不得把新尝试打回去（旧尝试由调用方在合并前按 `stepId:attemptId` 失效集过滤，
 *     时间戳相同也能分辨先后，见 `App.tsx` 的 `runningRetired`）；
 *   - 同一次尝试内（change `streamline-delegated-work-and-live-tool-progress` 阶段 Q1）：
 *     双方都带 `progressSeq` 时以序号为权威序，缺省回退计数元组；计数取最大值、
 *     `startedAt` 取最小，阶段/活跃工具/原因以胜出方为准，迟到旧事件绝不覆写新状态。
 */
function mergeRunningRecord(prior: RunningStep, step: RunningStep): RunningStep {
  if (prior.attemptId !== step.attemptId) {
    return step.startedAt >= prior.startedAt ? step : prior;
  }
  const primary = runningProgressWins(step, prior) ? step : prior;
  const secondary = primary === step ? prior : step;
  const progressSeq = maxCount(prior.progressSeq, step.progressSeq);
  const lastActivityAt = maxCount(prior.lastActivityAt, step.lastActivityAt);
  const elapsedMs = primary.elapsedMs ?? secondary.elapsedMs;
  // 动态字段全部显式取自胜出方：禁止 `{ ...prior, ...step }` 把迟到的旧事件字段透传回来。
  // `lastCorrectionReason` 也只取胜出方：胜出快照已清空（null）时不得被旧记录的旧原因补回。
  return {
    groupId: primary.groupId ?? secondary.groupId,
    clientSendId: primary.clientSendId ?? secondary.clientSendId ?? null,
    stepId: primary.stepId,
    attemptId: primary.attemptId,
    memberId: primary.memberId,
    memberName: primary.memberName || secondary.memberName || primary.memberId,
    startedAt: Math.min(prior.startedAt, step.startedAt),
    ...(elapsedMs === undefined ? {} : { elapsedMs }),
    correctionsUsed: Math.max(prior.correctionsUsed, step.correctionsUsed),
    gatewayAttempts: Math.max(prior.gatewayAttempts, step.gatewayAttempts),
    lastCorrectionReason: primary.lastCorrectionReason ?? null,
    canSkip: primary.canSkip,
    ...(progressSeq === undefined ? {} : { progressSeq }),
    phase: primary.phase ?? null,
    phaseLabel: primary.phaseLabel ?? null,
    activeTool: primary.activeTool ?? null,
    toolCallsCompleted: maxCount(prior.toolCallsCompleted, step.toolCallsCompleted) ?? 0,
    ...(lastActivityAt === undefined ? {} : { lastActivityAt }),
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

/**
 * 同 `jobId` 两份后台作业快照的合并（阶段 Q2 / 审查 9971 P2）：
 *   - `progressSeq` 更高的一方权威接管全部字段（请求期间的快照也能生效）；
 *   - 同序号只允许**撤销** `canKill`（true → false），其余字段一律取先到的本地记录，
 *     所以同序或更旧的迟到包都不能把已撤销的「停止命令」按钮恢复；
 *   - 更低序号一律丢弃（迟到旧包不回退新状态）。
 */
function mergeBackgroundJob(prior: BackgroundJob, job: BackgroundJob): BackgroundJob {
  if (job.progressSeq > prior.progressSeq) return job;
  if (job.progressSeq < prior.progressSeq) return prior;
  if (prior.canKill && !job.canKill) return { ...prior, canKill: false };
  return prior;
}

/**
 * 后台作业的单调合并（阶段 Q2 / D3）：按 `jobId` 应用 `progressSeq` 规则（见
 * `mergeBackgroundJob`）；终态清除事件不走这里（由 `App.tsx` 立即移除并记入失效集）。
 */
export function mergeBackgroundJobs(
  previous: BackgroundJob[],
  incoming: readonly unknown[] = [],
): BackgroundJob[] {
  const next = new Map(previous.map((job) => [job.jobId, job]));
  for (const value of incoming) {
    const job = readBackgroundJob(value);
    if (!job || job.terminal) continue;
    const prior = next.get(job.jobId);
    next.set(job.jobId, prior ? mergeBackgroundJob(prior, job) : job);
  }
  return [...next.values()];
}

/** 该后台作业事件是否真的推进了进度（用于快照缺项保护与失效集判定）。 */
export function backgroundJobAdvanced(prior: BackgroundJob, next: BackgroundJob): boolean {
  return next.progressSeq > prior.progressSeq
    || next.stdoutBytes > prior.stdoutBytes
    || next.stderrBytes > prior.stderrBytes
    || next.lastOutputAt > prior.lastOutputAt;
}

/**
 * `group.chain` 快照与本地实时后台作业的协调（阶段 Q2 / D3 / 审查 9971 P2）：
 *   - 同一 `jobId` 一律按 `progressSeq` 合并（快照序号更高就生效；同序只撤销
 *     `canKill`；更旧的不覆盖本地）；
 *   - `fresh`（请求期间被实时事件推进过的作业）只用于**缺项保护**：权威快照里没有它时
 *     也不得清除，绝不因它丢弃快照里更新的同一作业；
 *   - `partial`（老核心缺 `backgroundJobs` 字段，或快照含不可信项）只做正向增量合并。
 */
export function reconcileBackgroundJobs(
  snapshot: readonly unknown[] | undefined,
  local: readonly BackgroundJob[],
  fresh: ReadonlySet<string>,
  partial = false,
): BackgroundJob[] {
  const incoming = (snapshot ?? []).map(readBackgroundJob)
    .filter((job): job is BackgroundJob => !!job && !job.terminal);
  const merged = mergeBackgroundJobs([...local], incoming);
  if (partial) return merged;
  const inSnapshot = new Set(incoming.map((job) => job.jobId));
  return merged.filter((job) => fresh.has(job.jobId) || inSnapshot.has(job.jobId));
}

/** 某个 `clientSendId` 的全部在途后台作业（同一发送可并行多名成员）。 */
export function backgroundJobsOfSend(
  jobs: readonly BackgroundJob[], clientSendId: string,
): BackgroundJob[] {
  return jobs.filter((job) => job.clientSendId === clientSendId);
}

/** 未落在当前分页且没有对应过程行的在途后台作业（用可见兑底状态条展示）。 */
export function orphanBackgroundJobs(
  jobs: readonly BackgroundJob[],
  showInProcessRow: ReadonlySet<string>,
): BackgroundJob[] {
  return jobs.filter((job) => !job.clientSendId || !showInProcessRow.has(job.clientSendId));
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
