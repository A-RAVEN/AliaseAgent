import { useEffect, useRef, useState } from 'react';
import { Film, X } from 'lucide-react';
import type { CoreClient } from '../protocol';

export type Info = {filename?:string;sha256?:string;videoId: string; bytes: number; durationMs: number; width: number; height: number};
export type VideoTarget = {target:'video'; id:string; action?:'open'|'play'|'pause'|'seek'|'close'; timeMs?:number};

export async function uploadVideo(client:CoreClient,file:File,groupId:string) {
  if (file.size > 32*1024*1024) throw new Error("视频须在 32 MiB 以内");
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', await file.arrayBuffer()));
  const sha256 = Array.from(hash,b=>b.toString(16).padStart(2,'0')).join('');
  const {uploadId,partBytes}=await client.request<{uploadId:string;partBytes:number}>('video.upload.begin',{groupId,bytes:file.size,sha256});
  try {
    for(let i=0;i*partBytes<file.size;i++) {
      const bytes=new Uint8Array(await file.slice(i*partBytes,(i+1)*partBytes).arrayBuffer());
      let binary='';
      for(let j=0;j<bytes.length;j+=16384) binary+=String.fromCharCode(...bytes.subarray(j,j+16384));
      await client.request('video.upload.part',{uploadId,part:i,data:btoa(binary)});
    }
    return await client.request<Info>('video.upload.finish',{uploadId,filename:file.name});
  } catch(error) {
    await client.request('video.upload.abort',{uploadId}).catch(()=>{});
    throw error;
  }
}

export function VideoPicker({client,groupId,disabled,added,onError,choose}:{
  client:CoreClient;groupId:string;disabled:boolean;added?:(id:string)=>void;choose?:(file:File)=>void;onError:(msg:string)=>void
}) {
  const [loading,setLoading]=useState(false);
  return <label className="inline-flex min-h-11 min-w-11 cursor-pointer items-center justify-center text-muted" title="添加视频">
    {loading?'正在读取…':<Film size={18}/>}
    <input aria-label="添加视频" className="sr-only" type="file" accept="video/mp4,.mp4" disabled={disabled||loading}
      onChange={async e=>{
        const file=e.currentTarget.files?.[0]; e.currentTarget.value='';
        if(!file)return;
        if(file.size>32*1024*1024){onError('视频不能超过 32 MiB');return;}
        if(choose){choose(file);return;}
        setLoading(true);
        try{added?.((await uploadVideo(client,file,groupId)).videoId);}
        catch(error){onError(String(error));}finally{setLoading(false);}
      }}/>
  </label>
}

export function inspectVideo(id:string){
  const v=document.querySelector<HTMLVideoElement>('video[data-workspace-video]');
  if(!v||v.dataset.workspaceVideo!==id)return {matched:false};
  return {matched:true,videoId:id,readyState:v.readyState,paused:v.paused,
    muted:v.muted,seeked:v.dataset.seeked==='true'&&!v.seeking,decodedFrames:v.getVideoPlaybackQuality().totalVideoFrames,
    timeMs:v.currentTime*1000,durationMs:Number.isFinite(v.duration)?v.duration*1000:0,
    loading:!v.src,failed:v.dataset.failed==='true',mediaError:v.error?.code??0};
}

