import { VideoPlayer } from './Video';
import type { VideoSummary } from "../group/videoProgress";
import { createContext, useCallback, useEffect, useRef, useState } from 'react';
import type { CoreClient, VideoGenerationJob, VideoGenerationJobResponse, VideoGenerationTarget } from '../protocol';

export function videoJobStatusLabel(status: string) {
  switch (status) {
    case 'submitting': return '正在提交';
    case 'unknown': return '结果未知，可能已计费';
    case 'accepted': return '已受理，生成中';
    case 'cancel_requested': return '已请求取消（尚未确认）';
    case 'cancelled': return '已取消';
    case 'failed': return '生成失败';
    case 'retrieving': return '正在取回';
    case 'retrieval_failed': return '取回失败（可只恢复原结果）';
    case 'ready': return '视频已就绪';
    default: return '状态未知';
  }
}

export function videoJobTargetLabel(target: VideoGenerationTarget | null | undefined) {
  if (!target) return '未记录目标';
  const source = target.source === 'default' ? '网关默认路由（不指定模型）'
    : target.source === 'manual' ? '手填' : '目录';
  return target.model ? `${target.model}（${source}）` : `网关默认路由（不指定模型）`;
}

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

type Attachment = { videoId?: string; bytes?: number; width?: number; height?: number; durationMs?: number; mimeType?: string; hasAudio?: boolean };

export const GroupVideoHistory = createContext<((jobId:string, trigger:HTMLElement) => void) | null | undefined>(undefined);

export function VideoJobActions({ job, busy, act, compact }: {
  job:VideoSummary; busy:boolean; compact?:boolean; act:(action:'cancel'|'resume')=>void;
}) {
  const cancellable = !job.terminal && ['submitting','accepted'].includes(job.status);
  const button = 'min-h-6 rounded-card border border-line px-2 py-1';
  return <>
    {cancellable && (job.target?.cancel?.ok === true
      ? <button type="button" className={button} disabled={busy} onClick={()=>act('cancel')}>请求取消</button>
      : <span className="text-warn">暂不支持取消，仍可能计费。</span>)}
    {job.remote && (job.status === 'retrieval_failed' || (job.status === 'accepted' && (!compact || job.watchStopped))) &&
      <button type="button" className={button} disabled={busy} onClick={()=>act('resume')}>
        {!compact ? '恢复查询/取回' : job.watchStopped ? '继续查询' : '重新取回'}
      </button>}
  </>;
}

