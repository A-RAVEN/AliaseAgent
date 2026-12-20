import { useEffect, useState } from 'react';
import type { CoreClient } from '../protocol';
import { VideoRecipients, type VideoRecipient, type VideoRecipientMode } from './VideoRecipients';

type Capability = {
  native:boolean; images:boolean; overview:boolean; frames:boolean; proxy:boolean; inlineBytes:number;
};
type Media = {bytes:number; hasAudio?:boolean};

export function videoMode(c:Capability | null, size:number | null): VideoRecipientMode {
  if (!c || typeof c.native !== 'boolean') return 'unknown';
  if (c.native && (size === null || !c.inlineBytes)) return 'unknown';
  if (c.native && size !== null && size <= c.inlineBytes) return 'native';
  if (c.overview || c.frames) {
    if (c.images) return 'frames';
    if (c.proxy) return 'analysis';
  }
  return 'unavailable';
}

type Summary={key:string;recipients:VideoRecipient[];audio:boolean|null};
export function VideoDraftCapabilities({client,groupId,members,videoIds}:{
  client:CoreClient; groupId:string;
  members:readonly {id:string;name:string;template:string;configRevision?:unknown}[];
  videoIds:readonly string[];
}) {
  const [summary,setSummary]=useState<Summary>();
  const key=JSON.stringify([groupId,members.map(m=>[m.id,m.name,m.template,m.configRevision]),videoIds]);
  useEffect(()=>{
    let live=true;
    const [,people,ids]=JSON.parse(key) as [string,[string,string][],string[]];
    if (!people.length) return;
    void Promise.all([
      Promise.all(people.map(([memberId])=>client.request<Capability>('video.capability',{groupId,memberId}).catch(()=>null))),
      Promise.all(ids.map(videoId=>client.request<Media>('video.inspect',{videoId}).catch(()=>null))),
    ]).then(([caps,media])=>{
      if(!live)return;
      const audio=media.some(m=>m?.hasAudio===true)?true:media.every(m=>m?.hasAudio===false)?false:null;
      const size=media.every(m=>m && Number.isFinite(m.bytes))?media.reduce((n,m)=>n+m!.bytes,0):null;
      setSummary({key,audio,recipients:people.map(([,name],i)=>({name,mode:videoMode(caps[i],size)}))});
    });
    return ()=>{live=false};
  },[client,key]);
  if(!members.length)return null;
  if(summary?.key!==key)return <p className="text-xs text-muted">正在确认成员能否查看视频…</p>;
  return <VideoRecipients recipients={summary.recipients} hasAudio={summary.audio}/>;
}
