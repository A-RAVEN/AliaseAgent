import {it,expect,vi} from 'vitest';
import {loadSelection} from './audioSelection';
import type {CoreClient} from '../protocol';
const selection={audioId:'a',startMs:2000,endMs:3200,track:1};
import {previewPart as part} from './preview.fixture';
it('回听保持完整端点、连续采样与一个 WAV 头',async()=>{
  const request=vi.fn().mockResolvedValueOnce(part(2000,2500,true)).mockResolvedValueOnce(part(2500,3200,false));
  const r=await loadSelection({request} as unknown as CoreClient,selection,()=>true);
  expect(request.mock.calls[1][1]).toEqual({...selection,startMs:2500});
  const view=new DataView(await r.blob.arrayBuffer());
  expect(view.getUint32(40,true)).toBe(2400);
  for(let i=0;i<1200;i++)expect(view.getInt16(44+i*2,true)).toBe(i+2000);
  expect(r.end).toBe(3200);
});
it('中间断样、未到终点、取消不播放残段',async()=>{
  for(const last of [part(2501,3200,false),part(2500,3000,false)]){
    const request=vi.fn().mockResolvedValueOnce(part(2000,2500,true)).mockResolvedValueOnce(last);
    await expect(loadSelection({request} as unknown as CoreClient,selection,()=>true)).rejects.toThrow('2.500');
  }
  const request=vi.fn().mockResolvedValueOnce(part(2000,2500,true));
  await expect(loadSelection({request} as unknown as CoreClient,selection,()=>false)).rejects.toThrow('已取消');
  expect(request).toHaveBeenCalledTimes(1);
});
it('单页损坏或后续请求拒绝时报告中断位置',async()=>{
  for(const [request,pos] of [
    [vi.fn().mockResolvedValue({...part(2000,3200),wav:'YQ=='}),'2.000'],
    [vi.fn().mockResolvedValueOnce(part(2000,2500,true)).mockRejectedValueOnce(Error('断开')),'2.500']
  ] as const)await expect(loadSelection({request} as unknown as CoreClient,selection,()=>true)).rejects.toThrow(pos);
});
