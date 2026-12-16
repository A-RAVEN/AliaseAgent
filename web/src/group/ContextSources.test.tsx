// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { ContextSources, KeepMessage } from './ContextSources';
import type { CoreClient, GroupMemberSummary } from '../protocol';

afterEach(cleanup);
const row = {messageId:'m', memberId:'a', seq:12, author:'甲', text:'保留这句话', version:2, contentVersion:'abc', retained:true, valid:true};
const scope = {sessionId:'s',memberId:'a'};
const members = [{id:'a',name:'甲'},{id:'b',name:'乙'}] as GroupMemberSummary[];
const client = (request:unknown) => ({request} as CoreClient);

it('晚到的甲成员状态不能替乙确认或覆盖乙的版本，预算不足也可以直接解除', async()=>{
  let resolve!:(value:unknown)=>void;
  const delayed = new Promise(done=>{resolve=done;});
  const selected = {...row, memberId:'b', version:0, retained:false};
  const request = vi.fn().mockReturnValueOnce(delayed).mockResolvedValueOnce(selected)
    .mockResolvedValueOnce({items:[{...selected, version:1,retained:true}],preview:[{excessTokens:20}]})
    .mockResolvedValueOnce({items:[]});
  const close=vi.fn();
  render(<KeepMessage client={client(request)} {...scope} members={members} messageId="m" onClose={close}/>);
  fireEvent.click(screen.getByText('乙'));
  await screen.findByText(row.text);
  await act(async()=>{resolve(row);await delayed;});
  expect(request.mock.calls.map(c=>c[0])).toEqual(['context.retention.get','context.retention.get']);
  fireEvent.click(screen.getByRole('button',{name:'保留'}));
  await screen.findByText(/超出 20 tokens/);
  expect(request).toHaveBeenCalledWith('context.retention.set',{sessionId:'s',memberId:'b',messageId:'m',expectedVersion:0,retained:true,contentVersion:'abc'});
  expect(close).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button',{name:'解除保留'}));
  await waitFor(()=>expect(close).toHaveBeenCalledOnce());
  expect(request).toHaveBeenLastCalledWith('context.retention.set',{sessionId:'s',memberId:'b',messageId:'m',expectedVersion:1,retained:false});
});

it('只在展开后读取，翻页重验失败就清除原文，解除后从新列表移除', async()=>{
  const source={sourceRef:'r',level:2,startSeq:4,endSeq:20,summary:'历史决定'};
  const request=vi.fn().mockResolvedValueOnce({items:[row],sources:[source]})
    .mockResolvedValueOnce({items:[{...row,text:'历史原文'}],nextCursor:'q'})
    .mockRejectedValueOnce(new Error('来源过期'))
    .mockResolvedValueOnce({items:[]}).mockResolvedValueOnce({items:[],sources:[]});
  const jump=vi.fn();
  render(<ContextSources client={client(request)} {...scope} loaded={new Set([12])} jump={jump}/>);
  fireEvent.click(await screen.findByText('定位'));
  expect(jump).toHaveBeenCalledWith(12);
  expect(request).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByText(/历史决定/));
  await screen.findByText('历史原文');
  fireEvent.click(screen.getByText('下一页原文'));
  await screen.findByText('来源过期');
  expect(request).toHaveBeenLastCalledWith('context.source.read',{...scope,sourceRef:'r',cursor:'q'});
  expect(screen.queryByText('历史原文')).toBeNull();
  fireEvent.click(screen.getByText('解除保留'));
  await waitFor(()=>expect(screen.queryByText(row.text)).toBeNull());
  expect(request).toHaveBeenCalledWith('context.retention.set',{...scope,messageId:'m',expectedVersion:2,retained:false});
});
