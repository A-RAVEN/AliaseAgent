import { useEffect, useRef, useState } from 'react';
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
  const ticket=useRef<symbol|null>(null);
  const current=slice.key===key?slice:{key,rows:[]};
  const load=async(before?:number)=>{
    if(!enabled || ticket.current) return;
    const task=Symbol();
    ticket.current=task;
    setSlice({...current,busy:true,error:undefined});
    try {
      const reader=historyReader(client);
      const params={sessionId:id,privateMemberId:member};
      const part=await reader<{prevCursor:number|null;messages:Message[]}>('message.query',
        {...params,pageSize:30,...(before ? {before}:{anchor:'tail'})});
      if(task!==ticket.current) return;
      if(before && part.prevCursor!=null && part.prevCursor>=before) throw new Error('读取位置没有前进');
      const incoming=[...part.messages];
      const latest=before?current.latest:(incoming.at(-1)?.seq??current.latest);
      let boundary=part.prevCursor;
      // Sparse jumps do not establish continuity. Join a refreshed tail back
      // to the last contiguous high-water mark even after reaching the start.
      while(!before && current.latest!=null && boundary!=null && boundary>current.latest) {
        const older=await reader<{prevCursor:number|null;messages:Message[]}>('message.query',
          {...params,before:boundary,pageSize:30});
        if(task!==ticket.current) return;
        if(older.prevCursor!=null && older.prevCursor>=boundary) throw new Error('读取位置没有前进');
        incoming.push(...older.messages);
        boundary=older.prevCursor;
      }
      if(seq && !before && !incoming.some(m=>m.seq===seq)){
        const one=await reader<{messages:Message[]}>('message.query',{...params,before:seq+1,pageSize:1});
        incoming.push(...one.messages.filter(m=>m.seq===seq));
      }
      if(task!==ticket.current) return;
      if(incoming.some(m=>m.author!==member || m.sessionId!==id || m.visibility!=='private-to-author'))
        throw new Error('成员记录归属不符');
      const cursor=before || current.cursor===undefined || boundary===null ? boundary :
        current.cursor===null? null:Math.min(current.cursor,boundary);
      setSlice({key,cursor,latest,rows:mergeLatest(current.rows,incoming) as Message[]});
    }catch(e){
      if(ticket.current===task)setSlice({...current,error:String(e),busy:false,retryBefore:before});
    }finally{
      if(ticket.current===task)ticket.current=null;
    }
  };
  useEffect(()=>{
    if(enabled)void load();
    return ()=>{ticket.current=null;};
  },[client,key,enabled,seq,revision]);
  return {...current,enabled,more:()=>void load(current.error?current.retryBefore:current.cursor??undefined)};
}
