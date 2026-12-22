// @vitest-environment jsdom
import {it,expect,vi,afterEach} from 'vitest';
import {render,cleanup,fireEvent,waitFor} from '@testing-library/react';
import type {CoreClient} from '../protocol';
import {MixPanel,mixState,cycle} from './MixPanel';
afterEach(()=>{cleanup();vi.restoreAllMocks();vi.unstubAllGlobals()});
it('预览连续三周期，计数按播放时钟',async()=>{
 const b=Uint8Array.from({length:50},(_,i)=>i);new DataView(b.buffer).setUint32(40,6,true);
 const blob=await cycle(new Blob([b]));
 const bytes=new Uint8Array(await blob.arrayBuffer());
 expect(Array.from(bytes.slice(44))).toEqual([...b.slice(44),...b.slice(44),...b.slice(44)]);
 expect(new DataView(bytes.buffer).getUint32(40,true)).toBe(18);
 const v=document.createElement('video');v.dataset.mixId='x';v.dataset.period='3900';document.body.appendChild(v);
 try{v.currentTime=7.7;expect(mixState('x')?.crossings).toBe(1);v.currentTime=7.9;expect(mixState('x')?.crossings).toBe(2)}finally{v.remove()}
});
it('同名片段按来源拼接，失败保留可编辑版本',async()=>{
 const request=vi.fn(async(m:string,p:{audioId:string})=>{
  if(m==='audio.versions')return {versions:[]};
  if(m==='audio.inspect')return {audioId:p.audioId,filename:'相同.wav',durationMs:4000,tracks:[{track:0,offsetUs:0,rate:44100,channels:2}]};
  throw Error('结束时间超出素材');
 });
 const v=render(<MixPanel client={{request} as unknown as CoreClient} id="first" peers={['second']}/>);
 fireEvent.click(v.getByText('剪辑混音'));
 await v.findByText(/2. 相同.wav/);
 fireEvent.change(v.getByLabelText('添加素材'),{target:{value:'second'}});
 fireEvent.click(v.getByText('接到末尾'));
 fireEvent.click(v.getByText('保存新版并试听'));
 await waitFor(()=>expect(request).toHaveBeenCalledWith('audio.edit',expect.objectContaining({sources:[{audioId:'first',track:0,first:0,end:176400},{audioId:'second',track:0,first:0,end:176400}],plan:{clips:[{},{offset:176400}]}})));
 await v.findByText(/结束时间超出素材/);
 expect(v.getByText('从混音移除')).toBeTruthy();
});it('从旧版本调整失败后折叠仍保留草稿，明确放弃才恢复',async()=>{
 vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:mix');vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 const data=Uint8Array.from([1,2,3]);
 const sha256=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',data.buffer)),n=>n.toString(16).padStart(2,'0')).join('');
 const request=vi.fn(async(m:string)=>{
  if(m==='audio.versions')return {versions:[{version:'v',durationMs:1000,createdAt:'2026-12-22'}]};
  if(m==='audio.inspect')return {audioId:'id',filename:'曲.wav',durationMs:4000,tracks:[{track:0,offsetUs:0,rate:44100,channels:2}]};
  if(m==='audio.preview')return {sources:[{audioId:'id',track:0,first:0,end:44100}],plan:{clips:[{}]},report:{rate:44100,channels:2,durationMs:1000,jump:0,tailRisk:[],rmsDb:-13},version:'v',audioId:'id',offset:0,bytes:3,wav:'AQID',sha256};
  throw Error('混音已取消');
 });
 const v=render(<MixPanel client={{request} as unknown as CoreClient} id="id" command={{target:'video',id:'id',action:'mix',version:'v'}}/>);
 await v.findByText('另存 WAV');
 fireEvent.change(v.getByLabelText(/音量/),{target:{value:'-6'}});
 fireEvent.click(v.getByText('保存新版并试听'));
 await v.findByText(/混音已取消/);
 fireEvent.click(v.getByText('收起剪辑'));fireEvent.click(v.getByText('剪辑混音'));
 await waitFor(()=>expect(request.mock.calls.filter(([m])=>m==='audio.preview').length).toBe(2));
 await v.findByText('另存 WAV');
 expect((v.getByLabelText(/音量/) as HTMLInputElement).value).toBe('-6');
 expect((v.getByLabelText('已保存版本') as HTMLSelectElement).disabled).toBe(true);
 fireEvent.click(v.getByText('放弃本次调整'));
 expect((v.getByLabelText(/音量/) as HTMLInputElement).value).toBe('0');
});
