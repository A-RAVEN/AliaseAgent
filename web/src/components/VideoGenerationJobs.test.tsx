// @vitest-environment jsdom
// 视频生成作业工具卡回归（change `add-async-video-generation` 2.5）。
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { VideoGenerationJobs, videoJobStatusLabel, videoJobTargetLabel } from './VideoGenerationJobs';
import type { CoreClient, VideoGenerationJob } from '../protocol';

afterEach(cleanup);

const job = (over: Partial<VideoGenerationJob> = {}): VideoGenerationJob => ({
  id: 'vjob_1', groupId: 'g-1', member: 'm1', clientSendId: 'send-1', callId: 'call-1', runId: 'run-1',
  target: { provider_id: 'prov-a', model: 'alpha/only', source: 'catalog' }, fingerprint: 'fp', prompt: '一只猫',
  image: null, remote: 'video_abc', status: 'accepted', version: 1, polls: 2, nextPollAt: null, error: null,
  video: null, notified: false, createdAt: 1, updatedAt: 2, message: '已受理，生成中。', terminal: false,
  events: [{ rev: 1, kind: 'reserved', data: { status: 'submitting' }, at: 1 }],
  ...over,
});

function clientWith(handler: (method: string, params: Record<string, unknown>) => unknown) {
  const request = vi.fn(async (method: string, params: Record<string, unknown>) => handler(method, params));
  return { client: { request } as unknown as CoreClient, request };
}

// 列表行、详情区都会出现状态与说明文案，断言统一限定到详情容器，避免命中多个元素。
async function detailOf(id = 'vjob_1') {
  let node: HTMLElement | null = null;
  await waitFor(() => {
    node = document.querySelector<HTMLElement>(`[data-video-job-detail="${id}"]`);
    expect(node).toBeTruthy();
  });
  return node as unknown as HTMLElement;
}

it('列表、详情与事件：未知状态显示结果未知可能已计费，并显示远端关联和本地附件', async () => {
  const { client, request } = clientWith((method) => {
    if (method === 'videoGeneration.list') return { jobs: [
      job(),
      job({ id: 'vjob_2', status: 'unknown', message: '视频生成结果未知，可能已计费。不会自动重试生成，只用原作业查证。' }),
    ] };
    if (method === 'videoGeneration.get') return { job: job({ video: 'vid_done', events: [{ rev: 2, kind: 'ready', data: { status: 'ready' }, at: 3 }] }) };
    return {};
  });
  render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1" />);
  const detail = await detailOf();
  expect(within(detail).getByText(/本地附件：vid_done/)).toBeTruthy();
  expect(request).toHaveBeenCalledWith('videoGeneration.list', { groupId: 'g-1' });
  expect(request).toHaveBeenCalledWith('videoGeneration.get', { groupId:'g-1',jobId: 'vjob_1' });
  expect(screen.getAllByText(/结果未知，可能已计费/).length).toBeGreaterThan(0);
  expect(within(detail).getByText(/远端任务：video_abc/)).toBeTruthy();
  expect(screen.getAllByText(/视频生成可能计费/).length).toBeGreaterThan(0);
  expect(within(detail).getByText(/事件记录（1）/)).toBeTruthy();
  expect(videoJobStatusLabel('cancel_requested')).toBe('已请求取消（尚未确认）');
  expect(videoJobStatusLabel('unknown')).toBe('结果未知，可能已计费');
  expect(videoJobTargetLabel({ provider_id: 'p', model: '', source: 'default' })).toBe('网关默认路由（不指定模型）');
});

it('未声明取消能力或明确不支持时不提供取消操作', async () => {
  for (const cancel of [undefined,{ok:false}]) {
    const unsupported = job({target:{...job().target,cancel}});
    const { client, request } = clientWith(method => method === 'videoGeneration.list' ? { jobs:[unsupported] } : { job:unsupported });
    render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1"/>);
    const detail = await detailOf();
    expect(detail.textContent).toContain('暂不支持取消，仍可能计费');
    expect(screen.queryByRole('button',{name:'请求取消'})).toBeNull();
    expect(request.mock.calls.map(call=>call[0])).not.toContain('videoGeneration.cancel');
    cleanup();
  }
});