export function VideoGenerationJobs({ client, groupId, memberId, jobId, inline, managed, focus }: {
  managed?:VideoSummary;
  focus?:object;
  inline?:boolean;
  client: CoreClient;
  groupId?: string;
  memberId?: string;
  jobId?: string;
}) {
  const [jobs, setJobs] = useState<VideoGenerationJob[]>([]);
  const [selected, setSelected] = useState<string | undefined>(jobId);
  const [detail, setDetail] = useState<VideoGenerationJob>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [attachment, setAttachment] = useState<Attachment | null>(null);
  const [attachmentNote, setAttachmentNote] = useState<string | null>(null);
  const serial = useRef(0);
  const panel = useRef<HTMLDivElement>(null);
  const located = useRef<object | undefined>(undefined);
  useEffect(() => {
    if (focus && detail && located.current !== focus) {
      panel.current?.scrollIntoView?.({block:'center'});
      located.current = focus;
    }
  },[focus,detail]);
  const scope = { ...(groupId ? {groupId}:{}), ...(memberId ? { memberId } : {}) };

  const refresh = useCallback(async (focus?: string) => {
    const id = ++serial.current;
    setBusy(true);
    setError(null);
    try {
      const listed = inline && jobId ? {jobs:[] as VideoGenerationJob[]} : await client.request<{ jobs: VideoGenerationJob[] }>('videoGeneration.list', {
        ...scope,
      });
      if (id !== serial.current) return;
      const rows = Array.isArray(listed?.jobs) ? listed.jobs : [];
      setJobs(rows);
      const want = focus ?? jobId;
      if (want && (inline || rows.some(row=>row.id===want))) {
        const got = await client.request<VideoGenerationJobResponse>('videoGeneration.get', { jobId: want, ...scope });
        if (id !== serial.current) return;
        setSelected(want);
        if (!got?.job || got.job.id !== want || (groupId && got.job.groupId !== groupId) ||
            (memberId && got.job.member !== memberId)) throw new Error('未找到对应的视频作业');
        setDetail(previous => previous?.id === want && previous.version > got.job.version ? previous : got.job);
        if(inline && got?.job) setJobs([got.job]);
        setAttachment(null);
        setAttachmentNote(null);
      } else {
        setDetail(undefined);
        setSelected(undefined);
        if(want) setError("本群没有这条视频记录。");
      }
    } catch (failure) {
      if (id !== serial.current) return;
      setError('无法读取视频生成作业：' + errorText(failure) + '。可稍后重新读取；不会重新提交生成。');
    } finally {
      if (id === serial.current) setBusy(false);
    }
  }, [client, groupId, memberId, jobId,inline]);

  useEffect(() => {
    setDetail(undefined);
    setNotice(null);
    setJobs([]);
    void refresh();
    return () => { serial.current++; };
  }, [refresh]);

  useEffect(() => {
    if (managed) return;
    return client.onStatus?.(state => {
      if (state === 'open' && !busy) void refresh(selected);
    });
  }, [managed,client,refresh,selected,busy]);

  useEffect(() => {
    if (managed || busy || error) return;
    const active = jobs.filter(job => !job.watchStopped &&
      ['submitting','accepted','retrieving','cancel_requested'].includes(job.status));
    if (!active.length) return;
    let disposed = false;
    const timer = setTimeout(async () => {
      if (inline) { void refresh(selected); return; }
      // History can span many finished jobs. Only poll the original sends still in flight.
      const epoch = serial.current;
      try {
        const {jobs: updates} = await client.request<{jobs: VideoSummary[]}>('videoGeneration.list', {
          ...scope, clientSendIds: active.map(job => job.clientSendId),
        });
        if (disposed || epoch !== serial.current) return;
        const byId = new Map(updates.filter(row => row.groupId === groupId).map(row => [row.id,row]));
        const next = selected && byId.get(selected);
        if (next && detail && next.version > detail.version) {
          const response = await client.request<VideoGenerationJobResponse>('videoGeneration.get',{...scope,jobId:selected});
          if (!disposed && epoch === serial.current && response.job.id === selected &&
              response.job.groupId === groupId && response.job.version >= next.version) setDetail(response.job);
        }
        if (disposed || epoch !== serial.current) return;
        setJobs(previous => previous.map(job => {
          const next = byId.get(job.id);
          return next && next.version >= job.version ? {...job,...next} : job;
        }));
      } catch {
        if (!disposed && epoch === serial.current) setError('暂时无法读取视频进度，请刷新原记录。');
      }
    },5000);
    return () => { disposed = true; clearTimeout(timer); };
  },[jobs,busy,error,refresh,selected,managed,inline,client,groupId,memberId,detail]);

  const refreshed = useRef('');
  useEffect(() => {
    if (!managed || !detail || busy || error) return;
    const revision = JSON.stringify([managed.id,managed.version,managed.publishedSeq]);
    if (refreshed.current !== revision && (managed.version > detail.version ||
        (managed.publishedSeq != null && managed.publishedSeq !== detail.publishedSeq))) {
      refreshed.current = revision;
      void refresh(managed.id);
    }
  }, [managed, detail, busy, error, refresh]);

  async function act(action: 'cancel' | 'resume') {
    if (!detail) return;
    const id = ++serial.current;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const response = await client.request<VideoGenerationJobResponse>(
        action === 'cancel' ? 'videoGeneration.cancel' : 'videoGeneration.resume',
        { jobId: detail.id, ...scope },
      );
      if (id !== serial.current) return;
      if (response?.job) {
        setDetail(response.job);
        setJobs(rows=>rows.map(row=>row.id===response.job.id ? response.job : row));
      }
      setNotice(response?.message || (action==='cancel'?'尚未确认取消，仍可能计费。':'已查询原视频，没有重新生成。'));
    } catch (failure) {
      if (id !== serial.current) return;
      setError((action === 'cancel' ? '取消请求未受理：' : '恢复未成功：') + errorText(failure) + '。作业状态未确认，可重新读取详情核对。');
    } finally {
      if (id === serial.current) setBusy(false);
    }
  }

  async function inspectAttachment() {
    const videoId = detail?.video;
    if (!videoId) return;
    const id = ++serial.current;
    setBusy(true);
    setAttachment(null);
    setAttachmentNote(null);
    setError(null);
    try {
      const info = await client.request<Attachment>('video.inspect', { videoId });
      const head = await client.request<{ data?: string; eof?: boolean }>('video.read', { videoId, offset: 0, length: 64 });
      if (id !== serial.current) return;
      setAttachment(info);
      setAttachmentNote(head?.data ? '已核对本地视频附件（video.inspect/read 首段可读）。' : '已读取附件信息，但首段数据为空。');
    } catch (failure) {
      if (id !== serial.current) return;
      setAttachmentNote('暂时无法核对本地附件：' + errorText(failure) + '。附件状态未知，不会重新生成。');
    } finally {
      if (id === serial.current) setBusy(false);
    }
  }

  return <div data-video-jobs className="min-w-0 space-y-2 text-sm [overflow-wrap:anywhere]">
    {(!managed || error) && <div className="flex flex-wrap items-center gap-2">
      <button type="button" className="min-h-6 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg"
        disabled={busy} onClick={() => void refresh(selected)}>刷新</button>
      <span className="text-xs text-muted">视频生成可能计费。恢复只查询或取回原视频。</span>
    </div>}
    {error && <p role="alert" className="text-xs text-danger">{error}</p>}
    {notice && <p role="status" className="text-xs text-muted">{notice}</p>}
    {jobs.length === 0 && !busy && !error && <p className="text-xs text-muted">
      本群还没有生成过视频。未设置视频生成目标时不会开始生成。
    </p>}
    {!inline && jobs.length > 0 && <ul className="space-y-1">
      {jobs.map(job => <li key={job.id} data-video-job-id={job.id} data-video-status={job.status} data-video-id={job.video ?? ''}
        className="rounded-card border border-line px-2 py-1 text-xs">
        <button type="button" className="w-full text-left" disabled={busy}
          onClick={() => { setNotice(null); setSelected(job.id); setDetail(undefined); void refresh(job.id); }}>
          <span className="font-semibold">{job.watchStopped?'自动查询已停止':videoJobStatusLabel(job.status)}</span>
          <span className="text-muted"> · {job.prompt || videoJobTargetLabel(job.target)}</span>
        </button>
      </li>)}
    </ul>}
    {detail && <div ref={panel} className="space-y-1 rounded-card border border-line bg-surface p-2 text-xs"
      data-video-job-detail={detail.id} data-video-job-id={detail.id}
      data-video-status={detail.status} data-video-id={detail.video ?? ''}>
      <p>{detail.watchStopped ? detail.message : <><strong>{videoJobStatusLabel(detail.status)}</strong> {detail.message}</>}</p>
      {detail.prompt && <p className="whitespace-pre-wrap [overflow-wrap:anywhere]">{detail.prompt}</p>}
      {detail.publishedSeq != null && <p>已分享到群里，可在原回复播放。</p>}
      {detail.video && detail.publishedSeq === null && detail.status==='ready' && <VideoPlayer key={detail.video} client={client} id={detail.video}/>}
      {detail.error && detail.error!==detail.message && <p className="text-warn">{detail.error}</p>}
      <div className="flex flex-wrap gap-2">
        {!managed && <VideoJobActions job={detail} busy={busy} act={act}/>}
        {detail.video && <button type="button" className="min-h-6 rounded-card border border-line px-2 py-1"
          disabled={busy} onClick={() => void inspectAttachment()}>核对附件</button>}
      </div>
      {attachmentNote && <p role="status" className="text-muted">{attachmentNote}</p>}
      {attachment && <p className="text-muted">
        附件核对：{attachment.mimeType ?? '类型未知'} · {(attachment.bytes ?? 0)} 字节
        {attachment.width && attachment.height ? ` · ${attachment.width}×${attachment.height}` : ''}
        {typeof attachment.durationMs === 'number' ? ` · ${Math.round(attachment.durationMs)} ms` : ''}
        {attachment.hasAudio === true ? ' · 含音轨' : attachment.hasAudio === false ? ' · 无音轨' : ''}
      </p>}
      <details><summary className="cursor-pointer text-muted">事件记录（{detail.events?.length ?? 0}）</summary>
      <p>作业 {detail.id}</p>
      <p>目标：{videoJobTargetLabel(detail.target)} · 来源发送：{detail.clientSendId} · 成员：{detail.member}</p>
      <p>{detail.remote ? '远端任务：' + detail.remote : '远端任务尚未关联'} · 轮询次数：{detail.polls}{detail.terminal ? ' · 已到终态' : ''}</p>
      {detail.error && <p className="text-warn">错误：{detail.error}</p>}
      <p>{detail.video ? '本地附件：' + detail.video + (detail.publishedSeq === null ? '（尚未分享）' : '') : '尚无本地视频附件'}</p>

        <ol className="space-y-1">
          {(detail.events ?? []).map(event => <li key={event.rev}>#{event.rev} · {event.kind}
            {event.data && typeof event.data === 'object' && 'status' in event.data ? ' → ' + String(event.data.status) : ''}
          </li>)}
        </ol>
      </details>
    </div>}
  </div>;
}
