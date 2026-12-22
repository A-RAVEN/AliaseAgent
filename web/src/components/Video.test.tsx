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

it('keeps audio playable without autoplay or frame extraction',async()=>{
 vi.stubGlobal('URL',{createObjectURL:()=> 'blob:audio',revokeObjectURL:vi.fn()});
 const request=vi.fn(async(method:string)=>method==='video.inspect'
 ?{mimeType:'audio/wav',filename:'piece.wav',bytes:1,durationMs:2000}
 :{data:'AA==',nextOffset:1});
 const view=render(<VideoPlayer client={{request} as unknown as CoreClient} id="vid_a"/>);
 await waitFor(()=>expect(view.container.querySelector('video')?.getAttribute('src')).toBe('blob:audio'));
 expect(view.container.querySelector('video')?.autoplay).toBe(false);
 expect(view.container.textContent).toContain('piece.wav');
 expect(request.mock.calls.some(([m])=>m==='video.overview')).toBe(false);
});

import { ChatMarkdown } from './ChatMarkdown';
it('回听引用保留轨号并定位原画面',async()=>{
 const create=vi.fn(()=> 'blob:source');
 vi.spyOn(URL,'createObjectURL').mockImplementation(create);
 vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 vi.spyOn(HTMLMediaElement.prototype,'pause').mockImplementation(()=>{});
 const request=vi.fn(async(m:string)=>m==='video.inspect'?{bytes:1,hasAudio:true,durationMs:1600}:m==='video.overview'?{images:['a']}:m==='audio.preview'?{wav:'YQ=='}:{data:'YQ==',nextOffset:1});
 const view=render(<><VideoPlayer client={{request} as unknown as CoreClient} id="vid_a"/><ChatMarkdown text="[回听](#audio=vid_a&t=550&track=1)"/></>);
 await view.findByAltText('视频封面');
 fireEvent.click(view.getByText('回听'));
 await view.findByLabelText('选中音轨试听');
 expect(request).toHaveBeenCalledWith('audio.preview',{audioId:'vid_a',startMs:550,endMs:1600,track:1});
 expect(view.container.querySelector('video')?.currentTime).toBe(.55);
});
