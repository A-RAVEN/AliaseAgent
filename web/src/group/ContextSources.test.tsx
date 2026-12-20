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

it('晚到的甲成员状态不能替乙确认或覆盖乙的版本，预算不足保留旧版本和状态', async()=>{
  let resolve!:(value:unknown)=>void;
  const delayed = new Promise(done=>{resolve=done;});
  const selected = {...row, memberId:'b', version:0, retained:false};
  const request = vi.fn().mockReturnValueOnce(delayed).mockResolvedValueOnce(selected)
    .mockRejectedValueOnce(Object.assign(new Error('context_retention_budget'),{data:{excessTokens:20,releasableMessageIds:['previous']}}));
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
  expect(screen.queryByRole('button',{name:'解除保留'})).toBeNull();
  expect(screen.getByRole('button',{name:'保留'})).toBeTruthy();
  expect(screen.getByText(/其他 1 条/)).toBeTruthy();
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

it('其他客户端解除同一成员的保留后立即更新，忽略不同成员和迟到结果', async()=>{
  let notify!: Parameters<NonNullable<CoreClient['onEvent']>>[0];
  let finish!: (data:unknown)=>void;
  const wait = new Promise(resolve=>{finish=resolve;});
  const request=vi.fn().mockResolvedValueOnce({items:[row],sources:[]})
    .mockReturnValueOnce(wait).mockResolvedValueOnce({items:[],sources:[]});
  const off=vi.fn();
  const {unmount}=render(<ContextSources client={{...client(request),onEvent:fn=>{notify=fn;return off;}}}
    {...scope} loaded={new Set()} jump={vi.fn()}/>);
  await screen.findByText('解除保留');
  const event={...scope,type:'context.retention.changed',data:{}};
  act(()=>notify({...event,memberId:'b'}));
  expect(request).toHaveBeenCalledTimes(1);
  act(()=>notify(event));
  await act(async()=>notify(event));
  await act(async()=>{finish({items:[row],sources:[]});await wait;});
  expect(request).toHaveBeenCalledTimes(3);
  expect(screen.queryByText('解除保留')).toBeNull();
  unmount();
  expect(off).toHaveBeenCalledOnce();
});

it('保留原话时按参与身份显示原作者头像，同名重加不改变原图案',async()=>{
  const request=vi.fn().mockResolvedValue({...row,author:'应用外 · 主编',authorId:'old'});
  const avatars={old:{source:'identicon' as const,seed:'old-pattern',dataUrl:null},
    current:{source:'identicon' as const,seed:'new-pattern',dataUrl:null}};
  const {container}=render(<KeepMessage avatars={avatars} client={client(request)} {...scope} members={members} messageId="m" onClose={()=>{}}/>);
  await screen.findByText(row.text);
  expect(container.querySelector('[data-seed]')?.getAttribute('data-seed')).toBe('old-pattern');
});
