// @vitest-environment jsdom
import {previewPart} from '../components/preview.fixture';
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
import {AudioReply} from './AudioReply';
it('回听未挂载的历史消息，按原群、时间和轨道校验，拒绝无覆盖片段',async()=>{
 vi.spyOn(URL,'createObjectURL').mockImplementation(()=> 'blob:source');
 vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 vi.spyOn(HTMLMediaElement.prototype,'play').mockResolvedValue();
 const request=vi.fn(async(m:string)=>m==='video.inspect'?{videoId:'vid_a',hasAudio:true,messageSeq:15,durationMs:1600}:
   previewPart(550,1600));
 const view=render(<AudioReply client={{request} as unknown as CoreClient} groupId="g">
    <ChatMarkdown text="[回听](#audio=vid_a&t=550&track=1) [越界](#audio=vid_a&t=1600)"/>
 </AudioReply>);
 expect(request).not.toHaveBeenCalled();
 fireEvent.click(view.getByText('回听'));
 await view.findByText(/试听 A/);
 expect(request).toHaveBeenCalledWith('video.inspect',{videoId:'vid_a',groupId:'g'});
 expect(request).toHaveBeenCalledWith('audio.preview',{audioId:'vid_a',startMs:550,endMs:1600,track:1});
 fireEvent.click(view.getByText('越界'));
 await view.findByRole('alert');
 expect(view.queryByText('回听')).not.toBeNull();
 expect(view.container.querySelector('video')).toBeNull();
});

it('草稿、旧记录和视频只有原播放器，成品到达不打断输入，MIDI 只下载',async()=>{
 vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:test');
 vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 const play=vi.spyOn(HTMLMediaElement.prototype,'play').mockResolvedValue();
 const request=vi.fn(async(m:string,p:{videoId:string})=>{
   const id=p.videoId;
   if(m==='video.inspect')return {videoId:id,hasAudio:id!=='mid',musicAvailable:true,notesAvailable:true,editAvailable:true,
     filename:id+'.file',mimeType:id==='mid'?'audio/midi':id==='mp4'?'video/mp4':'audio/wav',
     bytes:1,durationMs:4000,outputVersion:['mid','wav'].includes(id)?'v':undefined};
   if(m==='video.overview')return {images:['a']};
   return {data:'AA==',nextOffset:1};
 });
 const client={request} as unknown as CoreClient;
 const remove=vi.fn();
 const original=<><input/><VideoPlayer client={client} id="voice"/><VideoPlayer client={client} id="draft" remove={remove}/>
  <VideoPlayer client={client} id="mp4"/></>;
 const v=render(<>{original}</>);
 const input=v.getByRole('textbox');input.focus();
 await v.findByText('voice.file');
 v.rerender(<>{original}<VideoPlayer client={client} id="mid"/><VideoPlayer client={client} id="wav"/></>);
 await v.findByText('下载 MIDI');await v.findByText('下载 WAV');
 expect(document.activeElement).toBe(input);
 expect(play).not.toHaveBeenCalled();
 expect(v.container.querySelectorAll('video')).toHaveLength(3);
 expect(v.container.querySelectorAll('dialog,details,select,[role=menu]')).toHaveLength(0);
 expect(v.queryByText(/分析音乐|查看音符|剪辑混音|定位声音|我的混音/)).toBeNull();
 expect(request.mock.calls.every(([m,p])=>m==='video.inspect'||m==='video.read'&&p.videoId!=='mid'||m==='video.overview'&&p.videoId==='mp4')).toBe(true);
 fireEvent.click(v.getByLabelText('移除音频'));
 await waitFor(()=>expect(remove).toHaveBeenCalledTimes(1));
});
it('同名双侧引用只在本条试听，第二轨有偏移时拒绝错位',async()=>{
 vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:test');
 vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 const play=vi.spyOn(HTMLMediaElement.prototype,'play').mockResolvedValue();
 let shifted=false;
 const request=vi.fn(async(m:string,p:{videoId:string;audioId:string;track:number;startMs:number;endMs:number})=>
   m==='video.inspect'?{messageSeq:34,videoId:p.videoId,hasAudio:true,filename:'same.wav',durationMs:5000}:
   {...previewPart(p.startMs,p.endMs,false,p.track),startMs:p.startMs+(shifted?125:0),rmsDb:-14});
 const client={request} as unknown as CoreClient;
 const pair=<AudioReply groupId="g" client={client}><ChatMarkdown text="[第一段](#audio=vid_one&t=500&track=1&end=1500) [第二段](#audio=vid_two&t=1000&track=0&end=3000)"/></AudioReply>;
 const v=render(<>{pair}{pair}</>);
 fireEvent.click(v.getAllByText('第一段')[1]);
 const toggle=await v.findByText('切到 B');
 expect(v.container.querySelectorAll('video')).toHaveLength(1);
 const el=v.container.querySelector('video')!;
 fireEvent.loadedMetadata(el);
 expect(play).toHaveBeenCalledTimes(1);
 el.currentTime=.5;fireEvent.click(toggle);fireEvent.loadedMetadata(el);
 expect(el.dataset.sourceId).toBe('vid_two');expect(el.currentTime).toBe(1);
 shifted=true;
 fireEvent.click(v.getAllByText('第一段')[1]);
 await v.findByRole('alert');
 expect(v.container.querySelector('video')).toBeNull();
});
