import { useEffect, useRef, useState } from 'react';
import type { CoreClient } from '../protocol';
import type { VideoTarget } from './Video';

type Music={combined?:{repeatedCandidates:Music["repeatedCandidates"]};beatsMs?:number[];intervalMs:number|null;onsetsMs:number[];accentsMs:number[];levels:{rmsDb:number;stereo?:{rightMinusLeftDb:number}};
  regions:{startMs:number;endMs:number;intervalMs?:number}[];repeatedCandidates:{aMs:number;bMs:number;lengthMs:number}[];
  loop:{waveJump:number;tailPeak:number;offPulse?:boolean}};
type Reading={audioId:string;startMs:number;endMs:number;durationMs:number;nextMs?:number;music:Music;other?:Reading;comparison?:{aligned:{matchGainDb:number[]};original:{pitchDistance:number}}};
type Props={client:CoreClient;id:string;peers?:string[];command?:VideoTarget};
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
export function MusicPanel({client,id,peers,command}:Props){
 const [open,setOpen]=useState(!!command);
 const [other,setOther]=useState(command?.otherId??'');
 const [options,setOptions]=useState<Record<string,number[]|number>>(()=>Object.fromEntries(Object.entries(command??{}).filter(([,v])=>typeof v==='number'&&Number.isFinite(v))) as Record<string,number>);
 const [labels,setLabels]=useState<Record<string,string>>({});
 const [report,setReport]=useState<Reading>();
 const [error,setError]=useState('');
 const [pending,setPending]=useState(false);
 const [retry,setRetry]=useState(0);
 const [selection,setSelection]=useState([command?.startMs??0,command?.endMs??4000]);
 const [sources,setSources]=useState<{src:string;id:string;start:number;end:number;music:Music}[]>([]);
 const [side,setSide]=useState(0);
 const [match,setMatch]=useState(false);
 const element=useRef<HTMLVideoElement>(null);
 const switchTime=useRef({from:0,to:0,resume:false});
 const looping=useRef(false);
 const [loops,setLoops]=useState(0);
 const [position,setPosition]=useState(0);
 const [track,setTrack]=useState(command?.track??0);
 useEffect(()=>{
   if(!command||(command.mode&&command.mode!=="open"))return;
   setOpen(true);setOther(command.otherId??"");setTrack(command.track??0);
   setOptions(Object.fromEntries(Object.entries(command).filter(([,v])=>typeof v==="number")) as Record<string,number>);
 },[command]);
 const key=JSON.stringify(peers??[]);
 useEffect(()=>{
   if(!open)return;
   let live=true;
   for(const audioId of JSON.parse(key) as string[]){
     if(audioId!==id)void client.request<{filename?:string;hasAudio:boolean}>('video.inspect',{videoId:audioId}).then(v=>{
       if(live&&v.hasAudio)setLabels(prev=>({...prev,[audioId]:v.filename??'另一段录音'}));
     }).catch(()=>{});
   }
   return ()=>{live=false};
 },[key,id,client,open]);
 useEffect(()=>{
   if(!open)return;
   let live=true;
   setPending(true);setError('');setReport(undefined);setSources([]);setSide(0);setLoops(0);
   switchTime.current={from:0,to:command?.timeMs??0,resume:false};
   let finished=false;
   const requestId=crypto.randomUUID();
   const params={audioId:id,requestId,track,...options,...(other?{otherId:other}:{})};
   void client.request<Reading>(other?'music.compare':options.endMs?'music.section':'music.overview',params).then(r=>{
     if(!live)return;
     setReport(r);setSelection([r.startMs,options.endMs!=null?r.endMs:r.music.regions[0]?.endMs??r.endMs]);
   }).catch(e=>{if(live)setError(String(e))}).finally(()=>{finished=true;if(live)setPending(false)});
   return ()=>{live=false;if(!finished)void client.request('music.cancel',{audioId:id,requestId}).catch(()=>{})};
 },[client,id,open,other,options,retry,track]);
 useEffect(()=>{
   if(!report||!open)return;
   let live=true;
   const urls:string[]=[];
   const read=async(row:Reading)=>{
     const scale=(row.endMs-row.startMs)/(report.endMs-report.startMs);
     const startMs=row.startMs+(selection[0]-report.startMs)*scale;
     const endMs=Math.min(row.endMs,row.startMs+(selection[1]-report.startMs)*scale);
     const music=startMs===row.startMs&&endMs===row.endMs?row.music:
      (await client.request<Reading>('music.section',{audioId:row.audioId,startMs,endMs,track})).music;
     const data=await client.request<{wav:string;startMs:number;endMs:number}>('audio.preview',{audioId:row.audioId,startMs,endMs,track});
     if(!live)throw Error();
     const bytes=Uint8Array.from(atob(data.wav),s=>s.charCodeAt(0));
     const src=URL.createObjectURL(new Blob([bytes],{type:'audio/wav'}));urls.push(src);
     return {music,src,id:row.audioId,start:data.startMs,end:data.endMs};
   };
   setSources([]);setSide(0);setLoops(0);setError('');
   void Promise.all([read(report),...(report.other?[read(report.other)]:[])]).then(v=>{if(live)setSources(v)}).catch(e=>{if(live)setError(String(e))});
   return ()=>{live=false;urls.forEach(s=>URL.revokeObjectURL(s))};
 },[client,report,open,track,selection]);
 const source=sources[side];
 const gain=sources.length===2?Math.min(0,sources[1-side].music.levels.rmsDb-sources[side].music.levels.rmsDb):0;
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
   if(command)v.muted=true;
   v.currentTime=0;looping.current=true;setLoops(0);void v.play().catch(e=>setError('播放失败 '+e.name+'，请按播放键试听'));
 }
 useEffect(()=>{
   if(command?.mode==='switch')toggle();
   if(command?.mode==='match')setMatch(v=>!v);
   if(command?.mode==='loop')loop();
   if(command?.mode==='pause')element.current?.pause();
 },[command]);
 if(!open)return <button className="px-2 py-1 text-left text-xs text-sky-300" type="button" onClick={()=>setOpen(true)}>分析音乐</button>;
 const line=(r:Reading,name:string)=>{
   const m=r.music,delta=m.levels.stereo?.rightMinusLeftDb;
   return <p>{name} · {m.intervalMs?('约 '+Math.round(60000/m.intervalMs)+' 拍/分'):'未确定拍速'} · {delta==null?'无立体声差值':Math.abs(delta)<.1?'左右均衡':(delta>0?'右':'左')+'侧高 '+Math.abs(delta).toFixed(1)+' dB'} · {m.levels.rmsDb.toFixed(1)} dBFS</p>;
 };
 return <div className="flex max-h-music-preview max-w-full flex-col gap-2 overflow-y-auto rounded-lg bg-slate-900 p-3 text-sm text-white" style={{width:command?540:330}}>
   <div className="flex gap-3"><strong>音乐分析</strong>
    {!command&&<button type="button" className="ml-auto" onClick={()=>setOpen(false)}>收起</button>}</div>
   {!!Object.keys(labels).length&&<select className="bg-slate-800" aria-label="另一版" value={other} onChange={e=>setOther(e.target.value)}>
    <option value="">选择对照音频</option>{Object.entries(labels).map(([k,v])=><option key={k} value={k}>{v}</option>)}</select>}
   {pending&&<button type="button" onClick={()=>setOpen(false)}>正在分析 · 取消</button>}
   {error&&<p role="alert">{error} <button type="button" onClick={()=>setRetry(v=>v+1)}>重试</button></p>}
   {report&&<>
     {line(report,'A')}{report.other&&line(report.other,'B')}
     {report.comparison&&<p>音级分布差 {(report.comparison.original.pitchDistance*100).toFixed(1)}% · 音量匹配仅影响试听</p>}
     {(report.music.combined?.repeatedCandidates??report.music.repeatedCandidates).slice(0,2).map((r,i)=><p key={i}>相似乐句 {sec(r.aMs)} 与 {sec(r.bMs)} 秒 · 长 {sec(r.lengthMs)} 秒</p>)}
     <div className="flex flex-wrap gap-2">{report.music.regions.map(r=><button key={r.startMs} type="button" className="rounded bg-slate-700 p-1" onClick={()=>{switchTime.current={from:0,to:0,resume:false};setSelection([r.startMs,r.endMs])}}>{sec(r.startMs)}–{sec(r.endMs)} 秒</button>)}</div>
     <div className="flex flex-wrap gap-3 text-sky-300">
      <button type="button" onClick={()=>setOptions({startMs:selection[0],endMs:selection[1],...(sources[1]?{otherStartMs:sources[1].start,otherEndMs:sources[1].end}:{})})}>精读选段</button>
      {!!Object.keys(options).length&&<button type="button" onClick={()=>setOptions({})}>回到概览</button>}
      {report.nextMs!=null&&<button type="button" onClick={()=>setOptions({startMs:report.nextMs!,continueFromMs:options.continueFromMs??report.startMs})}>继续分析</button>}
     </div>
     {source&&<>
      <p>试听 {side?'B':'A'} · {sec(source.start)}–{sec(source.end)} 秒 {loops>0?' · 已播放 '+loops+' 遍':''}</p>
      <video controls playsInline ref={element} data-music-id={command?id:undefined} data-source-id={source.id} src={source.src}
        data-start={source.start} data-end={source.end} data-match={match} data-loops={loops}
        data-from={switchTime.current.from} data-to={switchTime.current.to}
        muted={!!command} preload="auto" className="h-14 w-full"
        onTimeUpdate={e=>setPosition(e.currentTarget.currentTime*1000)}
        onLoadedMetadata={e=>{const v=e.currentTarget;v.currentTime=switchTime.current.to/1000;if(switchTime.current.resume)void v.play().catch(e=>setError('播放失败 '+e.name+'，请按播放键试听'))}}
        onEnded={e=>{if(looping.current){setLoops(n=>n+1);if(loops===0){e.currentTarget.currentTime=0;void e.currentTarget.play()}else looping.current=false}}}/>
      <div className="flex flex-wrap gap-3 text-sky-300">
       {report.other&&<><button type="button" onClick={toggle}>切到 {side?'A':'B'}</button><label><input type="checkbox" checked={match} onChange={()=>setMatch(!match)}/> 匹配音量</label></>}
       <button type="button" onClick={loop}>循环两遍</button>
      </div>
      <details><summary>起音和循环风险</summary>
       <p>分析范围 {sec(source.start)}–{sec(source.end)} 秒，接缝跳变量 {source.music.loop.waveJump.toFixed(3)}，尾部峰值 {source.music.loop.tailPeak.toFixed(3)}{source.music.loop.offPulse?'，可能断拍':''}</p>
       {source.music.onsetsMs.filter(t=>t>=source.start&&t<source.end).map(t=><button key={t} type="button" className="mr-2" onClick={()=>{if(element.current)element.current.currentTime=(t-source.start)/1000}}>{sec(t)} 秒</button>)}
       {!other&&<button type="button" onClick={()=>{const t=source.start+position;const points=[...(source.music.beatsMs??source.music.onsetsMs)];if(!points.length)return;const near=points.reduce((a,b)=>Math.abs(t-a)<Math.abs(t-b)?a:b);setOptions({startMs:selection[0],endMs:selection[1],beatsMs:points.map(v=>v===near?t:v).sort((a,b)=>a-b)})}}>将最近拍点移到播放处</button>}
      </details>
     </>}
   </>}
 </div>
}
