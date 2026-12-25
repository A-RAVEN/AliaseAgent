import {loadSelection} from './audioSelection';
import {useRef,useEffect,useState} from 'react';
import type {CoreClient} from '../protocol';
import type {VideoTarget} from './Video';
type Note={startMs:number;endMs:number;midi:number;original:number};
type Chord={root:number;quality?:string;mode?:string};
type Draft={version:string;startMs:number;endMs:number;nextMs?:number;score:{notes:Note[];harmony:{startMs:number;pitch:number[];chordCandidates:Chord[];keyCandidates:Chord[]}[]};
 other?:{score:{notes:Note[]}};comparison?:{intervals:number[];otherIntervals:number[];match?:{index:number;otherIndex:number;count:number;semitones:number}}};
const names=['C','C♯','D','D♯','E','F','F♯','G','G♯','A','A♯','B'];
const pitch=(m:number)=>names[m%12]+(Math.floor(m/12)-1);
const chord=(c:Chord)=>names[c.root]+((c.mode??c.quality)==='minor'?' 小调':' 大调');
const sec=(n:number)=>(n/1000).toFixed(2);

export function NotesPanel({client,id,command}:{client:CoreClient;id:string;command:VideoTarget}){
 const [data,show]=useState<Draft>();
 const [error,fail]=useState('');
 const [wav,play]=useState('');
 const epoch=useRef(0);
 useEffect(()=>()=>{if(wav)URL.revokeObjectURL(wav)},[wav]);
 const [retry,refresh]=useState(0);
 const {otherId,track=0,otherTrack=track,startMs,endMs,otherStartMs,otherEndMs}=command;
 useEffect(()=>{
   let live=true,done=false;
   fail('');show(undefined);play('');
   const requestId=crypto.randomUUID();
   void client.request<Draft>('music.notes',{audioId:id,track,startMs,endMs,otherId,otherTrack,otherStartMs,otherEndMs,requestId})
     .then(r=>{if(live)show(r)}).catch(e=>{if(live)fail(String(e))}).finally(()=>{done=true});
   return ()=>{epoch.current++;live=false;if(!done)void client.request('music.cancel',{audioId:id,requestId}).catch(()=>{})};
 },[command,retry,client,id]);
 async function listen(n:Note,b=false){
   fail('');play('');
   const token=++epoch.current;
   try{
     const audioId=b?otherId:id;
     if(!audioId)throw Error('未找到原件');
     const r=await loadSelection(client,{audioId,track:b?otherTrack:track,startMs:n.startMs,endMs:n.endMs},()=>token===epoch.current);
     if(token===epoch.current)play(URL.createObjectURL(r.blob));
   }catch(e){if(token===epoch.current)fail(String(e))}
 }
 const match=data?.comparison?.match;
 return <section className="max-h-[75vh] max-w-full overflow-auto p-3 text-sm">
   {error&&<p role="alert">{error} <button type="button" onClick={()=>refresh(x=>x+1)}>重试</button></p>}
   {wav&&<audio controls src={wav}/>}
   {data&&<>
    <p>旋律估计 · {sec(data.startMs)}–{sec(data.endMs)} 秒</p>
    {data.score.notes.map((n,i)=><button key={i} className="mr-3 text-sky-300" type="button" onClick={()=>void listen(n)}>{pitch(n.midi)} · {sec(n.startMs)} 秒</button>)}
    {data.score.harmony.map((h,i)=><div key={i}>
      <span>{sec(h.startMs)} 秒 · {[...h.chordCandidates,...h.keyCandidates].map(chord).join('、')||'和声不确定'}</span>
      <small className="block">音级相对强度 {h.pitch.map((x,i)=>x>0.01?names[i]+' '+Math.round(100*x)+'%':'').filter(Boolean).join(' · ')||'无'}</small>
    </div>)}
    {match&&<><p>相差 {match.semitones} 半音</p>
      {data.other?.score.notes.slice(match.otherIndex,match.otherIndex+match.count).map((b,i)=><div key={i}>
       <button type="button" onClick={()=>void listen(b,true)}>对照 {pitch(b.midi)} · {sec(b.startMs)} 秒</button>
       {i>0&&<span>音程 {data.comparison!.intervals[match.index+i-1]} / {data.comparison!.otherIntervals[match.otherIndex+i-1]} 半音</span>}
      </div>)}</>}
   </>}
 </section>
}
