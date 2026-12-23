import { useEffect, useRef, useState } from 'react';
import {MixPanel,mixState} from './MixPanel';
import {NotesPanel} from './NotesPanel';
import {MusicPanel,musicState} from './MusicPanel';
import {download,mediaBlob} from './AudioDownload';
import { Film, X } from 'lucide-react';
import type { CoreClient } from '../protocol';

type Score={attachmentId:string;createdAt:number};
export type Info = {hasScores?:boolean;scores?:Score[];messageSeq?:number;outputVersion?:string;hasMixes?:boolean;editAvailable?:boolean;notesAvailable?:boolean;musicAvailable?:boolean;hasAudio?:boolean;mimeType?:string;filename?:string;sha256?:string;videoId: string; bytes: number; durationMs: number; width: number; height: number};
export type VideoTarget = {target:'video'; id:string; action?:'open'|'play'|'pause'|'seek'|'close'|'clip'|'notes'|'mix'|'music';version?:string; timeMs?:number; otherId?:string; mode?:string;otherTrack?:number;otherStartMs?:number;otherEndMs?:number; startMs?:number; endMs?:number; track?:number};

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

function Scores({client,id,onAttach}:{client:CoreClient;id:string;onAttach?:(id:string)=>void}){
  const [items,show]=useState<Score[]>([]);
  const [picked,select]=useState('');
  const [error,fail]=useState('');
  async function load(){
    try{
      fail('');
      const {scores}=await client.request<Info>('video.inspect',{videoId:id,includeScores:true});
      if(!scores?.length)throw Error('没有可用的未发送乐谱。');
      show(scores);select(scores[0].attachmentId);
    }catch(e){fail(String(e))}
  }
  return <div className="flex flex-wrap items-center gap-2 text-xs">
    {items.length?<><select aria-label="已保存乐谱" className="max-w-full bg-black" value={picked} onChange={e=>{select(e.target.value);fail('')}}>
      {items.map((s,i)=><option key={s.attachmentId} value={s.attachmentId}>乐谱 {items.length-i} · {new Date(s.createdAt).toLocaleString()}</option>)}
    </select>
    <VideoPlayer key={picked} client={client} id={picked}/>
    {onAttach&&<button type="button" onClick={()=>{try{onAttach(picked)}catch(e){fail(String(e))}}}>加入草稿</button>}
    <button type="button" onClick={()=>{show([]);fail('')}}>收起</button></>:
    <button type="button" className="text-sky-300" onClick={()=>void load()}>我的乐谱</button>}
    {error&&<span role="alert">{error}</span>}
  </div>
}

export function VideoPlayer({client,id,command,close,remove,onAttach}:{
  client:CoreClient; id:string; onAttach?:(id:string)=>void; command?:VideoTarget; close?:()=>void; remove?:()=>void;
}){
  const special=command&&['mix','notes','clip','music'].includes(command.action??'');
  const video=useRef<HTMLVideoElement>(null);
  const [info,setInfo]=useState<Info>();
  const [src,setSrc]=useState('');
  const [loading,setLoading]=useState(!!command||!!remove);
  const [error,setError]=useState('');
  const [retry,refresh]=useState(0);
  const [saving,save]=useState(false);
  const [poster,setPoster]=useState('');
  useEffect(()=>{
    if(special)return;
    setError('');
    let live=true,url='';
    const read=async()=>{
      const media=await client.request<Info>('video.inspect',{videoId:id});
      if(!live)return;
      setInfo(media);
      if(media.mimeType==='audio/midi')return;
      if(!loading&&!media.mimeType?.startsWith('audio/')){
        const result=await client.request<{images:string[]}>('video.overview',{videoId:id,max_frames:1});
        if(live)setPoster('data:image/jpeg;base64,'+result.images[0]);
        return;
      }
      const blob=await mediaBlob(client,id,media,()=>live);
      if(live){url=URL.createObjectURL(blob);setSrc(url);}
    };
    void read().catch(e=>{if(live)setError(String(e))});
    return ()=>{live=false;if(url)URL.revokeObjectURL(url);};
  },[client,id,loading,special,retry]);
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
  const midi=info?.mimeType==='audio/midi';
  const dismiss=(close||remove)&&<button type="button" aria-label={midi?(remove?'移除乐谱':'关闭乐谱'):audio?(remove?'移除音频':'关闭音频'):remove?'移除视频':'关闭视频'} className="ml-auto p-1" onClick={async()=>{
    if(remove)try{await client.request('video.remove',{videoId:id});remove();}catch(e){setError(String(e));}
    close?.();
  }}><X size={16}/></button>;
  async function get(){
    if(!info)return;
    setError('');save(true);
    try{await download(info.filename??(midi?'melody.mid':'mix.wav'),()=>mediaBlob(client,id,info,()=>true))}
    catch(e){setError(String(e))}finally{save(false)}
  }
  const preview='fixed inset-0 z-video-preview flex flex-col items-center justify-center gap-3 bg-black/90 p-6 text-white';
  if(special&&command)return <div className={preview}>
    {command.action==='mix'?<MixPanel key={JSON.stringify(command)} client={client} id={id} command={command}/>:
     command.action==='notes'?<NotesPanel key={JSON.stringify(command)} client={client} id={id} command={command}/>:
     <MusicPanel client={client} id={id} command={command}/>}
    {dismiss}
  </div>;
  return <div className={command?preview:
    'relative my-1 inline-flex max-w-full flex-col gap-1 overflow-hidden rounded-xl bg-black/80 p-1 text-white'}>
    {midi?null:loading||audio?<video ref={video} data-workspace-video={command?id:undefined} data-failed={!!error}
      src={src||undefined} controls playsInline muted={!!command||(!audio&&!remove)} preload="auto" autoPlay={!!info&&!audio&&!command&&!remove}
      className={audio?'h-14 w-80 max-w-full':command?'max-h-video-preview max-w-full':remove?'h-32 max-w-64':'max-h-80 max-w-full'}
      onSeeked={e=>{e.currentTarget.dataset.seeked='true'}}
      onError={e=>{if(e.currentTarget.src)setError('此媒体无法在此设备上播放')}}/>:
      <button type="button" aria-label="播放视频" className="relative" onClick={()=>setLoading(true)}>
        {poster&&<img src={poster} alt="视频封面" className="max-w-full"/>}
        <span className="absolute inset-0 grid place-items-center text-3xl">▶</span>
      </button>}
    <div className="flex flex-wrap items-center gap-2 px-2 text-xs">
      {info?<span>{info.filename&&<b className="mr-2">{info.filename}</b>}{midi?'MIDI 乐谱':(audio?'音频':info.width+' × '+info.height)+' · '+(info.durationMs/1000).toFixed(2)+' 秒'}</span>:!error&&'正在载入…'}
      {!remove&&info?.outputVersion&&<button className="text-sky-300" type="button" disabled={saving} onClick={()=>void get()}>{midi?'下载 MIDI':'下载 WAV'}</button>}
      {dismiss}
    </div>
    {error&&<span role="alert">{error} <button type="button" onClick={()=>refresh(x=>x+1)}>重新读取</button></span>}
    {info?.hasScores&&!remove&&!command&&<Scores client={client} id={id} onAttach={onAttach}/>}
    {info?.hasMixes&&!remove&&!command&&<MixPanel client={client} id={id} onAttach={onAttach}/>}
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
