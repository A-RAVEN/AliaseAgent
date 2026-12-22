import { useCallback, useEffect, useRef, useState } from 'react';
import type { CoreClient, VideoGenerationJob, VideoGenerationJobResponse } from '../protocol';
import { VideoGenerationJobs, VideoJobActions, videoJobStatusLabel } from '../components/VideoGenerationJobs';

export type VideoSummary = Pick<VideoGenerationJob,
  'id' | 'groupId' | 'clientSendId' | 'member' | 'target' | 'remote' | 'status' | 'version' |
  'terminal' | 'watchStopped' | 'message' | 'video' | 'publishedSeq'>;

function merge(current: VideoSummary[], next: VideoSummary[]) {
  const rows = new Map(current.map(item => [item.id, item]));
  for (const item of next) {
    const old = rows.get(item.id);
    if (!old || item.version > old.version ||
        (item.version === old.version && (item.publishedSeq != null || old.publishedSeq == null))) {
      rows.set(item.id, item);
    }
  }
  return [...rows.values()];
}

// One subscription per local conversation. An active turn can create a job after an empty read.
export function useVideoProgress(client: CoreClient, groupId: string, sends: Set<string>,
  revision: string, disabled: boolean, paused: boolean) {
  const key = disabled ? '' : groupId;
  const ids = JSON.stringify([...sends]);
  const [snapshot, setSnapshot] = useState<{key: string; ids: string; rows: VideoSummary[]; hasJobs?:boolean; error?: boolean}>();
  const [tick, setTick] = useState(0);
  const refresh = useCallback(() => setTick(n => n + 1), []);
  useEffect(() => {
    if (!key) return;
    return client.onStatus?.(state => { if (state === 'open') refresh(); });
  }, [client, key, refresh]);
  useEffect(() => {
    if (!key || paused) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function read(clientSendIds: string[], incremental = false) {
      try {
        const result = await client.request<{jobs: VideoSummary[]; hasJobs?:boolean}>(
          'videoGeneration.list', {groupId:key, clientSendIds});
        if (disposed) return;
        const wanted = new Set(clientSendIds);
        const rows = result.jobs.filter(job => job.groupId === key && wanted.has(job.clientSendId));
        const received = new Set(rows.map(row => row.id));
        setSnapshot(old => {
          const prior = old?.key === key ? old.rows : [];
          return {key, ids, hasJobs:result.hasJobs || rows.length > 0,
            rows:merge(incremental ? prior : prior.filter(item => received.has(item.id)), rows)};
        });
        const active = rows.filter(job => !job.watchStopped &&
          ['submitting','accepted','retrieving','cancel_requested'].includes(job.status));
        if (active.length) timer = setTimeout(() => void read(active.map(job=>job.clientSendId),true),5000);
      } catch {
        if (!disposed) setSnapshot(old => ({key, ids, hasJobs:old?.key===key && old.hasJobs,
          rows:old?.key===key ? old.rows : [], error:true}));
      }
    }
    void read(JSON.parse(ids));
    return () => { disposed = true; clearTimeout(timer); };
  }, [client, key, ids, revision, tick, paused]);
  const current = snapshot?.key === key ? snapshot : undefined;
  const update = (job: VideoSummary) => {
    if (job.groupId !== key) return;
    setSnapshot(old => old?.key === key ? {...old, rows:merge(old.rows,[job])} : old);
    refresh();
  };
  const rows = current?.rows.filter(job => sends.has(job.clientSendId)) ?? [];
  return {bySend:new Map(rows.map(job => [job.clientSendId, job])), update, refresh,
    error:current?.error, hasJobs:current?.hasJobs, loaded:ids === '[]' || current?.ids === ids};
}

export function VideoProgress({job, client, update}: {
  job: VideoSummary; client: CoreClient; update: (job: VideoSummary) => void;
}) {
  const pending = useRef(false);
  const [busy,setBusy] = useState(false);
  const [error,setError] = useState('');
  if (job.status === 'ready' && job.publishedSeq != null) return null;
  async function act(action: 'cancel' | 'resume' | 'get') {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setError('');
    try {
      const response = await client.request<VideoGenerationJobResponse>('videoGeneration.' + action,
        {jobId:job.id, groupId:job.groupId, memberId:job.member});
      if (response.job?.id !== job.id || response.job.member !== job.member) throw new Error();
      update(response.job);
    } catch {
      setError('暂时无法确认视频状态，请重新查询。');
    } finally { pending.current = false; setBusy(false); }
  }
  // The core maps failed submissions and invalid identifiers to fixed messages.
  const failure = job.message?.includes('无效') ? '服务返回的视频任务标识无效'
    : job.message?.includes('拒绝') ? '视频服务拒绝了这次请求' : '视频服务未能完成生成';
  const label = job.watchStopped ? '自动查询已停止，服务可能仍在生成并计费'
    : job.status === 'ready' && job.publishedSeq === null ? '已生成，尚未分享'
    : job.status === 'failed' ? failure + '，可展开过程查看详情' : videoJobStatusLabel(job.status);
  return <div className="flex min-w-0 flex-wrap items-center gap-2 px-2 text-xs text-muted [overflow-wrap:anywhere]">
    <span role="status">视频 · {label}</span>
    {error ? <><span role="alert">{error}</span><button type="button" disabled={busy}
      onClick={() => void act('get')}>重新查询</button></>
      : <VideoJobActions job={job} busy={busy} act={act} compact/>}
  </div>;
}

export function VideoProcessDetail({job, client, focus}: {
  job: VideoSummary; client: CoreClient; focus?: object;
}) {
  return <div data-workspace-editor="videoGeneration" data-video-group={job.groupId}>
    <VideoGenerationJobs client={client} groupId={job.groupId} jobId={job.id} memberId={job.member}
      inline managed={job} focus={focus}/>
  </div>;
}
