import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { knownProviderOrGatewayError } from '../chat/userError';
import type { BackgroundJob, CoreClient, GroupSendStep, RunningStep } from '../protocol';
import { WorkEvents } from './WorkEvents';
import { currentJobs, activityStatusText, mergeGroupActivities, mergeWorkEvents, type ProcessRow } from './activity';

interface ProcessPage {
  groupId: string;
  clientSendId: string;
  workEvents?: unknown[];
  toolSummaries?: unknown[];
  steps?: (GroupSendStep & { evidenceOrder?: number })[];
  publicMessages?: { author: string | null; seq: number; evidenceOrder?: number }[];
  routingDecisions?: { selectedMemberIds: string[]; evidenceOrder?: number }[];
  nextCursor?: number | null;
}

const states: Record<string, string> = {
  open: '待认领', proposed: '待审核', active: '已认领', withdrawn: '已撤回', submitted: '待验收', done: '已完成',
  rejected: '未采纳', stopping: '停止中', failed: '未完成', cancelled: '已取消', deleted: '已删除',
};
function handoffText(outcome: string) {
  switch (outcome) {
    case 'claim_rejected': return '认领未成功';
    case 'unavailable': return '目前无法接手';
    case 'busy': return '正在处理其他任务';
    case 'owner': return '可重新接手';
    case 'failed': case 'correction': return '本轮执行中断';
    default: return '这次没有接手';
  }
}
const steps: Record<GroupSendStep['status'], string> = {
  replied: '已回复', passed: '未发言', forced_empty: '未回应', forced_pass: '未回应',
  cancelled: '已结束', empty: '未回应', failed: '未成功',
};

/** 耗时向下取整到秒，时钟回拨时钳到 0（不显示负数）。 */
function elapsedSeconds(startedAt: number, now: number) {
  return Math.floor(Math.max(0, now - startedAt) / 1000);
}

/** 后台作业静默时长（自 `lastOutputAt` 起算），时钟回拨时钳到 0。 */
function silentSeconds(lastOutputAt: number, now: number) {
  return Math.max(0, Math.floor(Math.max(0, now - lastOutputAt) / 1000));
}

/**
 * 仅在有活跃步骤时每秒推进一次（change `improve-member-retry-visibility-and-skip`
 * 阶段 O2）。没有活跃步骤或卸载时立即 `clearInterval`，不留常驻定时器。
 */
