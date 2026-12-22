// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { VideoProgress, useVideoProgress, type VideoSummary } from './videoProgress';
import { inspectEditor } from '../workspaceEditor';
import type { CoreClient, ConnectionStatus } from '../protocol';

afterEach(cleanup);
const base:VideoSummary = {id:'j',groupId:'g',member:'m',clientSendId:'s',status:'accepted',version:1,
  remote:'upstream',terminal:false,video:null,message:'',target:{provider_id:'p',source:'default',model:''}};

it('原处恢复只操作原作业，未知时不诱导重发，受限宽度允许折行',async()=>{
  const request=vi.fn(async()=>({job:base}));
  const client={request} as unknown as CoreClient;
  for(const job of [{...base,watchStopped:true},{...base,status:'retrieval_failed' as const}]){
    const update=vi.fn();
    const {unmount,container}=render(<div style={{width:240}}><VideoProgress job={job} client={client} update={update}/></div>);
    expect(container.querySelector('.flex-wrap')).toBeTruthy();
    fireEvent.click(screen.getByRole('button',{name:job.watchStopped?'继续查询':'重新取回'}));
    await waitFor(()=>expect(update).toHaveBeenCalledWith(base));
    expect(request).toHaveBeenLastCalledWith('videoGeneration.resume',{jobId:'j',groupId:'g',memberId:'m'});
    unmount();
  }
  render(<VideoProgress job={{...base,status:'unknown',remote:null}} client={client} update={vi.fn()}/>);
  expect(screen.getByRole('status').textContent).toContain('可能已计费');
  expect(screen.queryByRole('button')).toBeNull();
  expect(request).toHaveBeenCalledTimes(2);
});

it('切群和重连只读，忽略旧响应，查询失败保留最后状态',async()=>{
  let resolve!: (v:unknown)=>void;
  let reconnect!: (s:ConnectionStatus)=>void;
  const newer={...base,groupId:'g2',id:'j2',version:4,watchStopped:true};
  const request=vi.fn().mockImplementationOnce(()=>new Promise(r=>{resolve=r;}))
    .mockResolvedValueOnce({jobs:[newer]}).mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce({jobs:[{...newer,version:3}]}).mockResolvedValue({jobs:[{...newer,version:5,status:'ready'}]});
  const client={request,onStatus:(f:typeof reconnect)=>{reconnect=f;return ()=>{};}} as CoreClient;
  const {result,rerender}=renderHook((id:string)=>useVideoProgress(client,id,new Set(['s']),'',false,false),{initialProps:'g'});
  rerender('g2');
  await waitFor(()=>expect(result.current.bySend.get('s')).toEqual(newer));
  await act(async()=>resolve({jobs:[base]}));
  await act(async()=>reconnect('open'));
  expect(result.current.error).toBe(true);
  expect(result.current.bySend.get('s')).toEqual(newer);
  await act(async()=>result.current.refresh());
  expect(result.current.bySend.get('s')).toEqual(newer);
  await act(async()=>reconnect('open'));
  expect(result.current.bySend.get('s')?.version).toBe(5);
  expect(request.mock.calls.every(([m])=>m==='videoGeneration.list')).toBe(true);
});

it('定位不能误用相邻详情、折叠记录、遮挡窗口或隐藏节点，保留全局入口',()=>{
  const target={target:'videoGeneration',groupId:'g',jobId:'j'} as const;
  const {container}=render(<>
    <details open data-workspace-editor="videoGeneration" data-video-group="global" data-video-target="unset"/>
    <details><div data-workspace-editor="videoGeneration" data-video-group="g">
      <div data-video-job-detail="j" data-video-status="accepted"/>
    </div></details>
    <div data-workspace-editor="videoGeneration" data-video-group="g">
      <div data-video-job-id="j"/><div data-video-job-detail="j2"/>
    </div>
  </>);
  expect(inspectEditor({target:'videoGeneration'})).toMatchObject({matched:true,targetConfigured:false});
  expect(inspectEditor(target)).toEqual({matched:false});
  const hidden=container.querySelectorAll('details')[1];
  expect(hidden.open).toBe(false);
  hidden.open=true;
  expect(inspectEditor(target)).toMatchObject({matched:true,status:'accepted'});
  hidden.hidden=true;
  expect(inspectEditor(target)).toEqual({matched:false});
  hidden.hidden=false;
  const modal=document.createElement('dialog');
  modal.open=true;
  container.append(modal);
  expect(inspectEditor(target)).toEqual({matched:false});
});

it('折叠时说明服务拒绝，不显示原始诊断',()=>{
  render(<VideoProgress job={{...base,status:'failed',terminal:true,message:'远端拒绝提交 raw_detail'}}
    client={{request:vi.fn()} as CoreClient} update={vi.fn()}/>);
  expect(screen.getByRole('status').textContent).toContain('视频服务拒绝了这次请求');
  expect(screen.getByRole('status').textContent).not.toContain('raw_detail');
  expect(screen.queryByRole('button')).toBeNull();
});
