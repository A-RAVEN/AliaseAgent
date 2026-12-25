import { it, expect, vi } from 'vitest';
import { RefreshLane, SnapshotQueue } from './refresh';
import type { GroupMemberSummary, GroupViewResult } from '../protocol';
import type { MemberSnapshotState } from './model';

const member = (id: string): GroupMemberSummary => ({
  id, name:'同名', removedAt:null, template:'general', overrides:null, effective:{tools:['read_file']},
});
const view = (memberId:string, compactionWarning?:string):GroupViewResult =>
  ({memberId,groupId:'g',snapshot:null,compactionWarning});
function delayed<T>() {
  let resolve!:(value:T)=>void;
  let reject!:(error:Error)=>void;
  const promise = new Promise<T>((yes,no)=>{resolve=yes; reject=no;});
  return {promise,resolve,reject};
}
const flush = async () => { await new Promise(resolve=>setTimeout(resolve,0)); };

it('群级连续请求保留当前与尾次，两个阶段均能完成',async()=>{
  const lane=new RefreshLane();
  const first=delayed<boolean>();
  const run=vi.fn().mockReturnValueOnce(first.promise).mockResolvedValue(true);
  const a=lane.request(run);
  const more=Array.from({length:17},()=>lane.request(run));
  expect(run).toHaveBeenCalledTimes(1);
  first.resolve(false);
  expect(await a).toBe(false);
  expect((await Promise.all(more)).every(Boolean)).toBe(true);
  expect(run).toHaveBeenCalledTimes(2);
});

it('慢成员不挡尾项，同群复查和手工重试合并，失败只影响该项',async()=>{
  const slow=delayed<GroupViewResult>();
  const tail=delayed<GroupViewResult>();
  const read=vi.fn((id:string)=>Promise.resolve(view(id,'fresh')))
    .mockReturnValueOnce(slow.promise);
  let state:Record<string,MemberSnapshotState>={};
  const q=new SnapshotQueue('g',read,v=>{state=v;});
  const members=['a','b','c','d','e'].map(member);
  q.reconcile(members,true);
  await flush();
  expect(state.e.status).toBe('empty');
  expect(state.a.status).toBe('loading');
  read.mockReturnValueOnce(tail.promise);
  q.reconcile(members,true);
  q.retry('b');
  q.retry('b');
  expect(state.b.compactionWarning).toBe('fresh');
  tail.reject(new Error('not visible'));
  await flush();
  expect(state.b.compactionWarning).toBe('fresh');
  expect(read.mock.calls.filter(([id])=>id==='b')).toHaveLength(3);
  read.mockRejectedValueOnce(new Error('denied'));
  q.retry('e');
  await flush();
  expect(state.e).toEqual({status:'error',snapshot:null,error:'denied'});
  expect(state.c.compactionWarning).toBe('fresh');
  slow.resolve(view('a','first'));
  await flush();
  expect(state.a.compactionWarning).toBe('fresh');
  q.retry('e');
  await flush();
  expect(state.e.status).toBe('empty');
});

it('同名换版、撤权、移除、重连和切回时旧回包不回填',async()=>{
  const late=delayed<GroupViewResult>();
  const closed=delayed<GroupViewResult>();
  let state:Record<string,MemberSnapshotState>={};
  const read=vi.fn((id:string)=>Promise.resolve(view(id,'current'))).mockReturnValueOnce(late.promise);
  const q=new SnapshotQueue('g',read,v=>{state=v;});
  const a=member('a');
  q.reconcile([a,member('b')],true);
  await flush();
  q.reconcile([{...a,effective:{tools:[]}}],true);
  await flush();
  late.resolve(view('a','old'));
  await flush();
  expect(state.b).toBeUndefined();
  expect(state.a.compactionWarning).toBe('current');
  q.reconcile([{...a,removedAt:5}],false);
  expect(state.a.status).toBe('loading');
  read.mockReturnValueOnce(closed.promise);
  q.retry('a');
  q.close();
  const fresh=new SnapshotQueue('g',async id=>view(id,'new'),v=>{state=v;});
  fresh.reconcile([a],true);
  await flush();
  closed.resolve(view('a','old'));
  await flush();
  expect(state.a.compactionWarning).toBe('new');
});

it('新名单已移除成员且历史加载失败，不依赖第二次刷新完成历史快照',async()=>{
  const old=delayed<GroupViewResult>();
  const read=vi.fn((id:string)=>Promise.resolve(view(id,'只读历史'))).mockReturnValueOnce(old.promise);
  let state:Record<string,MemberSnapshotState>={};
  const q=new SnapshotQueue('g',read,v=>{state=v;});
  q.reconcile([member('a')],true);
  const group={members:[{...member('a'),removedAt:5}],busy:true,runningMemberIds:['a']};
  q.reconcile(group.members,true);
  await flush();
  expect(state.a.compactionWarning).toBe('只读历史');
  old.resolve(view('a','已过期'));
  await flush();
  expect(state.a.compactionWarning).toBe('只读历史');
});