function useSecondTick(active: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

/**
 * 按步防重入的单步跳过（只发一次 `group.step.skip`；成功后保持禁用直到该步消失）。
 *
 * 审查发现 3：状态提升到群视图（`GroupView` 调用本 hook 并传给过程行与兑底条），
 * 这样跨页两个入口、虚拟列表卸载重挂都共用同一份防重入，不会各发一次。
 */
export interface StepSkipControl {
  skip: (step: RunningStep) => Promise<void>;
  disabled: (step: RunningStep) => boolean;
  problemFor: (steps: RunningStep[]) => string;
}

export function useStepSkip(groupId: string, client: CoreClient, active: RunningStep[]): StepSkipControl {
  const [requested, setRequested] = useState<string[]>([]);
  const [pending, setPending] = useState<string[]>([]);
  const [failed, setFailed] = useState('');
  const busy = useRef<Set<string>>(new Set());
  const keyOf = (step: RunningStep) => JSON.stringify([groupId, step.stepId, step.attemptId]);
  const problemFor = (steps: RunningStep[]) => failed && steps.some(step => keyOf(step) === failed)
    ? '未能确认跳过，请查看刷新后的步骤状态。' : '';
  useEffect(() => {
    if (failed && !problemFor(active)) setFailed('');
  }, [failed, active, groupId]);
  const skip = async (step: RunningStep) => {
    const key = keyOf(step);
    if (busy.current.has(key)) return;
    busy.current.add(key);
    setPending((previous) => (previous.includes(key) ? previous : [...previous, key]));
    setFailed(previous => previous === key ? '' : previous);
    try {
      await client.request('group.step.skip', {
        groupId, stepId: step.stepId, attemptId: step.attemptId,
      });
      setRequested((previous) => (previous.includes(key) ? previous : [...previous, key]));
    } catch {
      setFailed(key);
    } finally {
      busy.current.delete(key);
      setPending((previous) => previous.filter((item) => item !== key));
    }
  };
  const disabled = (step: RunningStep) => {
    const key = keyOf(step);
    return pending.includes(key) || requested.includes(key);
  };
  return { skip, disabled, problemFor };
}

/**
 * 按 `jobId` 防重入的单作业停止（阶段 Q2 / D3；只发一次 `group.job.kill`，成功后保持
 * 禁用直到该作业消失）。与 `useStepSkip` 同构：状态提升到群视图，过程行与兑底条
 * 共享同一份防重入，跨页两个入口、虚拟列表卸载重挂都不会各发一次。
 */
export interface JobKillControl {
  kill: (job: BackgroundJob) => Promise<void>;
  disabled: (job: BackgroundJob) => boolean;
  problemFor: (jobs: BackgroundJob[]) => string;
}

export function useJobKill(
  groupId: string, client: CoreClient, active: BackgroundJob[],
): JobKillControl {
  const [requested, setRequested] = useState<string[]>([]);
  const [pending, setPending] = useState<string[]>([]);
  const [failed, setFailed] = useState('');
  const busy = useRef<Set<string>>(new Set());
  const keyOf = (job: BackgroundJob) => JSON.stringify([groupId, job.jobId]);
  const problemFor = (jobs: BackgroundJob[]) => failed && jobs.some(job => keyOf(job) === failed)
    ? '未能停止该后台命令，请查看刷新后的作业状态。' : '';
  useEffect(() => {
    if (failed && !problemFor(active)) setFailed('');
  }, [failed, active, groupId]);
  const kill = async (job: BackgroundJob) => {
    const key = keyOf(job);
    if (busy.current.has(key)) return;
    busy.current.add(key);
    setPending((previous) => (previous.includes(key) ? previous : [...previous, key]));
    setFailed(previous => previous === key ? '' : previous);
    try {
      await client.request('group.job.kill', { groupId, jobId: job.jobId, memberId: job.memberId });
      setRequested((previous) => (previous.includes(key) ? previous : [...previous, key]));
    } catch {
      setFailed(key);
    } finally {
      busy.current.delete(key);
      setPending((previous) => previous.filter((item) => item !== key));
    }
  };
  const disabled = (job: BackgroundJob) => {
    const key = keyOf(job);
    return pending.includes(key) || requested.includes(key);
  };
  return { kill, disabled, problemFor };
}

/**
 * 在途后台作业的一行：只展示无正文元数据（成员、作业类型、已耗时、已静默），
 * 本机且 `canKill` 时提供「停止命令」按钮，配对移动端不渲染该按钮。
 */
function BackgroundJobLine({ job, name, now, remote, kill, disabled, testId }: {
  job: BackgroundJob;
  name: string;
  now: number;
  remote?: boolean;
  kill: (job: BackgroundJob) => Promise<void>;
  disabled: boolean;
  testId?: boolean;
}) {
  const kind = job.kind === 'video' ? '后台视频' : '后台命令';
  return <span data-background-job={job.jobId} className="flex flex-wrap items-center gap-2">
    <span>
      {name} · {kind} · 已耗时 {elapsedSeconds(job.startedAt, now)}s · 已静默 {silentSeconds(job.lastOutputAt, now)}s
    </span>
    {!remote && job.canKill && <button type="button"
      data-testid={testId ? `group-job-kill-${job.jobId}` : undefined}
      disabled={disabled} onClick={() => void kill(job)}
      title={`停止 ${name} 的后台命令，其他成员继续`}
      className="min-h-8 rounded-card border border-line px-2 text-xs disabled:opacity-50">停止命令</button>}
  </span>;
}

function progressText(corrections: number, elapsed: number, step?: RunningStep) {
  return [
    step ? completedToolsText(step) : '',
    corrections > 0 ? `自动纠正第 ${corrections} 次` : '',
    `已耗时 ${elapsed}s`,
  ].filter(Boolean).join(' · ');
}

/** 正在执行的工具或基底阶段文案（阶段 Q1）：无新字段时返回空串，旧文案保持不变。 */
function stepPhaseText(step: RunningStep | undefined): string {
  if (!step) return '';
  const tool = step.activeTool?.trim();
  if (tool) return `正在执行 ${tool}`;
  return step.phaseLabel?.trim() ?? '';
}

/** 已完成工具次数（阶段 Q1）：为 0 或缺失时不展示。 */
function completedToolsText(step: RunningStep): string {
  const completed = step.toolCallsCompleted ?? 0;
  return completed > 0 ? `已完成 ${completed} 次工具` : '';
}

/** 展开列表与状态条的附加段：阶段/活跃工具 + 已完成工具次数。 */
function stepActivityText(step: RunningStep): string {
  return [stepPhaseText(step), completedToolsText(step)].filter(Boolean).join(' · ');
}

/**
 * 无 `clientSendId` 或未落在当前分页的活跃成员步（阶段 O2）：保证它们在群聊里
 * 有可见的状态入口与本机跳过出口，不因缺少过程行而静默丢失进度。
 */
export function GroupRunningStepsBar({ steps, jobs = [], groupId, client, memberName, remote, skipControl, jobKill }: {
  steps: RunningStep[];
  /** 未落在任何过程行的在途后台作业（阶段 Q2 / D3）；为空时行为与旧版一致。 */
  jobs?: BackgroundJob[];
  groupId: string;
  client: CoreClient;
  memberName: (id: string) => string;
  remote?: boolean;
  skipControl?: StepSkipControl;
  jobKill?: JobKillControl;
}) {
  const now = useSecondTick(steps.length > 0 || jobs.length > 0);
  const local = useStepSkip(groupId, client, steps);
  const { skip, disabled, problemFor } = skipControl ?? local;
  const localJobs = useJobKill(groupId, client, jobs);
  const jobControl = jobKill ?? localJobs;
  const problem = problemFor(steps);
  const jobProblem = jobControl.problemFor(jobs);
  if (!steps.length && !jobs.length) return null;
  return <div data-testid="group-running-steps-bar"
    className="my-2 flex flex-wrap items-center gap-2 rounded-card border border-line bg-surface px-2 py-1 text-xs text-muted">
    {steps.map((step) => {
      const name = step.memberName || memberName(step.memberId);
      const reason = step.lastCorrectionReason?.trim();
      const phase = stepPhaseText(step) || '正在处理';
      const extra = [
        completedToolsText(step),
        step.correctionsUsed > 0 ? `自动纠正第 ${step.correctionsUsed} 次` : '',
        step.gatewayAttempts > 0 ? `请求 ${step.gatewayAttempts} 次` : '',
        reason ?? '',
      ].filter(Boolean).join(' · ');
      return <span key={step.stepId} data-running-step={step.stepId} data-running-attempt={step.attemptId} className="flex flex-wrap items-center gap-2">
        <span>
          {name} · {phase} · 已耗时 {elapsedSeconds(step.startedAt, now)}s{extra ? ` · ${extra}` : ''}
        </span>
        {!remote && step.canSkip && <button type="button" disabled={disabled(step)} onClick={() => void skip(step)}
          title={`跳过 ${name} 的当前步骤，其他成员继续`}
          className="min-h-8 rounded-card border border-line px-2 text-xs disabled:opacity-50">跳过该成员</button>}
      </span>;
    })}
    {jobs.map((job) => <BackgroundJobLine key={job.jobId} job={job} now={now} remote={remote}
      name={job.memberName || memberName(job.memberId)}
      kill={jobControl.kill} disabled={jobControl.disabled(job)} />)}
    {problem && <span role="alert" className="text-danger">{problem}</span>}
    {jobProblem && <span role="alert" data-testid="group-job-problem" className="text-danger">{jobProblem}</span>}
  </div>;
}

export function GroupProcessRow({ row, videoDetail, groupId, client, memberName, reading, reveal, revision, renderMessage, ensureHistory, jumpTo, runningSteps, backgroundJobs = [], remote, skipControl, jobKill }: {
  row: ProcessRow;
  videoDetail?: ReactNode;
  groupId: string;
  client: CoreClient;
  memberName: (id: string) => string;
  reading: Record<string, boolean>;
  reveal?: { expanded?:boolean; messageSeq?:number };
  ensureHistory?: (seq:number,retry?:boolean) => void;
  jumpTo?: (seq:number) => void;
  renderMessage?: (item:import('./model').GroupTimelineItem, key:string)=>ReactNode;
  revision?: string;
  /** 该发送当前活跃的成员步（阶段 O2；同一发送可并行多名成员）。 */
  runningSteps?: RunningStep[];
  /** 该发送当前在途的后台作业（阶段 Q2 / D3；无正文元数据）。 */
  backgroundJobs?: BackgroundJob[];
  /** 配对移动端视图：只可观察，不渲染跳过按钮。 */
  remote?: boolean;
  /** 群视图共享的防重入控制器（审查发现 3）；单独挂载时退回本地状态。 */
  skipControl?: StepSkipControl;
  /** 群视图共享的按 `jobId` 防重入停止控制器（阶段 Q2）；单独挂载时退回本地状态。 */
  jobKill?: JobKillControl;
}) {
  const [open, setOpen] = useState(reading[row.key] ?? false);
  const [pages, setPages] = useState<ProcessPage[]>([]);
  const [loading,setLoading] = useState(false);
  const [incomplete, setIncomplete] = useState(false);
  const send = row.clientSendId;
  const button = useRef<HTMLButtonElement>(null);
  const active = runningSteps ?? [];
  const activeJobs = backgroundJobs;
  const now = useSecondTick(active.length > 0 || activeJobs.length > 0);
  const local = useStepSkip(groupId, client, active);
  const { skip, disabled, problemFor } = skipControl ?? local;
  const localJobs = useJobKill(groupId, client, activeJobs);
  const jobControl = jobKill ?? localJobs;
  const problem = problemFor(active);
  const jobProblem = jobControl.problemFor(activeJobs);
  useEffect(() => {
    if (!reveal) return;
    const expanded = reveal.expanded ?? true;
    reading[row.key] = expanded;
    setOpen(expanded);
    if (!reveal.messageSeq) button.current?.scrollIntoView?.({block:'center'});
  }, [reveal, row.key, reading]);
  useEffect(() => {
    if (!open || !send) return;
    let disposed = false;
    setIncomplete(false);
    setLoading(true);
    void (async () => {
      const result: ProcessPage[] = [];
      let cursor = 0;
      while (!disposed) {
        const page: ProcessPage = await client.request<ProcessPage>('group.task.get',
          { groupId, clientSendId: send, cursor, pageSize: 100, publicOnly: true });
        if (disposed) return;
        if (page?.groupId !== groupId || page.clientSendId !== send) throw new Error();
        result.push(page);
        if (page.nextCursor != null) setPages([...result]);
        if (page.nextCursor == null) break;
        if (!Number.isSafeInteger(page.nextCursor) || page.nextCursor <= cursor) throw new Error();
        cursor = page.nextCursor;
      }
      if (!disposed) setPages(result);
    })().catch(() => { if (!disposed) setIncomplete(true); }).finally(()=>{if(!disposed)setLoading(false)});
    return () => { disposed = true; };
  }, [open, send, groupId, client, revision]);

  useEffect(() => {
    if (!open || !ensureHistory) return;
    const earliest = pages.flatMap(p => p.publicMessages ?? []).reduce((lo,m) => Math.min(lo,m.seq),row.firstFolded ?? Infinity);
    if (Number.isSafeInteger(earliest)) ensureHistory(earliest);
  },[open, pages, ensureHistory, row.firstFolded]);

  const calls = mergeGroupActivities(row.calls, pages.flatMap(p => p.toolSummaries ?? []))
    .sort((a, b) => a.order - b.order);
  const loaded = mergeWorkEvents([], pages.flatMap(p => p.workEvents ?? []));
  const events = mergeWorkEvents(loaded, row.events);
  const jobs = currentJobs(events);
  const failed = jobs.filter(job => job.state === 'failed');
  const running = calls.find(call => call.status === 'executing');
  // 主行的成员、进度和跳过目标必须指向同一个活跃尝试（审查发现 1）：
  // 有成员正在执行工具时只绑定它自己的活跃步；该成员没有活跃步（例如后台
  // 作业的工具回调）就不借用其他成员的跳过按钮和计数；无执行工具时取首个活跃步。
  const current = running
    ? active.find(step => step.memberId === running.memberId)
    : active[0];
  const currentName = current ? current.memberName || memberName(current.memberId) : '';
  // 主行显示该成员自己的活跃步（与跳过目标同一步）：后台工具无对应活跃步时不借用其他成员的阶段。
  const memberStep = running ? active.find(step => step.memberId === running.memberId) : current;
  const headline = stepPhaseText(memberStep) || '正在处理';
  const corrections = current?.correctionsUsed ?? 0;
  const elapsed = current ? elapsedSeconds(current.startedAt, now) : 0;
  const showProgress = Boolean(current) && (corrections > 0 || elapsed >= 10
    || Boolean(stepPhaseText(current)) || (current?.toolCallsCompleted ?? 0) > 0);
  const entries: { order: number; key: string; node: ReactNode }[] = [];
  const add = (key: string, order: number | undefined, node: ReactNode) =>
    entries.push({ key, order: order ?? Infinity, node });
  if (open) {
    for (const message of row.folded ?? []) {
      const key = 'message:' + message.seq;
      add(key, message.presentation?.order, renderMessage?.(message,key) ?? message.content);
    }
    for (const event of events) add('event-' + event.seq, event.evidenceOrder,
      <WorkEvents events={[event]} memberName={memberName} />);
    for (const call of calls) add('call-' + call.id, call.evidenceOrder,
      <>{memberName(call.memberId)} · {call.toolName} · {activityStatusText[call.status]}</>);
    for (const page of pages) {
      for (const route of page.routingDecisions ?? []) {
        if (route.selectedMemberIds?.length) add('route-' + entries.length, route.evidenceOrder,
          <>邀请回复 · {route.selectedMemberIds.map(memberName).join('、')}</>);
      }
      for (const message of page.publicMessages ?? []) {
        if (row.folded?.some(item => item.seq === message.seq)) continue;
        add('message-' + message.seq, message.evidenceOrder,
          <button type="button" className="text-accent hover:underline" onClick={()=>jumpTo?.(message.seq)}>
            {message.author ? memberName(message.author) : '系统'} · 已发言 · 定位
          </button>);
      }
      for (const step of page.steps ?? []) {
        for (const result of step.handoffResults ?? []) {
          const job = jobs.find(item => item.workId === result.workId);
          if (!job) continue;
          add(`handoff-${step.attemptId}-${result.openingSeq}-${result.memberId}`, step.evidenceOrder,
            <>{memberName(result.memberId)}{handoffText(result.outcome)}，已交回群主处理「{job.title}」</>);
        }
        if (step.reasonCode === 'user_skipped') {
          add('skipped-' + (step.attemptId ?? entries.length), step.evidenceOrder,
            <>{memberName(step.memberId)} · 已由用户跳过</>);
          continue;
        }
        if (step.status === 'failed' && step.reasonCode === 'tool_recovery_blocked') {
          add('blocked-' + (step.attemptId ?? entries.length), step.evidenceOrder,
            <>{memberName(step.memberId)} · 操作多次受阻，未能答复</>);
          continue;
        }
        if (step.status === 'replied' && step.hadToolError) {
          add('continued-' + (step.attemptId ?? entries.length), step.evidenceOrder,
            <>{memberName(step.memberId)} · 工具尝试未成功，随后已答复</>);
        }
        if (step.status === 'replied' && step.publicSeq != null && !step.correctionsUsed && step.source !== 'job-settled') continue;
        const knownFailure = step.status === 'failed'
          ? knownProviderOrGatewayError({
            reasonCode: step.reasonCode,
            provider: step.provider,
            model: step.model,
          })
          : null;
        add('step-' + (step.attemptId ?? entries.length), step.evidenceOrder,
          <>{memberName(step.memberId)} · {step.source === 'job-settled' && '后台通知 · '}
            {steps[step.status]}{knownFailure ? ' · ' + knownFailure : ''}
            {step.correctionsUsed ? ' · 自动重试 ' + step.correctionsUsed + ' 次' : ''}</>);
      }
    }
    entries.sort((a, b) => a.order - b.order);
  }
  const Chevron = open ? ChevronDown : ChevronRight;
  return <li data-timeline-key={row.key} data-testid="group-process" aria-busy={open && loading} className="text-xs text-muted">
    <div className="flex flex-wrap items-center gap-2">
      <button ref={button} data-process-send={send} type="button" className="flex min-h-8 items-center gap-1 rounded-card px-2 hover:bg-surface-2"
        aria-expanded={open} onClick={() => { if (!open && row.firstFolded) ensureHistory?.(row.firstFolded,true); reading[row.key] = !open; setOpen(!open); }}>
        <Chevron size={14} aria-hidden="true" />
        {running ? memberName(running.memberId) + ' ' + headline + ' · ' : ''}
        {!running && current ? currentName + ' ' + headline + ' · ' : ''}
        {!open && failed.length > 0 && <span className="text-warn">{failed.length === 1 && failed[0].issue === 'file_missing'
          ? '未找到文件，无法读取。请检查路径。'
          : failed.length + ' 项工作未完成'} · </span>}
        {open ? '收起过程' : '查看过程'}
        {showProgress && <span data-testid="group-process-progress"> · {progressText(corrections, elapsed, current)}</span>}
        {!!row.reminders?.length && <span className="text-accent"> · 成员有提醒（{row.reminders.map(memberName).join('、')}）</span>}
        {!!row.folded?.length && <span> · {row.folded.length} 条协作消息</span>}
      </button>
      {!remote && current && current.canSkip && <button type="button" data-testid="group-skip-step" disabled={disabled(current)}
        title={`跳过 ${currentName} 的当前步骤，其他成员继续`} onClick={() => void skip(current)}
        className="min-h-8 rounded-card border border-line px-2 hover:bg-surface-2 disabled:opacity-50">跳过该成员</button>}
    </div>
    {problem && <p role="alert" className="text-xs text-danger">{problem}</p>}
    {jobProblem && <p role="alert" data-testid="group-job-problem" className="text-xs text-danger">{jobProblem}</p>}
    {activeJobs.length > 0 && <ul aria-label="在途后台作业" data-testid="group-process-jobs" className="flex flex-wrap items-center gap-2 text-xs text-muted">
      {activeJobs.map((job) => <li key={job.jobId}><BackgroundJobLine job={job} now={now} remote={remote} testId
        name={job.memberName || memberName(job.memberId)}
        kill={jobControl.kill} disabled={jobControl.disabled(job)} /></li>)}
    </ul>}
    {open && <div className="space-y-2 rounded-card border border-line bg-surface p-2 [overflow-wrap:anywhere]">
      {videoDetail}
      {active.length > 0 && <ul aria-label="运行中的成员步骤" data-testid="group-running-steps" className="space-y-1">
        {active.map((step) => {
          const name = step.memberName || memberName(step.memberId);
          const reason = step.lastCorrectionReason?.trim();
          const activity = stepActivityText(step);
          return <li key={step.stepId} data-running-step={step.stepId} data-running-attempt={step.attemptId} className="flex flex-wrap items-center gap-2">
            <span>
              {name} · 请求 {step.gatewayAttempts} 次 · 纠正 {step.correctionsUsed} 次 · 已耗时 {elapsedSeconds(step.startedAt, now)}s
              {activity ? ` · ${activity}` : ''}
              {reason ? ` · ${reason}` : ''}
            </span>
            {!remote && step.canSkip && <button type="button" data-testid={`group-skip-step-${step.stepId}`}
              disabled={disabled(step)} onClick={() => void skip(step)}
              className="rounded-card border border-line px-2 disabled:opacity-50">跳过该成员</button>}
          </li>;
        })}
      </ul>}
      <ol aria-label="过程记录" className="space-y-1">
        {entries.map(entry => entry.key.startsWith('message:') && renderMessage ? entry.node : <li key={entry.key}>{entry.node}</li>)}
      </ol>
      {jobs.map(job => <details key={job.workId} open={job.state === 'failed'}>
        <summary className="cursor-pointer">{job.title} · {Object.hasOwn(states, job.state) ? states[job.state] : '状态未知'}</summary>
        {job.runner && <div>{job.state === 'active' ? '负责人' : '经手人'} {memberName(job.runner)}</div>}
        {job.issue === 'file_missing' && <div>未找到文件，无法读取。请检查路径。</div>}
        {job.summary && <div>{job.summary}</div>}
        <div>任务编号 {job.workId}</div>
      </details>)}
      {incomplete && <p>暂时只能显示已加载的记录，重新展开可重试。</p>}
    </div>}
  </li>;
}
