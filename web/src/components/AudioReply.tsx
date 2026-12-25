import {useRef,useState,type ReactNode} from 'react';
import {Listen} from './ChatMarkdown';
import {MusicPanel} from './MusicPanel';
import type {CoreClient} from '../protocol';
import type {Info,VideoTarget} from './Video';

// Resolve the referenced public message even when its row has been paged out.
// Keep playback local to the clicked reply, never broadcast to other views.
export function AudioReply({client,groupId,memberId,children}:{client:CoreClient;groupId:string;memberId?:string;children:ReactNode}){
 const [selected,setSelected]=useState<VideoTarget>();
 const [error,fail]=useState('');
 const epoch=useRef(0);
 const close=()=>{epoch.current++;setSelected(undefined);fail('')};
 async function listen(button:HTMLButtonElement){
   close();
   const token=epoch.current;
   const all=Array.from(button.closest('.chat-markdown')!.querySelectorAll<HTMLButtonElement>('button[data-audio]'));
   const other=all.length===2?all.find(v=>v!==button):undefined;
   async function resolve(b:HTMLButtonElement){
     const {audio:id,ms,track,end}=b.dataset;
     const startMs=Number(ms);
     if(!id||!Number.isFinite(startMs)||!Number.isSafeInteger(Number(track)))throw Error();
     const info=await client.request<Info>('video.inspect',{videoId:id,groupId,...(memberId?{memberId}:{})});
     if(!info.messageSeq||info.videoId!==id||!info.hasAudio)throw Error();
     let duration=info.durationMs;
     if(!end||Number(end)>duration){
       const audio=await client.request<{tracks?:{track:number;endMs?:number}[]}>('audio.inspect',{audioId:id});
       duration=audio?.tracks?.find(t=>t.track===Number(track))?.endMs??duration;
     }
     const endMs=end?Number(end):Math.min(startMs+3000,duration);
     if(!info.messageSeq||info.videoId!==id||!info.hasAudio||!(startMs>=0&&startMs<endMs&&endMs<=duration+0.001))throw Error();
     return {id,startMs,endMs,track:Number(track)};
   }
   try{
     const [a,b]=await Promise.all([resolve(button),other?resolve(other).catch(()=>undefined):undefined]);
     if(epoch.current!==token)return;
     setSelected({target:'video',action:'clip',...a,otherId:b?.id,otherTrack:b?.track,otherStartMs:b?.startMs,otherEndMs:b?.endMs});
   }catch{if(epoch.current===token)fail('无法回听，请检查原消息和片段时间。')}
 }
 return <Listen.Provider value={listen}>{children}
   {error&&<span role="alert">{error}</span>}
   {selected&&<div className="my-2 rounded-lg border border-line p-2">
     <MusicPanel key={epoch.current} id={selected.id} client={client} command={selected} inline/>
     <button type="button" onClick={close}>收起试听</button>
   </div>}
 </Listen.Provider>
}
