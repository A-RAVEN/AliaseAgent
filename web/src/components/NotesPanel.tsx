import {useEffect,useState} from 'react';
import type {CoreClient} from '../protocol';
import type {VideoTarget} from './Video';
type Note={startMs:number;endMs:number;midi:number;original:number};
type Chord={root:number;quality?:string;mode?:string};
type Draft={version:string;startMs:number;endMs:number;nextMs?:number;score:{notes:Note[];harmony:{startMs:number;pitch:number[];chordCandidates:Chord[];keyCandidates:Chord[]}[]};
 other?:{score:{notes:Note[]}};comparison?:{intervals:number[];otherIntervals:number[];match?:{index:number;otherIndex:number;count:number;semitones:number}}};
type Engines=Record<string,{ready:boolean;reason?:string;candidates?:{candidate:string;audition:boolean;startMs:number;confidence:number}[]}>;
type Edit={index:number;midi:number};
const names=['C','C♯','D','D♯','E','F','F♯','G','G♯','A','A♯','B'];
const pitch=(m:number)=>names[m%12]+(Math.floor(m/12)-1);
const chord=(c:Chord)=>names[c.root]+((c.mode??c.quality)==='minor'?' 小调':' 大调');
const sec=(n:number)=>(n/1000).toFixed(2);
const labels:Record<string,string>={stems:'分轨',polyphony:'多声部',instruments:'乐器',style:'风格'};
function Range({client,id,start,end,track,update}:{client:CoreClient;id:string;start:number;end?:number;track:number;update:(a:number,z:number,t:number)=>void}){
 const [info,setInfo]=useState<{durationMs:number;tracks:{track:number;layout:string}[]}>();
 useEffect(()=>{let live=true;void client.request<typeof info>('audio.inspect',{audioId:id}).then(v=>{if(live&&v?.tracks)setInfo(v)}).catch(()=>{});return ()=>{live=false}},[client,id]);
 if(!info)return null;
 const z=end??info.durationMs;
 return <div>
 {info.tracks.length>1&&<select className="bg-slate-800" aria-label="选取音轨" onChange={e=>update(start,z,+e.target.value)} value={track}>{info.tracks.map(t=><option key={t.track} value={t.track}>音轨 {t.track+1} · {t.layout}</option>)}</select>}
 <label>从 {sec(start)} 秒 <input type="range" max={Math.max(0,z-1)} value={start} onChange={e=>update(+e.target.value,z,track)}/></label>
 <label>到 {sec(z)} 秒 <input type="range" min={start+1} max={info.durationMs} value={z} onChange={e=>update(start,+e.target.value,track)}/></label>
 </div>
}
export function NotesPanel({client,id,command,seek,peers}:{client:CoreClient;id:string;command?:VideoTarget;seek:(ms:number,track:number)=>void;peers?:string[]}){
 const [open,setOpen]=useState(!!command);
 const [start,setStart]=useState(command?.startMs??0);
 const [end,setEnd]=useState(command?.endMs);
 const [right,setRight]=useState({otherTrack:command?.otherTrack??0,otherStartMs:command?.otherStartMs??0,otherEndMs:command?.otherEndMs});
 const [track,setTrack]=useState(command?.track??0);
 const [other,setOther]=useState(command?.otherId??'');
 const [sources,setSources]=useState<Record<string,string>>({});
 const [versions,setVersions]=useState<Edit[][]>([[]]);
 const [error,setError]=useState('');
 const [reload,retry]=useState(0);
 const [data,setData]=useState<Draft>();
 const [selected,select]=useState(0);
 const [engines,setEngines]=useState<Engines>();
 const [stem,setStem]=useState('');
 const edits=versions[versions.length-1];
 const key=JSON.stringify(peers??[]);
 const args={audioId:id,startMs:start,endMs:end,track,edits,otherId:other||undefined,...right};
 const token=JSON.stringify(args);
 useEffect(()=>{
   if(!open)return;
   let live=true;
   for(const videoId of JSON.parse(key) as string[])if(videoId!==id)void client.request<{hasAudio:boolean;filename:string}>('video.inspect',{videoId}).then(v=>{
    if(live&&v.hasAudio)setSources(old=>({...old,[videoId]:v.filename}));
   }).catch(()=>{});
   return ()=>{live=false};
 },[client,key,id,open]);
 useEffect(()=>{
   if(!open)return;
   let live=true,done=false;
   const requestId=crypto.randomUUID();
   setData(undefined);setEngines(undefined);setStem('');setError('');
   void client.request<Draft>('music.notes',{...JSON.parse(token),requestId}).then(v=>{if(live)setData(v)}).catch(e=>{if(live)setError(String(e))}).finally(()=>{done=true});
   return ()=>{live=false;if(!done)void client.request('music.cancel',{audioId:id,requestId}).catch(()=>{})};
 },[client,id,token,open,reload]);
 const note=data?.score.notes[selected];
 const change=(delta:number)=>{
   if(note)setVersions([...versions,[...edits.filter(e=>e.index!==selected),{index:selected,midi:note.midi+delta}]]);
 };
 const reset=()=>{setVersions([[]]);select(0)};
 const match=data?.comparison?.match;
 const [asset,setAsset]=useState<{key:string;midi?:string;parts?:Engines;wav?:string;error?:string}>();
 useEffect(()=>{
   if(!open||asset?.key!==token)return;
   if(asset.error)setError(asset.error);
   if(asset.parts)setEngines(old=>({...old,...asset.parts}));
   if(asset.wav)setStem('data:audio/wav;base64,'+asset.wav);
   if(asset.midi&&data){
    const a=document.createElement('a');
    a.href='data:audio/midi;base64,'+asset.midi;a.download='melody-'+data.version.slice(0,12)+'.mid';a.click();
   }
   setAsset(undefined);
 },[asset]);
 const request=async(kind?:string,index?:number)=>{
   try{
    const r=await client.request<{parts?:Engines;wav?:string;midi?:string}>(kind!==undefined?'music.parts':'music.midi',{...args,kind:kind||undefined,index});
    setAsset({key:token,...r});
   }catch(e){setAsset({key:token,error:String(e)})}
 };
 return <section className="max-h-72 max-w-full overflow-auto p-1 text-sm">
  <button type="button" className="text-sky-300" onClick={()=>setOpen(!open)}>{open?'收起音符':'查看音符'}</button>
  {open&&<>
   <details><summary>选择片段和音轨</summary>
     原片<Range id={id} client={client} start={start} end={end} track={track} update={(a,z,t)=>{reset();setStart(a);setEnd(z);setTrack(t)}}/>
     {other&&<>对照<Range key={other} id={other} client={client} start={right.otherStartMs} end={right.otherEndMs} track={right.otherTrack} update={(a,z,t)=>setRight({otherStartMs:a,otherEndMs:z,otherTrack:t})}/></>}
   </details>
   {error&&<p role="alert">{error} <button type="button" onClick={()=>retry(reload+1)}>重试</button></p>}
   {!data&&!error&&<p>正在读取旋律…</p>}
   {data&&<>
    <p>旋律草稿 · {sec(data.startMs)}–{sec(data.endMs)} 秒 · {versions.length===1?'原始估计':'校正第 '+(versions.length-1)+' 版'}</p>
    <div className="flex max-w-lg flex-wrap gap-1">{data.score.notes.map((n,i)=><button type="button" className={i===selected?'rounded bg-sky-800 p-2':'rounded bg-slate-700 p-2'} key={i} onClick={()=>{select(i);seek(n.startMs,track)}}>{pitch(n.midi)} <small>{sec(n.startMs)}s</small></button>)}</div>
    {note?<div className="flex flex-wrap items-center gap-3 py-2"><span>第 {selected+1} 音 · 原 {pitch(note.original)} · {sec(note.startMs)}–{sec(note.endMs)} 秒</span>
     <button type="button" disabled={note.midi===0} onClick={()=>change(-1)}>降半音</button>
     <button type="button" disabled={note.midi===127} onClick={()=>change(1)}>升半音</button>
     {versions.length>1&&<button type="button" onClick={()=>setVersions(versions.slice(0,-1))}>撤销校正</button>}
     <button type="button" className="text-sky-300" onClick={()=>void request()}>导出 MIDI</button>
    </div>:<p>没找到清晰的旋律。</p>}
    <details><summary>和声候选与声部</summary>
     {data.score.harmony.map(h=><div key={h.startMs}><button type="button" onClick={()=>seek(h.startMs,track)}>{sec(h.startMs)} 秒 · {h.chordCandidates.map(c=>names[c.root]+(c.quality==='minor'?'m':'')).join(' / ')||'和弦不明确'} · {h.keyCandidates.map(chord).join(' / ')||'调性不明确'}</button>
       <small className="block">音级相对强度 {h.pitch.map((x,i)=>x>0.01?names[i]+' '+Math.round(100*x)+'%':'').filter(Boolean).join(' · ')||'无'}</small></div>)}
     <button type="button" onClick={()=>void request('')}>查看可用声部</button>
     {Object.entries(engines??{}).map(([kind,e])=><div key={kind}>{e.ready?<button type="button" onClick={()=>void request(kind)}>{labels[kind]}候选</button>:labels[kind]+' · '+e.reason}
      {e.candidates?.map((c,i)=><div key={i}>{sec(c.startMs)} 秒 · {c.candidate}（候选）{c.audition&&<button type="button" onClick={()=>void request(kind,i)}>单听</button>}</div>)}</div>)}
    </details>
    {stem&&<div><audio key={stem} autoPlay controls src={stem}/><a href={stem} download="selection.wav">另存试听</a></div>}
    {Object.keys(sources).length>0&&<select aria-label="旋律对比" className="bg-slate-900" value={other} onChange={e=>{setOther(e.target.value);setRight({otherStartMs:0,otherEndMs:undefined,otherTrack:0})}}><option value="">与另一段旋律比较</option>{Object.entries(sources).map(([k,n])=><option key={k} value={k}>{n}</option>)}</select>}
    {data.comparison&&<p>{match?'有 '+match.count+' 个音走向相似，后者相差 '+match.semitones+' 个半音':'未找到相近乐句'}</p>}
    {match&&data.other&&<div>{Array.from({length:match.count},(_,i)=>{
      const a=data.score.notes[match.index+i],b=data.other!.score.notes[match.otherIndex+i];
      return <div key={i} className="flex gap-3">
       <button type="button" onClick={()=>{select(i+match.index);seek(a.startMs,track)}}>原片 {pitch(a.midi)} · {sec(a.startMs)} 秒</button>
       <button type="button" onClick={()=>void client.request<{wav:string}>('audio.preview',{audioId:other,track:right.otherTrack,startMs:b.startMs,endMs:b.endMs}).then(r=>setAsset({key:token,wav:r.wav})).catch(e=>setError(String(e)))}>对照 {pitch(b.midi)} · {sec(b.startMs)} 秒</button>
       {i>0&&<span>音程 {data.comparison!.intervals[match.index+i-1]} / {data.comparison!.otherIntervals[match.otherIndex+i-1]} 半音</span>}
      </div>
    })}</div>}
    {data.nextMs!==undefined&&<button type="button" onClick={()=>{reset();setStart(data.nextMs!)}}>下一段</button>}
   </>}
   {(start>0||end!==undefined||track>0||other)&&<button type="button" onClick={()=>{reset();setOther('');setTrack(0);setStart(0);setEnd(undefined)}}>回到原片</button>}
  </>}
 </section>
}