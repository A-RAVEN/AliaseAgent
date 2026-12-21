import { it, expect, vi } from 'vitest';
import { historyCapability, historyReader } from './history';
import type { CoreClient } from '../protocol';

function mock(...pages:unknown[]) {
  const request=vi.fn(async()=>pages.shift());
  const client={request} as unknown as CoreClient;
  historyCapability(client,true);
  return {request,read:historyReader(client,true)};
}
it('joins UTF-8 byte pages and rejects changed or stuck chunks',async()=>{
  const first={jsonChunk:'"字',offset:0,nextOffset:4,totalBytes:5,version:'v1'};
  const last={...first,jsonChunk:'"',offset:4,nextOffset:null};
  expect(await mock(first,last).read('tool.detail')).toBe('字');
  for(const wrong of [{...last,version:'v2'},first,{...first,nextOffset:3}]){
    await expect(mock(first,wrong).read('tool.detail')).rejects.toThrow('分页');
  }
});
it('loads only the missing question for interleaved replies without advancing the cursor',async()=>{
  const {request,read}=mock({messages:[{seq:50,role:'user'},{seq:60,presentation:{questionSeq:4}},{seq:61,presentation:{questionSeq:50}}],prevCursor:50},
    {messages:[{seq:4,visibility:'public'}]});
  const page=await read<{messages:{seq:number}[];prevCursor:number}>('message.query',{sessionId:'a',pageSize:30});
  expect(page.messages.map(m=>m.seq)).toEqual([4,50,60,61]);
  expect(page.prevCursor).toBe(50);
  expect(request).toHaveBeenCalledTimes(2);
  expect(request).toHaveBeenLastCalledWith('message.query',expect.objectContaining({publicOnly:true,compact:true,before:5,omitActivity:true,pageSize:1}));
});
it('recovers old-core oversize pages without sending unsupported flags',async()=>{
  const request=vi.fn().mockRejectedValueOnce(new Error('response too large')).mockResolvedValueOnce({messages:[]});
  await historyReader({request} as unknown as CoreClient,true)('message.query',{pageSize:4});
  expect(request).toHaveBeenLastCalledWith('message.query',{pageSize:2,compact:true});
});