it('取消请求只发一次，重新读取确认后才显示已取消', async () => {
  const active = job({target:{...job().target,cancel:{ok:true}}});
  let current = active;
  const {client,request} = clientWith(method => {
    if (method === 'videoGeneration.list') return {jobs:[current]};
    if (method === 'videoGeneration.cancel') {
      current = {...active,status:'cancel_requested',version:2,message:'等待确认'};
      return {job:current,message:'已请求取消，仍可能计费'};
    }
    return {job:current};
  });
  render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1"/>);
  const detail = await detailOf();
  fireEvent.click(screen.getByRole('button', {name:'请求取消'}));
  await waitFor(() => expect(screen.getByRole('status').textContent).toContain('仍可能计费'));
  expect(request).toHaveBeenCalledWith('videoGeneration.cancel', {groupId:'g-1',jobId:'vjob_1'});
  expect(within(detail).getByText(/已请求取消（尚未确认）/)).toBeTruthy();
  expect(within(detail).queryByText(/^已取消$/)).toBeNull();
  expect(screen.queryByRole('button',{name:'请求取消'})).toBeNull();
  current = {...active,status:'cancelled',version:3,terminal:true,message:'远端已确认取消'};
  fireEvent.click(screen.getByRole('button',{name:'刷新'}));
  expect(await within(detail).findByText(/^已取消$/)).toBeTruthy();
  expect(request.mock.calls.filter(call=>call[0]==='videoGeneration.cancel')).toHaveLength(1);
});

it('恢复只恢复原作业查询与取回，不重新生成', async () => {
  const { client, request } = clientWith((method) => {
    if (method === 'videoGeneration.list') return { jobs: [job()] };
    if (method === 'videoGeneration.get') return { job: job() };
    if (method === 'videoGeneration.resume') return {
      job: job(), resumed: { query: true, retrieve: false }, message: '已恢复对原作业的查询；不会重新提交生成。',
    };
    return {};
  });
  render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1" />);
  await detailOf();
  fireEvent.click(screen.getByRole('button', { name: '恢复查询/取回' }));
  await waitFor(() => expect(screen.getByRole('status').textContent)
    .toContain('已恢复对原作业的查询；不会重新提交生成。'));
  expect(request).toHaveBeenCalledWith('videoGeneration.resume', { groupId:'g-1',jobId: 'vjob_1' });
  expect(request.mock.calls.some(call => String(call[0]) === 'videoGeneration.cancel')).toBe(false);
});

it('核对附件调用 video.inspect/read；被拒绝时给可读提示，不假装成功', async () => {
  let denied = false;
  const { client, request } = clientWith((method) => {
    if (method === 'videoGeneration.list') return { jobs: [job({ status: 'ready', video: 'vid_done', terminal: true })] };
    if (method === 'videoGeneration.get') return { job: job({ status: 'ready', video: 'vid_done', terminal: true, message: '视频已取回并保存为本地视频附件。' }) };
    if (method === 'video.inspect') {
      if (denied) throw new Error('视频不存在或无权读取');
      return { videoId: 'vid_done', bytes: 1234, width: 640, height: 360, durationMs: 1500, mimeType: 'video/mp4', hasAudio: false };
    }
    if (method === 'video.read') return { data: 'AAAA', eof: false };
    return {};
  });
  render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1" />);
  const detail = await detailOf();
  expect(within(detail).getByText(/视频已取回并保存为本地视频附件/)).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: '核对附件' }));
  await waitFor(() => expect(screen.getByRole('status').textContent).toContain('已核对本地视频附件'));
  expect(request).toHaveBeenCalledWith('video.inspect', { videoId: 'vid_done' });
  expect(request).toHaveBeenCalledWith('video.read', { videoId: 'vid_done', offset: 0, length: 64 });
  expect(within(detail).getByText(/video\/mp4 · 1234 字节 · 640×360 · 1500 ms · 无音轨/)).toBeTruthy();
  denied = true;
  fireEvent.click(screen.getByRole('button', { name: '核对附件' }));
  await waitFor(() => expect(screen.getByRole('status').textContent)
    .toContain('暂时无法核对本地附件：视频不存在或无权读取。附件状态未知，不会重新生成。'));
  expect(screen.getByRole('status').textContent).not.toContain('已核对本地视频附件');
});

