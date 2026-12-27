// @vitest-environment jsdom
import {cleanup,fireEvent,render,screen,waitFor} from '@testing-library/react';
import {afterEach,expect,it,vi} from 'vitest';
import {History} from './History';
import {LegacyReview} from '../components/LegacyReview';
import type {CoreClient} from '../protocol';

afterEach(cleanup);
const client=(request:unknown)=>({request} as CoreClient);

it('详情按需读取，断点不妨碍查看其他完好原件，跨页字符和空格保持不变',async()=>{
  const source='记录  💡\r\n';
  const bytes=new TextEncoder().encode(source);
  const row={seq:4,kind:'request',bytes:bytes.length,sha256:'digest',attemptId:'another'};
  const request=vi.fn(async(_m:string,p:Record<string,unknown>)=>{
    if(!p.eventSeq)return {gap:'另一次请求缺失',unresolved:1,events:[row],nextCursor:null};
    const next=p.offset===0?9:null;
    const block=bytes.slice(Number(p.offset),next??undefined);
    return {events:[{...row,nextOffset:next,base64:btoa(String.fromCharCode(...block))}]};
  });
  render(<History client={client(request)} sessionId="g" memberId="a"/>);
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText('查看历次请求与工具记录'));
  expect(await screen.findByText('另一次请求缺失')).toBeTruthy();
  expect(screen.getByText(/还没有结果/)).toBeTruthy();
  fireEvent.click(screen.getByText(/发给模型的正文/));
  await waitFor(()=>expect(document.querySelector('pre')?.textContent).toBe(source));
  expect(request).toHaveBeenCalledTimes(3);
  expect(request.mock.calls.every(([m,p])=>m==='context.history' && p.memberId==='a' && p.sessionId==='g')).toBe(true);
});

it('旧会话预览无自动操作，文件有疑问时不提供确认按钮',async()=>{
  const request=vi.fn().mockResolvedValue({remaining:8,unverifiedFiles:1,inventoryReady:true});
  render(<LegacyReview client={client(request)} hasDraftImages={()=>false}/>);
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText('查看升级前的会话范围'));
  expect(await screen.findByText(/无法确认是否独占/)).toBeTruthy();
  expect(screen.queryByText('打开本机删除确认')).toBeNull();
  expect(request.mock.calls).toEqual([['context.legacy.preview',{}]]);
});

it('按发送和请求逐层选取，返回上层保留成员范围',async()=>{
  const request=vi.fn().mockResolvedValue({events:[{seq:3,clientSendId:'send',attemptId:'attempt',kind:'response',bytes:7}],nextCursor:null});
  render(<History client={client(request)} sessionId="g" memberId="a"/>);
  fireEvent.click(screen.getByText('查看历次请求与工具记录'));
  fireEvent.click(await screen.findByText('只看这次发送'));
  fireEvent.click(await screen.findByText('只看这次请求'));
  fireEvent.click(await screen.findByText('返回本次发送'));
  fireEvent.click(await screen.findByText('查看全部记录'));
  await screen.findByText('只看这次发送');
  const send={clientSendId:'send'};
  expect(request.mock.calls.map(([,p])=>p)).toEqual([{},send,{...send,attemptId:'attempt'},send,{}]
    .map(f=>({sessionId:'g',memberId:'a',cursor:0,...f})));
});

it('切换成员时关闭历史面板并清空发送和请求筛选',async()=>{
  const request=vi.fn().mockResolvedValue({events:[{seq:7,clientSendId:'send',attemptId:'attempt',kind:'request',bytes:2}],nextCursor:null});
  const api=client(request);
  const {rerender}=render(<History client={api} sessionId="g" memberId="a"/>);
  fireEvent.click(screen.getByText('查看历次请求与工具记录'));
  fireEvent.click(await screen.findByText('只看这次请求'));
  await screen.findByText('返回本次发送');
  rerender(<History client={api} sessionId="g" memberId="b"/>);
  expect(screen.queryByText('返回本次发送')).toBeNull();
  fireEvent.click(screen.getByText('查看历次请求与工具记录'));
  await screen.findByText('只看这次发送');
  expect(request.mock.calls.at(-1)?.[1]).toEqual({sessionId:'g',memberId:'b',cursor:0});
});

it('折叠或卸载时中止原件分页拉取，大二进制按片显示不一次展开',async()=>{
  let resolveSecond!: (v:unknown)=>void;
  const part1=new Uint8Array(12000).fill(0xff);
  const part2=new Uint8Array(12000).fill(0xfe);
  const b64=(u:Uint8Array)=>{let s='';for(const b of u) s+=String.fromCharCode(b);return btoa(s);};
  const row={seq:9,kind:'response',bytes:part1.length+part2.length,sha256:'bin',attemptId:'a1'};
  const request=vi.fn((_m:string,p:Record<string,unknown>)=>{
    if(!p.eventSeq) return Promise.resolve({events:[row],nextCursor:null});
    if(p.offset===0) return Promise.resolve({events:[{...row,nextOffset:part1.length,base64:b64(part1)}]});
    return new Promise(r=>{resolveSecond=r;});
  });
  // Collapse mid-pagination: resolving second page must not trigger a 3rd page request
  const {unmount}=render(<History client={client(request)} sessionId="g" memberId="removed-m"/>);
  fireEvent.click(screen.getByText('查看历次请求与工具记录'));
  const summary=await screen.findByText(/收到的响应片段/);
  fireEvent.click(summary);
  await waitFor(()=>expect(request).toHaveBeenCalledTimes(3));
  fireEvent.click(summary); // collapse <details>
  await waitFor(()=>expect(screen.queryByText('正在读取…')).toBeNull());
  resolveSecond({events:[{...row,nextOffset:part1.length+part2.length,base64:b64(part2)}]});
  await Promise.resolve();
  expect(request).toHaveBeenCalledTimes(3);
  unmount();

  // Re-render and complete binary load: initial hex preview is bounded to 16 KiB with load-more button
  const request2=vi.fn(async(_m:string,p:Record<string,unknown>)=>{
    if(!p.eventSeq) return {events:[row],nextCursor:null};
    if(p.offset===0) return {events:[{...row,nextOffset:part1.length,base64:b64(part1)}]};
    return {events:[{...row,nextOffset:null,base64:b64(part2)}]};
  });
  render(<History client={client(request2)} sessionId="g" memberId="removed-m"/>);
  fireEvent.click(screen.getByText('查看历次请求与工具记录'));
  fireEvent.click(await screen.findByText(/收到的响应片段/));
  expect(await screen.findByText(/已显示 16384 \/ 24000 字节/)).toBeTruthy();
  fireEvent.click(screen.getByText('继续显示更多字节'));
  await waitFor(()=>expect(screen.queryByText(/继续显示更多字节/)).toBeNull());
});
