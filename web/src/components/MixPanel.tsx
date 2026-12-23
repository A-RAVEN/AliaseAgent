import {useEffect,useRef,useState} from 'react';
import type {CoreClient} from '../protocol';
import type {VideoTarget} from './Video';
import {download} from './AudioDownload';
type Version={version:string;createdAt:string;durationMs:number;parent?:string};
type Page={audioId:string;version:string;sha256:string;bytes:number;offset:number;nextOffset?:number;wav:string;attachmentId?:string;published?:boolean;
 report:{durationMs:number;rmsDb:number|null;clippedSamples:number;tailRisk:number[];jump:number}};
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
export function MixPanel({client,id,command,onAttach}:{client:CoreClient;id:string;command?:VideoTarget;onAttach?:(id:string)=>void}){
 const [open,show]=useState(!!command);
 const [versions,setVersions]=useState<Version[]>([]);
 const [version,choose]=useState(command?.version??'');
 const [result,setResult]=useState<{url:string;page:Page}>();
 const [loop,setLoop]=useState(command?.mode==='loop');
 const [error,fail]=useState('');
 const [retry,refresh]=useState(0);
 const player=useRef<HTMLVideoElement>(null);
 const epoch=useRef(0);
 const [pending,busy]=useState(false);
 useEffect(()=>{
   if(!open)return;
   let live=true;
   fail('');
   void client.request<{versions:Version[]}>('audio.versions',{audioId:id}).then(({versions:v})=>{
      if(!live)return;
      if(!v.length)throw Error('没有可用版本，请检查原件。');
      setVersions(v);
      choose(prev=>prev||v[0].version);
   }).catch(e=>{if(live)fail(String(e))});
   return ()=>{live=false};
 },[client,id,open,retry]);
 useEffect(()=>{
   const token=++epoch.current;
   const live=()=>epoch.current===token;
   setResult(undefined);busy(false);
   if(!open||!version)return;
   let url='';
   fail('');
   void read(client,id,version,'audio.preview',live).then(async ({page,data})=>{
     const audio=loop?await cycle(data):data;
     if(live()){url=URL.createObjectURL(audio);setResult({url,page})}
   }).catch(e=>{if(live())fail(String(e))});
   return ()=>{epoch.current++;if(url)URL.revokeObjectURL(url)};
 },[client,id,open,version,loop,retry]);
 async function save(attach:boolean){
   const token=epoch.current;
   const live=()=>epoch.current===token;
   busy(true);fail('');
   try{
     const get=()=>read(client,id,version,'audio.export',live);
     if(attach){
       const {page}=await get();
       if(page.published)throw Error('这一版已经发到群里，可从原消息下载。');
       if(!page.attachmentId)throw Error('此版本无法直接分享，请检查来源是否都在原群。');
       if(live())onAttach?.(page.attachmentId);
     }else await download('mix.wav',async()=>(await get()).data);
   }catch(e){if(live())fail(String(e))}finally{if(live())busy(false)}
 }
 if(!open)return <button className="text-left text-xs text-sky-300" type="button" onClick={()=>show(true)}>我的混音</button>;
 const r=result?.page.report;
 return <section className="flex max-w-full flex-col gap-2 p-2 text-sm">
   <div className="flex flex-wrap gap-2">
    <select className="max-w-full bg-black" aria-label="已保存版本" disabled={pending} value={version} onChange={e=>choose(e.target.value)}>
      {versions.map((v,i)=><option key={v.version} value={v.version}>第 {versions.length-i} 版 · {(v.durationMs/1000).toFixed(2)} 秒 · {new Date(v.createdAt).toLocaleString()}</option>)}
    </select>
    {!command&&<button type="button" onClick={()=>show(false)}>收起</button>}
   </div>
   {error&&<p role="alert">{error} <button type="button" onClick={()=>refresh(x=>x+1)}>重试</button></p>}
   {result&&r&&<>
     <video controls playsInline muted={!!command} className="h-14 w-80 max-w-full" ref={player}
       data-mix-id={command?id:undefined} data-version={result.page.version} data-digest={result.page.sha256} data-period={r.durationMs}
       src={result.url} autoPlay={!!command&&command.mode!=='open'} onError={()=>fail('试听失败，请重试。')}/>
     <div className="flex flex-wrap gap-3 text-sky-300">
       <button type="button" disabled={pending} onClick={()=>setLoop(!loop)}>{loop?'单次试听':'循环试听'}</button>
       <button type="button" disabled={pending} onClick={()=>void save(false)}>下载 WAV</button>
       {onAttach&&<button type="button" disabled={pending} onClick={()=>void save(true)}>加入草稿</button>}
     </div>
     {r.clippedSamples>0&&<p>有削波，可请成员降低音量。</p>}
     {loop&&<p>每遍 {(r.durationMs/1000).toFixed(2)} 秒，连续三遍 · 响度 {r.rmsDb?.toFixed(1)??'静音'} dB · 接缝差 {r.jump.toFixed(3)} · 尾音 {r.tailRisk.join('、')}</p>}
   </>}
 </section>
}