it('读取或取消失败给可读提示，不冒称成功；未配置时给出未设置指引且不发网络请求', async () => {
  const fetchSpy = vi.fn();
  vi.stubGlobal('fetch', fetchSpy);
  try {
    const failing = clientWith((method) => {
      if (method === 'videoGeneration.list') throw new Error('网络断开');
      return {};
    });
    render(<VideoGenerationJobs client={failing.client} groupId="g-1" />);
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('无法读取视频生成作业：网络断开');
    expect(alert.textContent).toContain('不会重新提交生成');
    expect(failing.request.mock.calls.map(call => call[0])).toEqual(['videoGeneration.list']);
    cleanup();
    const empty = clientWith((method) => method === 'videoGeneration.list' ? { jobs: [] } : {});
    render(<VideoGenerationJobs client={empty.client} groupId="g-1" />);
    await screen.findByText(/本群还没有生成过视频/);
    expect(screen.getByText(/未设置视频生成目标时不会开始生成/)).toBeTruthy();
    expect(fetchSpy).not.toHaveBeenCalled();
  } finally {
    vi.unstubAllGlobals();
  }
});

it('后台已停止时明确提示可查原视频，不显示仍在自动生成',async()=>{
  const stopped=job({watchStopped:true,message:'自动查询已停止，请查询原视频。'});
  const {client}=clientWith(m=>m==='videoGeneration.list'?{jobs:[stopped]}:{job:stopped});
  render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1"/>);
  const detail=await detailOf();
  expect(within(detail).getByText(/自动查询已停止/)).toBeTruthy();
  expect(within(detail).getByRole('button',{name:'恢复查询/取回'})).toBeTruthy();
  expect(screen.queryByText('已受理，生成中')).toBeNull();
});

it('群历史只更新在途作业，断线重连重新读回，终态后停止',async()=>{
  vi.useFakeTimers();
  try {
    let reconnect!:(s:'open')=>void;
    let offline=false;
    const done=job({status:'ready',terminal:true,video:'vid_x',publishedSeq:10});
    const active=job({id:'other',clientSendId:'s2'});
    const {client,request}=clientWith((method,params)=>{
      if (offline) throw new Error('offline');
      if(method==='videoGeneration.get') return {job:done};
      return {jobs:params.clientSendIds?[active]:[done,active]};
    });
    client.onStatus=f=>{ reconnect=f;return ()=>{}; };
    await act(async()=>{render(<VideoGenerationJobs client={client} groupId="g-1" jobId="vjob_1"/>);});
    await act(async()=>{await vi.advanceTimersByTimeAsync(5000);});
    expect(request).toHaveBeenLastCalledWith('videoGeneration.list',{groupId:'g-1',clientSendIds:['s2']});
    expect(request.mock.calls.filter(([m])=>m==='videoGeneration.get')).toHaveLength(1);
    offline=true;
    await act(async()=>{await vi.advanceTimersByTimeAsync(5000);});
    expect(screen.getByRole('alert').textContent).toContain('刷新原记录');
    offline=false;
    Object.assign(active,{status:'cancelled',terminal:true,version:2});
    await act(async()=>reconnect('open'));
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.getByText('已取消')).toBeTruthy();
    const count=request.mock.calls.length;
    await act(async()=>{await vi.advanceTimersByTimeAsync(10000);});
    expect(request.mock.calls).toHaveLength(count);
  } finally { vi.useRealTimers(); }
});
