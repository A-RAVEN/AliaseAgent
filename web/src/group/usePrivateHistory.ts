import { useCallback, useEffect, useRef, useState } from 'react';
import type { CoreClient, Message } from '../protocol';
import { hasHistoryPages, historyReader } from '../chat/history';
import { mergeLatest } from '../chat/paging';

interface Slice {
  key:string;
  rows:Message[];
  cursor?:number|null;
  busy?:boolean;
  error?:string;
  retryBefore?:number;
  latest?:number;
}

export function usePrivateHistory(client:CoreClient,id:string,member:string|null,seq?:number,revision?:unknown){
  const key=JSON.stringify([id,member]);
  const enabled=!!member && hasHistoryPages(client);
  const [slice,setSlice]=useState<Slice>({key,rows:[]});
  const sliceRef=useRef<Slice>(slice);
  const current=slice.key===key?slice:{key,rows:[]};
  if(sliceRef.current.key!==key) sliceRef.current=current;
  const ticket=useRef<{ id: symbol; mode: 'tail' | 'older' } | null>(null);
  const pendingTailRefresh=useRef(false);
  const [tailTrigger,setTailTrigger]=useState(0);

  const commit=useCallback((next:Slice)=>{
    sliceRef.current=next;
    setSlice(next);
  },[]);

  const load=useCallback(async(before?:number)=>{
    if(!enabled) return;
    if(ticket.current){
      // Never cancel an active older-page pagination request because of an
      // unrelated group revision; queue a follow-up tail refresh instead.
      if(!before) pendingTailRefresh.current=true;
      return;
    }
    const mode:'tail'|'older'=before?'older':'tail';
    const task=Symbol();
    ticket.current={id:task,mode};
    const base=sliceRef.current.key===key?sliceRef.current:{key,rows:[]};
    commit({...base,busy:true,error:undefined});
    try {
      const reader=historyReader(client);
      const params={sessionId:id,privateMemberId:member};
      const part=await reader<{prevCursor:number|null;messages:Message[]}>('message.query',
        {...params,pageSize:30,...(before ? {before}:{anchor:'tail'})});
      if(ticket.current?.id!==task) return;
      if(before && part.prevCursor!=null && part.prevCursor>=before) throw new Error('读取位置没有前进');
      const live=sliceRef.current.key===key?sliceRef.current:{key,rows:[]};
      const incoming=[...part.messages];
      const latest=before?live.latest:(incoming.at(-1)?.seq??live.latest);
      let boundary=part.prevCursor;
      // Sparse jumps do not establish continuity. Join a refreshed tail back
      // to the last contiguous high-water mark even after reaching the start.
      while(!before && live.latest!=null && boundary!=null && boundary>live.latest) {
        const older=await reader<{prevCursor:number|null;messages:Message[]}>('message.query',
          {...params,before:boundary,pageSize:30});
        if(ticket.current?.id!==task) return;
        if(older.prevCursor!=null && older.prevCursor>=boundary) throw new Error('读取位置没有前进');
        incoming.push(...older.messages);
        boundary=older.prevCursor;
      }
      if(seq && !before && !incoming.some(m=>m.seq===seq)){
        const one=await reader<{messages:Message[]}>('message.query',{...params,before:seq+1,pageSize:1});
        incoming.push(...one.messages.filter(m=>m.seq===seq));
      }
      if(ticket.current?.id!==task) return;
      if(incoming.some(m=>m.author!==member || m.sessionId!==id || m.visibility!=='private-to-author'))
        throw new Error('成员记录归属不符');
      const cursor=before || live.cursor===undefined || boundary===null ? boundary :
        live.cursor===null? null:Math.min(live.cursor,boundary);
      commit({key,cursor,latest,rows:mergeLatest(live.rows,incoming) as Message[],busy:false});
    }catch(e){
      if(ticket.current?.id===task){
        const live=sliceRef.current.key===key?sliceRef.current:{key,rows:[]};
        commit({...live,error:String(e),busy:false,retryBefore:before});
      }
    }finally{
      if(ticket.current?.id===task){
        ticket.current=null;
        if(pendingTailRefresh.current){
          pendingTailRefresh.current=false;
          setTailTrigger(n=>n+1);
        }
      }
    }
  },[client,id,member,key,enabled,seq,commit]);

  // Cancel in-flight pagination ONLY on group/member/client switch or unmount.
  useEffect(()=>{
    pendingTailRefresh.current=false;
    return ()=>{
      ticket.current=null;
      pendingTailRefresh.current=false;
    };
  },[client,key,enabled]);

  // Tail refresh on mount, revision/seq change, or deferred post-pagination trigger.
  useEffect(()=>{
    if(enabled) void load();
  },[enabled,load,revision,tailTrigger]);

  return {...current,enabled,more:()=>void load(current.error?current.retryBefore:current.cursor??undefined)};
}
