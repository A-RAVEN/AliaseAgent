import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import type { CoreClient, GroupSendStep } from '../protocol';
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

export function GroupProcessRow({ row, videoDetail, groupId, client, memberName, reading, reveal, revision, renderMessage, ensureHistory, jumpTo }: {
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
}) {
  const [open, setOpen] = useState(reading[row.key] ?? false);
  const [pages, setPages] = useState<ProcessPage[]>([]);
  const [loading,setLoading] = useState(false);
  const [incomplete, setIncomplete] = useState(false);
  const send = row.clientSendId;
  const button = useRef<HTMLButtonElement>(null);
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
        add('step-' + (step.attemptId ?? entries.length), step.evidenceOrder,
          <>{memberName(step.memberId)} · {step.source === 'job-settled' && '后台通知 · '}
            {steps[step.status]}{step.correctionsUsed ? ' · 自动重试 ' + step.correctionsUsed + ' 次' : ''}</>);
      }
    }
    entries.sort((a, b) => a.order - b.order);
  }
  const Chevron = open ? ChevronDown : ChevronRight;
  return <li data-timeline-key={row.key} data-testid="group-process" aria-busy={open && loading} className="text-xs text-muted">
    <button ref={button} data-process-send={send} type="button" className="flex min-h-8 items-center gap-1 rounded-card px-2 hover:bg-surface-2"
      aria-expanded={open} onClick={() => { if (!open && row.firstFolded) ensureHistory?.(row.firstFolded,true); reading[row.key] = !open; setOpen(!open); }}>
      <Chevron size={14} aria-hidden="true" />
      {running ? memberName(running.memberId) + ' 正在处理 · ' : ''}
      {!open && failed.length > 0 && <span className="text-warn">{failed.length === 1 && failed[0].issue === 'file_missing'
        ? '未找到文件，无法读取。请检查路径。'
        : failed.length + ' 项工作未完成'} · </span>}
      {open ? '收起过程' : '查看过程'}
      {!!row.reminders?.length && <span className="text-accent"> · 成员有提醒（{row.reminders.map(memberName).join('、')}）</span>}
      {!!row.folded?.length && <span> · {row.folded.length} 条协作消息</span>}
    </button>
    {open && <div className="space-y-2 rounded-card border border-line bg-surface p-2 [overflow-wrap:anywhere]">
      {videoDetail}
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
