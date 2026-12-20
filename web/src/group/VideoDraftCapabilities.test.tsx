// @vitest-environment jsdom
import { it, expect, vi } from 'vitest';
import { render, screen, act } from '@testing-library/react';
import type { CoreClient } from '../protocol';
import { VideoDraftCapabilities, videoMode } from './VideoDraftCapabilities';

const caps={native:true,images:true,frames:true,overview:false,proxy:false,inlineBytes:200};
it('按当前接口上限区分原片、画面、分析服务和未知能力',()=>{
  expect(videoMode(caps,200)).toBe('native');
  expect(videoMode(caps,201)).toBe('frames');
  expect(videoMode({...caps,images:false,proxy:true},201)).toBe('analysis');
  expect(videoMode({...caps,frames:false},201)).toBe('unavailable');
  expect(videoMode(caps,null)).toBe('unknown');
  expect(videoMode(null,1)).toBe('unknown');
});
it('切群后旧能力查询不能覆盖新视频的音轨与接收说明',async()=>{
  let resolve!:(c:typeof caps)=>void;
  const old=new Promise<typeof caps>(r=>{resolve=r});
  const request=vi.fn(async(method:string,p:{groupId:string;videoId:string})=>{
    if(method==='video.inspect')return {bytes:300,hasAudio:p.videoId==='a'};
    return p.groupId==='one'?old:caps;
  });
  const props={client:{request} as unknown as CoreClient,members:[{id:'A',name:'甲',template:'general'}]};
  const {rerender}=render(<VideoDraftCapabilities {...props} groupId="one" videoIds={['a']}/>);
  rerender(<VideoDraftCapabilities {...props} groupId="two" videoIds={['b']}/>);
  await screen.findByText('文件无音轨');
  await act(async()=>{resolve({...caps,inlineBytes:500});await old;});
  expect(screen.getByText(/抽帧只看画面/)).toBeTruthy();
  expect(screen.queryByText('文件含音轨')).toBeNull();
});

it('成员名和模板没变时仍按最新配置重新查询',async()=>{
  const request=vi.fn(async(method:string)=>method==='video.inspect'?{bytes:30}:caps);
  const client={request} as unknown as CoreClient;
  const card=(configRevision:number)=><VideoDraftCapabilities client={client} groupId="g"
    members={[{name:'成员',template:'general',id:'a',configRevision}]} videoIds={['v']}/>;
  const {rerender}=render(card(1));
  await screen.findByText(/原片可尝试/);
  rerender(card(2));
  await screen.findByText(/原片可尝试/);
  expect(request.mock.calls.filter(([method])=>method==='video.capability')).toHaveLength(2);
});
