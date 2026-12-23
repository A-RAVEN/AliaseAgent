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
it('旧版按可读名称选取，取消另存不报错，交付前只加入草稿',async()=>{
 vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:mix');
 vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 vi.stubGlobal('showSaveFilePicker',vi.fn().mockRejectedValue(new DOMException('cancel','AbortError')));
 const sha256='039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81';
 const request=vi.fn(async(m:string,p:{version:string})=>{
   if(m==='audio.versions')return {versions:['new','old'].map((version,i)=>({version,durationMs:3900+i*100,createdAt:'2026-12-22'}))};
   return {version:p.version,report:{durationMs:4000},audioId:'id',offset:0,bytes:3,wav:'AQID',sha256,attachmentId:'vid_'+p.version};
 });
 const attach=vi.fn();
 const v=render(<MixPanel client={{request} as unknown as CoreClient} id="id" onAttach={attach}/>);
 expect(request).not.toHaveBeenCalled();
 fireEvent.click(v.getByText('我的混音'));
 await v.findByText(/第 1 版 · 4.00 秒/);
 fireEvent.change(v.getByLabelText('已保存版本'),{target:{value:'old'}});
 fireEvent.click(await v.findByText('下载 WAV'));
 await waitFor(()=>expect((v.getByText('加入草稿') as HTMLButtonElement).disabled).toBe(false));
 expect(v.queryByRole('alert')).toBeNull();
 fireEvent.click(v.getByText('加入草稿'));
 await waitFor(()=>expect(attach).toHaveBeenCalledWith('vid_old'));
 expect(request.mock.calls.map(([m])=>m)).not.toContain('group.send');
});
