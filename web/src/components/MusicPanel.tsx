import { useEffect, useRef, useState } from 'react';
import type { CoreClient } from '../protocol';
import type { VideoTarget } from './Video';

type Music={combined?:{repeatedCandidates:Music["repeatedCandidates"]};beatsMs?:number[];intervalMs:number|null;onsetsMs:number[];accentsMs:number[];levels:{rmsDb:number;stereo?:{rightMinusLeftDb:number}};
  regions:{startMs:number;endMs:number;intervalMs?:number}[];repeatedCandidates:{aMs:number;bMs:number;lengthMs:number}[];
  loop:{waveJump:number;tailPeak:number;offPulse?:boolean}};
type Reading={audioId:string;startMs:number;endMs:number;durationMs:number;nextMs?:number;music:Music;other?:Reading;comparison?:{aligned:{matchGainDb:number[]};original:{pitchDistance:number}}};
const sec=(t:number)=>(t/1000).toFixed(2);
export const phase=(t:number,a:number,b:number)=>a>0?Math.min(1,Math.max(0,t/a))*b:0;
export function musicState(id:string){
 const player=Array.from(document.querySelectorAll<HTMLVideoElement>('video[data-music-id]')).find(v=>v.dataset.musicId===id);
 if(!player)return;
 const d=player.dataset;
 return {matched:true,videoId:id,sourceId:d.sourceId,timeMs:player.currentTime*1000,
   durationMs:Number.isFinite(player.duration)?player.duration*1000:0,readyState:player.readyState,paused:player.paused,muted:player.muted,
   rangeStartMs:Number(d.start),rangeEndMs:Number(d.end),switchFromMs:Number(d.from??0),switchToMs:Number(d.to??0),
   loops:Number(d.loops??0),matchedVolume:d.match==='true',failed:!!player.error};
}
// Only mounted for an explicit request to hear a result.
export function MusicPanel({client,id,command,inline=false}:{client:CoreClient;id:string;command:VideoTarget;inline?:boolean}){
 const [error,setError]=useState('');
 const [retry,setRetry]=useState(0);
 const [sources,setSources]=useState<{src:string;id:string;start:number;end:number;rms:number}[]>([]);
 const [side,setSide]=useState(0);
 const [match,setMatch]=useState(false);
 const element=useRef<HTMLVideoElement>(null);
 const switchTime=useRef({from:0,to:0,resume:false});
 const looping=useRef(false);
 const [loops,setLoops]=useState(0);
 const [selection,setSelection]=useState(command);
 useEffect(()=>{
   if(!command.mode||command.mode==="open")setSelection(command);
 },[command]);
 useEffect(()=>{
   let live=true;
   const urls:string[]=[];
   const requestId=crypto.randomUUID();
   let pending=false;
   setError('');setSources([]);setSide(0);setLoops(0);setMatch(false);looping.current=false;
   switchTime.current={from:0,to:selection.timeMs??0,resume:inline||selection.action==='clip'};
   async function load(){
     const {otherId,track=0,otherTrack=0,startMs,endMs,otherStartMs,otherEndMs}=selection;
     const range={audioId:id,requestId,track,startMs,endMs,otherId,otherTrack,otherStartMs,otherEndMs};
     type Segment={audioId:string;startMs:number;endMs:number;music?:Music};
     let rows:Segment[];
     if(selection.action==='clip'){
       rows=[{audioId:id,startMs:startMs??0,endMs:endMs!}];
       if(otherId)rows.push({audioId:otherId,startMs:otherStartMs??0,endMs:otherEndMs!});
     }else{
       pending=true;
       const report=await client.request<Reading>(otherId?'music.compare':endMs?'music.section':'music.overview',range);
       pending=false;
       if(!live)return;
       rows=[report,...(report.other?[report.other]:[])];
       if(report.audioId!==id||report.other?.audioId!==otherId)throw Error('原片已变化');
     }
     const clips=await Promise.all(rows.map(async (row,i)=>{
       const at=i?otherTrack:track;
       const data=await client.request<{wav:string;startMs:number;endMs:number;samplePrecisionMs?:number;rmsDb?:number;track?:{track:number}}>('audio.preview',
         {audioId:row.audioId,startMs:row.startMs,endMs:row.endMs,track:at});
       if(!live)throw Error();
       if((data.track&&data.track.track!==at)||Math.abs(data.startMs-row.startMs)>(data.samplePrecisionMs??1)
         ||Math.abs(data.endMs-row.endMs)>(data.samplePrecisionMs??1))throw Error('选段不在此音轨内');
       const src=URL.createObjectURL(new Blob([Uint8Array.from(atob(data.wav),s=>s.charCodeAt(0))],{type:'audio/wav'}));
       urls.push(src);
       return {src,id:row.audioId,start:data.startMs,end:data.endMs,rms:data.rmsDb??row.music?.levels.rmsDb??0};
     }));
     if(live)setSources(clips);
   }
   void load().catch(e=>{if(live)setError('无法回听此片段，请检查音轨和原件。'+String(e))});
   return ()=>{live=false;for(const url of urls)URL.revokeObjectURL(url);
     if(pending)void client.request('music.cancel',{audioId:id,requestId}).catch(()=>{})};
 },[client,id,selection,retry,inline]);
 const source=sources[side];
 const gain=sources.length===2?Math.min(0,sources[1-side].rms-sources[side].rms):0;
 useEffect(()=>{if(element.current)element.current.volume=match?10**(gain/20):1},[match,gain,source]);
 function toggle(){
   const v=element.current;
   if(!v||sources.length!==2)return;
   const b=sources[1-side];
   const from=v.currentTime*1000;
   switchTime.current={from,to:phase(from,source.end-source.start,b.end-b.start),resume:!v.paused};
   looping.current=false;setLoops(0);setSide(1-side);
 }
 function loop(){
   const v=element.current;
   if(!v)return;
   if(!inline)v.muted=true;
   v.currentTime=0;looping.current=true;setLoops(0);void v.play().catch(e=>setError('播放失败 '+e.name+'，请按播放键试听'));
 }
 useEffect(()=>{
   if(command?.mode==='switch')toggle();
   if(command?.mode==='match')setMatch(v=>!v);
   if(command?.mode==='loop')loop();
   if(command?.mode==='pause')element.current?.pause();
 },[command]);
 return <div className="my-1 max-w-full text-sm">
   {error?<p role="alert">{error} <button type="button" onClick={()=>setRetry(v=>v+1)}>重试</button></p>:!source?'正在准备试听…':null}
   {source&&<>
      <p>试听 {side?'B':'A'} · {sec(source.start)}–{sec(source.end)} 秒 {loops>0?' · 已播放 '+loops+' 遍':''}</p>
      <video controls playsInline ref={element} data-music-id={inline?undefined:id} data-source-id={source.id} src={source.src}
        data-start={source.start} data-end={source.end} data-match={match} data-loops={loops}
        data-from={switchTime.current.from} data-to={switchTime.current.to}
        muted={!inline} preload="auto" className="h-14 w-80 max-w-full"

        onLoadedMetadata={e=>{const v=e.currentTarget;v.currentTime=switchTime.current.to/1000;if(switchTime.current.resume)void v.play().catch(e=>setError('播放失败 '+e.name+'，请按播放键试听'))}}
        onEnded={e=>{if(looping.current){setLoops(n=>n+1);if(loops===0){e.currentTarget.currentTime=0;void e.currentTarget.play()}else looping.current=false}}}/>
      <div className="flex flex-wrap gap-3 text-sky-300">
       {sources.length===2&&<><button type="button" onClick={toggle}>切到 {side?'A':'B'}</button><label><input type="checkbox" checked={match} onChange={()=>setMatch(!match)}/> 匹配音量</label></>}
       <button type="button" onClick={loop}>循环两遍</button>
      </div>
    </>}
 </div>
}
