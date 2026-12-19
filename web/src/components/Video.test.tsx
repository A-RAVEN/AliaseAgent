// @vitest-environment jsdom
import { cleanup, fireEvent, render, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { CoreClient } from '../protocol';
import { VideoPlayer, inspectVideo } from './Video';
import { normalizeToolCalls } from '../chat/model';
import { toolSummary } from './ToolCard';

it('keeps extraction, upload and rejection distinct in private video cards',()=>{
  const summary=(attempt?:object)=>toolSummary(normalizeToolCalls([{id:'a',name:'video_overview',videoRead:{mode:'overview',attempt}}])[0]);
  expect(summary()).toContain('已提取，未确认上传');
  expect(summary({uploaded:true,status:'failed'})).toContain('已上传，请求失败');
  expect(summary({uploaded:true,status:'completed'})).toContain('未读声音');
});

it('shows unavailable media instead of a substitute when reopening fails',async()=>{
  const client={request:vi.fn().mockRejectedValue(new Error('原视频已不可读'))} as unknown as CoreClient;
  const view=render(<VideoPlayer client={client} id="vid_gone"/>);
  expect((await view.findByRole('alert')).textContent).toContain('原视频已不可读');
  expect(view.container.querySelector('img')).toBeNull();
});

afterEach(()=>{cleanup();vi.restoreAllMocks();vi.unstubAllGlobals()});

it('CLI preview starts muted without DOM activation and reports seek completion only after the media event', async()=>{
  vi.stubGlobal('URL',{createObjectURL:()=> 'blob:video',revokeObjectURL:vi.fn()});
  const client={request:vi.fn(async(method:string)=>method==='video.inspect'?
    {bytes:1,durationMs:1500,width:20,height:20}:{data:'YQ==',nextOffset:1})} as unknown as CoreClient;
  const play=vi.spyOn(HTMLMediaElement.prototype,'play').mockImplementation(async function(this:HTMLMediaElement){
    if(!this.muted)throw new DOMException('gesture required','NotAllowedError');
  });
  vi.spyOn(HTMLMediaElement.prototype,'pause').mockImplementation(()=>{});
  const view=render(<VideoPlayer client={client} id="vid_a" command={{target:'video',id:'vid_a',action:'play'}}/>);
  const player=view.container.querySelector('video')!;
  Object.defineProperty(player,'getVideoPlaybackQuality',{value:()=>({totalVideoFrames:4})});
  await waitFor(()=>expect(player.src).toBe('blob:video'));
  fireEvent.loadedMetadata(player);
  expect(play).toHaveBeenCalledTimes(1);
  expect(player.muted).toBe(true);
  expect(inspectVideo('vid_b')).toEqual({matched:false});
  view.rerender(<VideoPlayer client={client} id="vid_a" command={{target:'video',id:'vid_a',action:'seek',timeMs:432}}/>);
  fireEvent.loadedMetadata(player);
  expect(inspectVideo('vid_a')).toMatchObject({seeked:false,timeMs:432});
  fireEvent.seeked(player);
  expect(inspectVideo('vid_a')).toMatchObject({seeked:true,decodedFrames:4});
});
