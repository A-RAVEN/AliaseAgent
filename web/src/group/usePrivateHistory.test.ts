// @vitest-environment jsdom
import { renderHook, waitFor } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { historyCapability } from '../chat/history';
import type { CoreClient } from '../protocol';
import { usePrivateHistory } from './usePrivateHistory';

it('bridges a long private gap after the original slice reached the beginning',async()=>{
  const page=(first:number,last:number)=>({
    messages:Array.from({length:last-first+1},(_,i)=>({id:String(first+i),seq:first+i,
      author:'member',sessionId:'group',visibility:'private-to-author'})),
    prevCursor:first===1?null:first,
  });
  const request=vi.fn().mockResolvedValueOnce(page(1,2)).mockResolvedValueOnce(page(33,62))
    .mockResolvedValueOnce(page(3,32)).mockResolvedValueOnce(page(1,2));
  const client={request} as unknown as CoreClient;
  historyCapability(client,true);
  const {result,rerender}=renderHook(version=>usePrivateHistory(client,'group','member',undefined,version),{initialProps:1});
  await waitFor(()=>expect(result.current.rows).toHaveLength(2));
  rerender(2);
  await waitFor(()=>expect(result.current.rows.map(m=>m.seq)).toEqual(Array.from({length:62},(_,i)=>i+1)));
  expect(result.current.cursor).toBeNull();
  expect(request).toHaveBeenCalledTimes(4);
});
