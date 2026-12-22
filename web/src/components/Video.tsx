import { useEffect, useRef, useState } from 'react';
import {MixPanel,mixState} from './MixPanel';
import {NotesPanel} from './NotesPanel';
import {MusicPanel,musicState} from './MusicPanel';
import { AudioTimeline } from './AudioTimeline';
import { Film, X } from 'lucide-react';
import type { CoreClient } from '../protocol';

export type Info = {editAvailable?:boolean;notesAvailable?:boolean;musicAvailable?:boolean;hasAudio?:boolean;mimeType?:string;filename?:string;sha256?:string;videoId: string; bytes: number; durationMs: number; width: number; height: number};
export type VideoTarget = {target:'video'; id:string; action?:'open'|'play'|'pause'|'seek'|'close'|'notes'|'mix'|'music';version?:string; timeMs?:number; otherId?:string; mode?:string;otherTrack?:number;otherStartMs?:number;otherEndMs?:number; startMs?:number; endMs?:number; track?:number};

export async function uploadVideo(client:CoreClient,file:File,groupId:string) {
  if (file.size > 32*1024*1024) throw new Error("媒体须在 32 MiB 以内");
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
  return <label className="inline-flex min-h-11 min-w-11 cursor-pointer items-center justify-center text-muted" title="添加音频或视频">
    {loading?'正在读取…':<Film size={18}/>}
    <input aria-label="添加视频" title="添加音频或视频" className="sr-only" type="file" accept="video/mp4,.mp4,.wav,.flac,.mp3" disabled={disabled||loading}
      onChange={async e=>{
        const file=e.currentTarget.files?.[0]; e.currentTarget.value='';
        if(!file)return;
        if(file.size>32*1024*1024){onError('媒体不能超过 32 MiB');return;}
        if(choose){choose(file);return;}
        setLoading(true);
        try{added?.((await uploadVideo(client,file,groupId)).videoId);}
        catch(error){onError(String(error));}finally{setLoading(false);}
      }}/>
  </label>
}

export function inspectVideo(id:string){
  const edit=mixState(id);if(edit)return edit;
  const music=musicState(id); if(music)return music;
  const v=document.querySelector<HTMLVideoElement>('video[data-workspace-video]');
  if(!v||v.dataset.workspaceVideo!==id)return {matched:false};
  return {matched:true,videoId:id,readyState:v.readyState,paused:v.paused,
    muted:v.muted,seeked:v.dataset.seeked==='true'&&!v.seeking,decodedFrames:v.getVideoPlaybackQuality().totalVideoFrames,
    timeMs:v.currentTime*1000,durationMs:Number.isFinite(v.duration)?v.duration*1000:0,
    loading:!v.src,failed:v.dataset.failed==='true',mediaError:v.error?.code??0};
}