export function VideoPlayer({client,id,command,close,remove}:{
  client:CoreClient; id:string; command?:VideoTarget; close?:()=>void; remove?:()=>void;
}){
  const video=useRef<HTMLVideoElement>(null);
  const [info,setInfo]=useState<Info>();
  const [src,setSrc]=useState('');
  const [loading,setLoading]=useState(!!command||!!remove);
  const [error,setError]=useState('');
  const [poster,setPoster]=useState('');
  useEffect(()=>{
    let live=true,url='';
    const read=async()=>{
      const media=await client.request<Info>('video.inspect',{videoId:id});
      if(!live)return;
      setInfo(media);
      if(!loading){
        const result=await client.request<{images:string[]}>('video.overview',{videoId:id,max_frames:1});
        if(live)setPoster('data:image/jpeg;base64,'+result.images[0]);
        return;
      }
      const parts:Uint8Array<ArrayBuffer>[]=[];
      for(let offset=0;live&&offset<media.bytes;){
        const page=await client.request<{data:string;nextOffset:number}>('video.read',{videoId:id,offset});
        if(page.nextOffset<=offset||page.nextOffset>media.bytes)throw Error('视频读取范围异常');
        parts.push(Uint8Array.from(atob(page.data),c=>c.charCodeAt(0)));
        offset=page.nextOffset;
      }
      if(live){url=URL.createObjectURL(new Blob(parts,{type:'video/mp4'}));setSrc(url);}
    };
    void read().catch(e=>{if(live)setError(String(e))});
    return ()=>{live=false;if(url)URL.revokeObjectURL(url);};
  },[client,id,loading]);
  useEffect(()=>{
    const v=video.current;
    if(!v||!src||!command)return;
    const act=()=>{
      if(command.action==='play'){
        // A CLI request has no DOM user activation. Never turn on sound remotely.
        v.muted=true;
        void v.play().then(()=>setError('')).catch(e=>setError(String(e)));
      }
      if(command.action==='pause')v.pause();
      if(command.action==='seek'&&command.timeMs!==undefined){
        v.pause();v.dataset.seeked='false';v.currentTime=command.timeMs/1000;
      }
    };
    if(v.readyState>=1)act();else v.addEventListener('loadedmetadata',act,{once:true});
    return ()=>v.removeEventListener('loadedmetadata',act);
  },[command,src]);
  return <div className={command?'fixed inset-0 z-[200] flex flex-col items-center justify-center gap-3 bg-black/90 p-6 text-white':
    'relative my-1 inline-flex max-w-full flex-col gap-1 overflow-hidden rounded-xl bg-black/80 p-1 text-white'}>
    {loading?<video ref={video} data-workspace-video={command?id:undefined} data-failed={!!error}
      src={src||undefined} controls playsInline muted={!!command||!remove} preload="auto" autoPlay={!command&&!remove}
      className={command?'max-h-[80vh] max-w-full':remove?'h-32 max-w-64':'max-h-80 max-w-full'}
      onSeeked={e=>{e.currentTarget.dataset.seeked='true'}}
      onError={e=>{if(e.currentTarget.src)setError('该视频无法在此设备上播放')}}/>:
      <button type="button" aria-label="播放视频" className="relative" onClick={()=>setLoading(true)}>
        {poster&&<img src={poster} alt="视频封面" className="max-w-full"/>}
        <span className="absolute inset-0 grid place-items-center text-3xl">▶</span>
      </button>}
    <div className="flex items-center gap-3 px-2 text-xs">
      {info?<span>{info.filename && <b className="mr-2">{info.filename}</b>}{info.width} × {info.height} · {(info.durationMs/1000).toFixed(2)} 秒</span>:'视频'}
      {remove&&info&&info.bytes>7*1024*1024&&<span>超出原片内联上限，可按权限看概览或连续帧</span>}
      {error&&<span role="alert">{error}</span>}
      {(close||remove)&&<button type="button" aria-label={remove?'移除视频':'关闭视频'} className="ml-auto p-1" onClick={async()=>{
        if(remove)try{await client.request('video.remove',{videoId:id});remove();}catch(e){setError(String(e));}
        close?.();
      }}><X size={16}/></button>}
    </div>
  </div>
}

export function VideoMode({client,groupId,memberId,name}:{client:CoreClient;groupId:string;memberId:string;name:string}){
  const [mode,setMode]=useState('查询中');
  useEffect(()=>{
    let active=true;
    void client.request<{mode:string}>('video.capability',{groupId,memberId}).then(r=>{if(active)setMode(r.mode)})
      .catch(()=>{if(active)setMode('能力未知')});
    return ()=>{active=false};
  },[client,groupId,memberId]);
  return <span className="text-xs text-muted">{name} · {mode}</span>
}
