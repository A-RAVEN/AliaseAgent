import { useState } from 'react';
import type { CoreClient } from '../protocol';

type Point={kind:string;atMs?:number;startMs?:number;hz?:number;peakMs?:number};
type Page={endMs:number;track:{channels:number;rate:number};nextMs?:number;measurements:{silent:boolean;events:Point[];nextCursor:number|null}};
type Props={client:CoreClient;id:string;seek:(ms:number)=>void};

export function AudioTimeline({client,id,seek}:Props){
  const [page,setPage]=useState<Page>();
  const [start,setStart]=useState(0);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState(false);
  const [tracks,setTracks]=useState<number[]>([]);
  const [track,setTrack]=useState(0);
  const [preview,setPreview]=useState('');
  async function listen(ms:number) {
    if(track===0)return seek(ms);
    try{
      const r=await client.request<{wav:string}>('audio.preview',{audioId:id,track,startMs:ms,endMs:Math.min(ms+3000,page!.endMs)});
      setPreview('data:audio/wav;base64,'+r.wav);
    }catch{setError(true)}
  }
  async function read(startMs=0,cursor=0,selected=track){
    setBusy(true);setError(false);
    try{
      if(!tracks.length){
        const r=await client.request<{tracks:{track:number}[]}>('audio.inspect',{audioId:id});
        setTracks(r.tracks.map(t=>t.track));
      }
      setPreview('');
      setPage(await client.request<Page>('audio.range',{audioId:id,startMs,cursor,track:selected}));
      setTrack(selected);
      setStart(startMs);
    }catch{setError(true)}finally{setBusy(false)}
  }
  const m=page?.measurements;
  return <details className="max-w-80 px-2 py-1 text-xs" onToggle={e=>{
    if(e.currentTarget.open&&!page&&!busy)void read();
  }}>
    <summary className="cursor-pointer">定位声音</summary>
    {tracks.length>1&&<select disabled={busy} aria-label="音轨" value={track} className="bg-black" onChange={e=>void read(0,0,Number(e.target.value))}>
      {tracks.map(t=><option key={t} value={t}>音轨 {t+1}</option>)}
    </select>}
    {preview&&<audio key={preview.slice(-48)} controls src={preview}/>}
    {page&&<p>{page.track.channels} 声道 · {page.track.rate} Hz {m?.silent?'· 此段静音':''}</p>}
    <div className="flex max-h-32 flex-wrap gap-2 overflow-y-auto">
      {m?.events.map((e,i)=>{
        const t=e.peakMs??e.atMs??e.startMs??0;
        return <button key={i} type="button" className="rounded bg-white/10 p-2" onClick={()=>void listen(t)}>
          {(t/1000).toFixed(2)} 秒 · {e.kind==='quiet'?'低电平':e.hz?Math.round(e.hz)+' Hz':'起音'}
        </button>
      })}
    </div>
    {busy?'正在分析…':error?<button type="button" onClick={()=>void read(start)}>未能读取，重新分析</button>:
      m?.nextCursor!=null?<button type="button" onClick={()=>void read(start,m.nextCursor!)}>更多时间点</button>:
      page?.nextMs?<button type="button" onClick={()=>void read(page.nextMs)}>查看下一段</button>:null}
  </details>
}
