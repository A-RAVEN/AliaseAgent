import {useEffect,useRef,useState} from 'react';
import type {CoreClient} from '../protocol';
import type {VideoTarget} from './Video';
type Format={rate:number;channels:number;layout:string;track:number;offsetUs:number};
type Input={audioId:string;filename:string;durationMs:number;tracks:Format[]};
type Source={audioId:string;track:number;first:number;end:number};
type Clip={gainDb?:number;pan?:number;fadeIn?:number;fadeOut?:number;offset?:number;leftDb?:number;rightDb?:number;bassDb?:number;trebleDb?:number;thresholdDb?:number|null};
type Plan={clips:Clip[];channels?:number|null;rate?:number|null;crossfade?:number;targetRmsDb?:number|null};
type Version={version:string;createdAt:string;durationMs:number;parent?:string};
type Render={audioId:string;plan:Plan;sources:Source[];origins:{filename:string;track:Format}[];version:string;parent?:string;sha256:string;bytes:number;
 report:{frames:number;durationMs:number;channels:number;rate:number;rmsDb:number|null;clippedSamples:number;tailRisk:number[];jump:number}};
type Page=Render&{offset:number;nextOffset?:number;wav:string};
type Props={client:CoreClient;id:string;peers?:string[];command?:VideoTarget};
const sec=(ms:number)=>(ms/1000).toFixed(3);
function bounds(t:Format,duration:number){
 return {first:Math.max(0,Math.round(t.offsetUs*t.rate/1e6)),end:Math.round(duration*t.rate/1000)};
}
export function cycle(data:Blob){
 return data.slice(0,44).arrayBuffer().then(b=>{
  const header=new DataView(b),len=data.size-44;
  if(len<=0||header.getUint32(40,true)!==len)throw Error('预览不完整，请重新打开');
  header.setUint32(4,len*3+36,true);header.setUint32(40,len*3,true);
  const body=data.slice(44);
  return new Blob([b,body,body,body],{type:'audio/wav'});
 });
}
async function read(client:CoreClient,audioId:string,version:string,method:string,live:()=>boolean){
 const parts:Uint8Array<ArrayBuffer>[]=[];
 let offset=0;
 while(live()){
  const page=await client.request<Page>(method,{audioId,version,offset});
  if(!live())break;
  if(page.version!==version||page.audioId!==audioId||page.offset!==offset||!page.wav)throw Error('预览已改变，请重试');
  const bytes=Uint8Array.from(atob(page.wav),c=>c.charCodeAt(0));
  parts.push(bytes);offset+=bytes.length;
  if(page.nextOffset===undefined){
    if(page.bytes!==offset)throw Error('文件不完整，请重新打开');
    const data=new Blob(parts,{type:'audio/wav'});
    const hash=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',await data.arrayBuffer())),v=>v.toString(16).padStart(2,'0')).join('');
    if(hash!==page.sha256)throw Error('文件校验失败，请重试');
    return {data,page};
  }
  if(page.nextOffset!==offset)throw Error('读取位置异常');
 }
 throw Error('已取消')
}
export function mixState(id:string){
 const v=Array.from(document.querySelectorAll<HTMLVideoElement>('video[data-mix-id]')).find(x=>x.dataset.mixId===id);
 if(!v)return;
 const timeMs=v.currentTime*1000,periodMs=Number(v.dataset.period);
 return {matched:true,videoId:id,version:v.dataset.version,sha256:v.dataset.digest,timeMs,periodMs,crossings:Math.min(2,Math.floor(timeMs/periodMs)),paused:v.paused,muted:v.muted,readyState:v.readyState,failed:!!v.error};
}
function Slider({name,value,min=0,max,set,scale=1,unit='',step=1}:{name:string;value:number;min?:number;max:number;scale?:number;unit?:string;step?:number;set:(v:number)=>void}){
 return <label className="flex items-center justify-between gap-2 py-1"><span>{name}</span>
  <input type="range" className="min-w-0 flex-1 accent-sky-400" min={min} max={max} step={step} value={value} onChange={e=>set(+e.target.value)}/>
  <span className="tabular-nums">{+(value/scale).toFixed(3)} {unit}</span></label>
}
export function MixPanel({client,id,peers,command}:Props){
 const [open,show]=useState(!!command);
 const [sources,setSources]=useState<Source[]>([]);
 const [plan,setPlan]=useState<Plan>({clips:[]});
 const [catalog,setCatalog]=useState<Record<string,Input>>({});
 const [versions,setVersions]=useState<Version[]>([]);
 const [version,choose]=useState(command?.version??'');
 const [result,setResult]=useState<Render>();
 const [src,setSrc]=useState('');
 const [loop,setLoop]=useState(command?.mode==='loop');
 const [error,fail]=useState('');
 const [pending,busy]=useState('');
 const [retry,refresh]=useState(0);
 const [dirty,setDirty]=useState(false);
 const changed=useRef(false);
 const change=(value:boolean)=>{changed.current=value;setDirty(value)};
 const [side,setSide]=useState('');
 const [position,setTime]=useState(0);
 const active=useRef('');
 const element=useRef<HTMLVideoElement>(null);
 const key=JSON.stringify([...new Set([id,...(peers??[]),...sources.map(v=>v.audioId)])]);
 useEffect(()=>{
  if(!open)return;
  let live=true;
  void client.request<{versions:Version[]}>('audio.versions',{audioId:id}).then(v=>{if(live)setVersions(v.versions)}).catch(e=>{if(live)fail(String(e))});
  return ()=>{live=false};
 },[client,id,version,open,retry]);
 useEffect(()=>{
  if(!open)return;
  let live=true;
  for(const audioId of JSON.parse(key) as string[]){
    if(catalog[audioId])continue;
    void client.request<Input>('audio.inspect',{audioId}).then(v=>{
     if(!live||!v.tracks?.length)return;
     setCatalog(old=>({...old,[audioId]:v}));
     if(audioId===id&&!version&&!sources.length){setSources([{audioId:id,track:0,...bounds(v.tracks[0],v.durationMs)}]);setPlan({clips:[{}]})}
    }).catch(e=>{if(live&&audioId===id)fail(String(e))});
  }
  return ()=>{live=false};
 },[client,key,id,open,retry,version]);
 useEffect(()=>{
  if(!open||!version)return;
  let live=true,url='';
  setSrc('');setTime(0);if(!changed.current)fail('');
  void read(client,id,version,'audio.preview',()=>live).then(async({data,page})=>{
    const blob=loop?await cycle(data):data;
    if(!live)return;
    url=URL.createObjectURL(blob);setSrc(url);setResult(page);
    if(!changed.current){setSources(page.sources);setPlan(page.plan)}
  }).catch(e=>{if(live)fail(String(e))});
  return ()=>{live=false;if(url)URL.revokeObjectURL(url)};
 },[client,id,version,loop,retry,open]);
 useEffect(()=>()=>{const requestId=active.current;active.current='';if(requestId)void client.request('audio.cancel',{audioId:id,requestId}).catch(()=>{})},[id,client]);
 const save=async()=>{
  const requestId=crypto.randomUUID();active.current=requestId;fail('');busy(requestId);
  try{
   const value=await client.request<Render>('audio.edit',{audioId:id,sources,plan,parent:version||undefined,requestId});
   if(active.current===requestId){choose(value.version);setLoop(false);change(false);refresh(x=>x+1)}
  }catch(e){if(active.current===requestId)fail(String(e))}
  finally{if(active.current===requestId){busy('');active.current=''}}
 };
 const exportFile=async()=>{
  try{
   const file=await read(client,id,version,'audio.export',()=>true);
   const url=URL.createObjectURL(file.data);const a=document.createElement('a');
   a.href=url;a.download='mix-'+version.slice(0,10)+'.wav';a.click();setTimeout(()=>URL.revokeObjectURL(url),30000);
  }catch(e){fail(String(e))}
 };
 const discard=()=>{
   if(version&&result?.version===version){setSources(result.sources);setPlan(result.plan)}
   else{
    const v=catalog[id];if(!v)return;
    setSources([{audioId:id,track:0,...bounds(v.tracks[0],v.durationMs)}]);setPlan({clips:[{}]});
   }
   change(false);fail('');
 };
 const main=catalog[id]?.tracks[sources[0]?.track??0];
 const rate=plan.rate??main?.rate??44100;
 const period=Math.max(0,...sources.map((s,i)=>(plan.clips[i]?.offset??0)+Math.round((s.end-s.first)*rate/(catalog[s.audioId]?.tracks[s.track]?.rate??rate))));
 const update=(p:Partial<Plan>)=>{change(true);setPlan({...plan,...p})};
 const add=(append:boolean)=>{
   const v=catalog[side||id];
   if(!v)return;
   setSources([...sources,{audioId:v.audioId,track:0,...bounds(v.tracks[0],v.durationMs)}]);
   update({clips:[...plan.clips,{offset:append?period:0}]});
 };
 const r=result?.report;
 const bound=result?.version===version&&src;
 const available=(JSON.parse(key) as string[]).map(k=>catalog[k]).filter(Boolean);
 const button="rounded bg-slate-700 px-2 py-1 disabled:opacity-50";
 return <section className="max-w-full p-1 text-sm">
 <button className="text-sky-300" type="button" onClick={()=>show(!open)}>{open?'收起剪辑':'剪辑混音'}</button>
 {open&&<div className="max-h-96 w-96 max-w-full overflow-y-auto rounded-lg bg-slate-900 p-3 text-slate-100">
 {error&&<p role="alert">{error} <button type="button" onClick={()=>{fail('');refresh(x=>x+1)}}>重新读取已存版本</button></p>}
 {dirty&&<p className="mb-2">调整尚未保存 <button type="button" className={button} disabled={!!pending} onClick={discard}>放弃本次调整</button></p>}
 {!!versions.length&&<select className="mb-2 w-full bg-slate-800 p-1" aria-label="已保存版本" disabled={!!pending||dirty} value={version} onChange={e=>{choose(e.target.value);setLoop(false);change(false)}}>
 {!version&&<option value="">选取以前的混音</option>}
 {versions.map((v,i)=><option key={v.version} value={v.version}>版本 {versions.length-i} · {sec(v.durationMs)} 秒 · {new Date(v.createdAt).toLocaleString()}</option>)}
 </select>}
 {bound&&r&&<>
  <p>{dirty?'上次保存':'当前版本'} · {sec(r.durationMs)} 秒 · {r.channels===2?'立体声':'单声道'} · {r.rate} Hz</p>
  <video className="h-14 w-full" data-mix-id={command?id:undefined} data-version={version} data-period={r.durationMs} data-digest={result?.sha256}
   ref={element} key={src} controls muted={!!command} playsInline src={src} autoPlay={loop||command?.mode==='play'}
   onTimeUpdate={e=>setTime(e.currentTarget.currentTime*1000)} onError={()=>fail('试听失败，已保存版本仍可另存')}/>
  <div className="flex flex-wrap items-center gap-2">
   <button className={button} type="button" disabled={dirty} onClick={()=>setLoop(!loop)}>{loop?'单次播放':'循环试听'}</button>
   {loop&&<span>已跨过 {Math.min(2,Math.floor(position/r.durationMs))} 次接缝</span>}
   <button className={button} type="button" disabled={dirty} onClick={()=>void exportFile()}>另存 WAV</button>
  </div>
  <p className="mt-1 text-xs text-slate-300">{r.rmsDb===null?'静音':r.rmsDb.toFixed(1)+' dBFS RMS'} · 接缝跳变 {r.jump.toFixed(3)}</p>
  {r.clippedSamples>0&&<p className="text-amber-300">有削波，建议调低增益。</p>}
  {!!r.tailRisk.length&&<p className="text-amber-300">片段末尾仍有声音，建议加淡出。</p>}
 </>}
 <fieldset disabled={!sources.length||!!pending||!!version&&!bound&&!dirty}>
 {sources.map((s,i)=>{
   const v=catalog[s.audioId],t=v?.tracks[s.track],clip=plan.clips[i];
   if(!t||!clip)return null;
   const range=bounds(t,v.durationMs);
   const frames=Math.round((s.end-s.first)*rate/t.rate);
   const set=(x:Partial<Clip>)=>update({clips:plan.clips.map((c,j)=>i===j?{...c,...x}:c)});
   const cut=(x:Partial<Source>)=>{change(true);setSources(sources.map((c,j)=>i===j?{...c,...x}:c))};
   return <details key={i} open={!version&&i===0} className="my-2 border-t border-slate-700 pt-2"><summary className="cursor-pointer">{i+1}. {v.filename} · {sec(s.first*1000/t.rate)}–{sec(s.end*1000/t.rate)} 秒</summary>
    {v.tracks.length>1&&<select className="bg-slate-800" value={s.track} onChange={e=>{const track=+e.target.value;cut({track,...bounds(v.tracks[track],v.durationMs)})}}>{v.tracks.map(x=><option key={x.track} value={x.track}>音轨 {x.track+1} · {x.layout}</option>)}</select>}
    <Slider name="起点" value={s.first} min={range.first} max={s.end-1} scale={t.rate} unit="秒" set={first=>cut({first})}/>
    <Slider name="终点" value={s.end} min={s.first+1} max={range.end} scale={t.rate} unit="秒" set={end=>cut({end})}/>
    <Slider name="放置位置" value={clip.offset??0} max={Math.max(period,rate*10)} scale={rate} unit="秒" set={offset=>set({offset})}/>
    <Slider name="音量" value={clip.gainDb??0} min={-60} max={12} unit="dB" set={gainDb=>set({gainDb})}/>
    <Slider name="淡入" value={clip.fadeIn??0} max={frames} scale={rate} unit="秒" set={fadeIn=>set({fadeIn})}/>
    <Slider name="淡出" value={clip.fadeOut??0} max={frames} scale={rate} unit="秒" set={fadeOut=>set({fadeOut})}/>
    <details><summary>声像、均衡与动态</summary>
    <Slider name="声像" value={clip.pan??0} min={-1} max={1} step={0.01} set={pan=>set({pan})}/>
    {(['leftDb','rightDb','bassDb','trebleDb'] as const).map((key,n)=><Slider key={key} name={['左声道','右声道','低频','高频'][n]} min={-36} max={12} value={clip[key]??0} unit="dB" set={v=>set({[key]:v})}/>)}
    <Slider name="压缩阈值" value={clip.thresholdDb??0} min={-60} max={0} unit="dB" set={thresholdDb=>set({thresholdDb:thresholdDb||null})}/>
    </details>
    {i>0&&<button type="button" onClick={()=>{setSources(sources.filter((_,j)=>j!==i));update({clips:plan.clips.filter((_,j)=>j!==i)})}}>从混音移除</button>}
   </details>
 })}
 <div className="flex flex-wrap gap-2">
 <select className="w-full bg-slate-800 p-1" aria-label="添加素材" value={side||id} onChange={e=>setSide(e.target.value)}>{available.map((v,i)=><option value={v.audioId} key={v.audioId}>{i+1}. {v.filename} · {sec(v.durationMs)} 秒</option>)}</select>
 <button type="button" className={button} onClick={()=>add(false)}>叠加</button>
 <button type="button" className={button} onClick={()=>add(true)}>接到末尾</button>
 <select className="bg-slate-800" aria-label="输出声道" value={plan.channels??0} onChange={e=>update({channels:+e.target.value||null})}><option value={0}>保留声道</option><option value={1}>单声道</option><option value={2}>立体声</option></select>
 <select className="bg-slate-800" aria-label="采样率" value={plan.rate??0} onChange={e=>{const to=+e.target.value||main?.rate||rate;const convert=(x=0)=>Math.round(x*to/rate);update({rate:to,crossfade:convert(plan.crossfade),clips:plan.clips.map(c=>({...c,fadeIn:convert(c.fadeIn),fadeOut:convert(c.fadeOut),offset:convert(c.offset)}))})}}>{[...new Set([main?.rate??rate,44100,48000,96000])].map(v=><option value={v} key={v}>{v} Hz</option>)}</select>
 </div>
 <Slider name="循环交叉淡化" max={Math.floor(period/2)} value={plan.crossfade??0} scale={rate} unit="秒" set={crossfade=>update({crossfade})}/>
 <Slider name="目标响度" min={-50} max={0} value={plan.targetRmsDb??0} unit={plan.targetRmsDb?'dBFS':'原样'} set={targetRmsDb=>update({targetRmsDb:targetRmsDb||null})}/>
 </fieldset>
 {pending?<button type="button" onClick={()=>void client.request('audio.cancel',{audioId:id,requestId:pending}).catch(e=>fail(String(e)))}>取消渲染</button>:
 <button type="button" className="rounded bg-sky-800 px-3 py-2" disabled={!sources.length||!!version&&!dirty} onClick={()=>void save()}>保存新版并试听</button>}
 </div>}
 </section>
}