export function VideoPlayer({client,id,command,close,remove,peers}:{
  client:CoreClient; id:string; peers?:string[]; command?:VideoTarget; close?:()=>void; remove?:()=>void;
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
      if(media.mimeType?.startsWith('audio/')&&!loading){setLoading(true);return;}
      if(!loading){
        const result=await client.request<{images:string[]}>('video.overview',{videoId:id,max_frames:1});
        if(live)setPoster('data:image/jpeg;base64,'+result.images[0]);
        return;
      }
      const parts:Uint8Array<ArrayBuffer>[]=[];
      for(let offset=0;live&&offset<media.bytes;){
        const page=await client.request<{data:string;nextOffset:number}>('video.read',{videoId:id,offset});
        if(page.nextOffset<=offset||page.nextOffset>media.bytes)throw Error('媒体读取范围异常');
        parts.push(Uint8Array.from(atob(page.data),c=>c.charCodeAt(0)));
        offset=page.nextOffset;
      }
      if(live){url=URL.createObjectURL(new Blob(parts,{type:media.mimeType||'video/mp4'}));setSrc(url);}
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
  const audio=!!info?.mimeType?.startsWith('audio/');
  const [point,setPoint]=useState<{ms:number;track:number}>();
  const [alternate,setAlternate]=useState('');
  useEffect(()=>{
    if(command||remove)return;
    const jump=(e:Event)=>{
      const request=(e as CustomEvent).detail;
      if(request.id!==id||!info?.hasAudio||request.ms>=info.durationMs)return;
      setLoading(true);setAlternate("");setPoint(request);
      e.preventDefault();
    };
    window.addEventListener('aliasagent:listen',jump);
    return ()=>window.removeEventListener('aliasagent:listen',jump);
  },[id,command,remove,info]);
  useEffect(()=>{
    const player=video.current;
    if(!player||!src||point===undefined)return;
    player.scrollIntoView?.({block:'center'});
    player.currentTime=point.ms/1000;
    if(point.track&&info){
      player.muted=true;
      player.pause();
      let live=true;
      void client.request<{wav:string}>('audio.preview',{audioId:id,track:point.track,startMs:point.ms,endMs:Math.min(point.ms+3000,info.durationMs)})
        .then(r=>{if(live)setAlternate('data:audio/wav;base64,'+r.wav)})
        .catch(()=>{if(live)setError('音轨无法试听，请重新选择时间点')});
      return ()=>{live=false};
    }
    player.muted=false;
    void player.play().catch(()=>setError('请按播放键回听'));
    setPoint(undefined);
  },[point,src,info,id,client]);
  return <div className={command?'fixed inset-0 z-video-preview flex flex-col items-center justify-center gap-3 bg-black/90 p-6 text-white':
    'relative my-1 inline-flex max-w-full flex-col gap-1 overflow-hidden rounded-xl bg-black/80 p-1 text-white'}>
    {loading?<video ref={video} data-workspace-video={command?id:undefined} data-failed={!!error}
      src={src||undefined} controls playsInline muted={!!command||(!audio&&!remove)} preload="auto" autoPlay={!audio&&!command&&!remove}
      className={audio?'h-14 w-80 max-w-full':command?'max-h-video-preview max-w-full':remove?'h-32 max-w-64':'max-h-80 max-w-full'}
      onSeeked={e=>{e.currentTarget.dataset.seeked='true'}}
      onError={e=>{if(e.currentTarget.src)setError('此媒体无法在此设备上播放')}}/>:
      <button type="button" aria-label="播放视频" className="relative" onClick={()=>setLoading(true)}>
        {poster&&<img src={poster} alt="视频封面" className="max-w-full"/>}
        <span className="absolute inset-0 grid place-items-center text-3xl">▶</span>
      </button>}
    {info?.hasAudio&&info.musicAvailable&&!remove&&(!command||command.action==="music")&&<MusicPanel client={client} id={id} peers={peers} command={command}/>}
    {info?.hasAudio&&info.notesAvailable&&!remove&&(!command||command.action==="notes")&&<NotesPanel key={JSON.stringify([id,command])} client={client} id={id} peers={peers} command={command} seek={(ms,track)=>{setLoading(true);setAlternate("");setPoint({ms,track})}}/>}
    {info?.hasAudio&&info.editAvailable&&!remove&&(!command||command.action==="mix")&&<MixPanel key={JSON.stringify([id,command])} client={client} id={id} peers={peers} command={command}/>}
    {alternate&&<audio controls autoPlay src={alternate} aria-label="选中音轨试听"/>}
    {loading&&src&&info?.hasAudio&&<AudioTimeline key={id} id={id} client={client} seek={ms=>{
      const player=video.current;
      if(player){player.muted=false;player.currentTime=ms/1000;void player.play().catch(()=>setError('请按播放键回听'));}
    }}/>}
    <div className="flex items-center gap-3 px-2 text-xs">
      {info?<span>{info.filename && <b className="mr-2">{info.filename}</b>}{audio?'音频':info.width+' × '+info.height} · {(info.durationMs/1000).toFixed(2)} 秒</span>:'正在载入…'}
      {error&&<span role="alert">{error}</span>}
      {(close||remove)&&<button type="button" aria-label={audio?(remove?'移除音频':'关闭音频'):remove?'移除视频':'关闭视频'} className="ml-auto p-1" onClick={async()=>{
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
