import { mp4, type VideoPathMatch as Match } from './videoPath';
export { mp4 };
import { useLayoutEffect, useRef, useState } from 'react';
import { uploadVideo, type Info } from '../components/Video';
import type { CoreClient } from '../protocol';
import type { DraftStore } from '../chat/drafts';
import type { GroupComposerDraft as Draft } from './GroupView';

export type Clip = {sha?:string; original?:string; at?:number};
export type Attach = {id:string;draftVersion:string;videoId:string;action?:'attach'|'remove'|'textOnly';text?:string;start?:number;end?:number;sha?:string};
type ReadEvent=Event & {takeLocalMp4?:(token:string,path:string,workspace:string|null)=>boolean};
type Bridge=EventTarget & {postMessage:(v:unknown)=>void};
const max=32*1024*1024;

// Editing surrounding prose can invalidate recognition, but does not
// authorize sending a previously identified path or another disk read.
// Ambiguous paths block implicit sending but never grant a disk read.
export function ambiguousAudio(text:string) {
  return /(?:[a-z]:[\\/]|\\\\|(?:^|\s)\.{0,2}\/)[^\r\n]*\.(?:wav|mp3|flac|m4a|aac|opus|ogg|aiff?|wma|amr|caf|ac3)(?![\w.])/iu.test(text);
}
export function pendingPath(text:string,previous?:string):Match|undefined {
  const exact=mp4(text);
  if(exact||!previous)return exact;
  const i=text.indexOf(previous);
  if(i<0)return;
  const end=i+previous.length;
  const quote=text[i-1];
  const wrapped=['"',"'","“"].includes(quote)&&text[end]===(quote==='“'?'”':quote);
  return {path:previous,start:wrapped?i-1:i,end:wrapped?end+1:end};
}

// An explicit binding references an already uploaded video. Only check the
// selected path here, without expanding automatic disk reads to long drafts.
function selectedPath(text:string,start?:number,end?:number):Match|undefined {
  if(start===undefined||end===undefined||!Number.isSafeInteger(start)||!Number.isSafeInteger(end)||
    start<0||start>=end||end>text.length)return;
  if((start>0&&!/[\s：:，,。！？?!]/u.test(text[start-1]))||
    (end<text.length&&!/[\s，,。！？?!]/u.test(text[end])))return;
  const range=text.slice(start,end);
  const match=mp4(range);
  if(!match||match.start!==0||match.end!==range.length)return;
  return {start,end,path:match.path};
}

// An attachment is single-use. A send from another client only consumes those exact IDs.
export function reconcileSent(d:Draft,ids:Set<string>):Draft {
  const videos=d.videos?.filter(id=>!ids.has(id));
  if(!videos || videos.length===d.videos?.length)return d;
  const clips={...d.clips};
  for(const id of ids)delete clips[id];
  return {...d,videos,clips};
}

export function bindClip(d:Draft,p:Attach):Draft|undefined {
  const videos=d.videos??[], clips={...d.clips};
  const id=p.videoId;
  if(p.action==='remove'||p.action==='textOnly'){
    if(!videos.includes(id))return;
    const clip=clips[id];
    let text=d.text;
    if(p.action==='textOnly'){
      if(!clip?.original || (d.text!==d.plainVideoText && pendingPath(d.text,d.pendingVideoPath)))return;
      const i=Math.min(clip.at??text.length,text.length);
      text=text.slice(0,i)+clip.original+text.slice(i);
    }
    delete clips[id];
    return {...d,text,videos:videos.filter(v=>v!==id),clips,
      plainVideoText:p.action==='textOnly'?text:d.plainVideoText};
  }
  if(p.text!==undefined && d.text && p.text!==d.text)return;
  let text=d.text||p.text||'';
  const item:Clip={sha:p.sha};
  if(p.start!==undefined||p.end!==undefined){
    const found=pendingPath(text,d.pendingVideoPath)??selectedPath(text,p.start,p.end);
    if(!found||found.start!==p.start||found.end!==p.end)return;
    item.at=found.start;
    item.original=text.slice(found.start,found.end);
    text=text.slice(0,found.start)+text.slice(found.end);
  }
  const existing=videos.find(v=>v===id||p.sha&&clips[v]?.sha===p.sha);
  if(!existing||item.original)clips[existing??id]=item;
  return {...d,text,videos:existing?videos:[...videos,id],clips,
    pendingVideoPath:item.original&&!text.includes(d.pendingVideoPath??'')?undefined:d.pendingVideoPath,
    plainVideoText:item.original?undefined:d.plainVideoText};
}

function receive(event:ReadEvent,path:string,workspace:string|null,signal:AbortSignal):Promise<File>|undefined {
  const bridge=(window as Window & {chrome?:{webview?:Bridge}}).chrome?.webview;
  if(!bridge||!event.takeLocalMp4)return;
  const token=crypto.randomUUID();
  if(!event.takeLocalMp4(token,path,workspace))return;
  return new Promise<File>((resolve,reject)=>{
    const parts:Uint8Array<ArrayBuffer>[]=[];
    let offset=0;
    const timer=setTimeout(fail,30000);
    function stop(){clearTimeout(timer);bridge!.removeEventListener('message',receivePart);signal.removeEventListener('abort',fail);}
    function fail(){stop();reject(Error('未能读取本地 MP4，请检查文件和大小（上限 32 MiB）或重新选择。'));}
    function receivePart(e:Event) {
      const part=(e as MessageEvent).data;
      if(part?.token!==token)return;
      if(part.error||part.offset!==offset||typeof part.data!=='string')return fail();
      try{
        const bytes=Uint8Array.from(atob(part.data),c=>c.charCodeAt(0));
        offset+=bytes.length;
        if(offset>max)return fail();
        parts.push(bytes);
        if(part.done){stop();resolve(new File(parts,path.split(/[\\/]/).pop()!,{type:/\.mp4$/i.test(path)?'video/mp4':'audio/'+path.split('.').pop()}));}
      } catch { fail(); }
    }
    signal.addEventListener('abort',fail);
    bridge.addEventListener('message',receivePart);
  });
}

export function useVideoDraft(client:CoreClient,store:DraftStore<Draft>,group:string,workspace:string|null,
  remote:boolean,draft:Draft|undefined,sending:boolean) {
  const [status,setStatus]=useState<{group:string;error?:string}>();
  const job=useRef<AbortController|null>(null);
  const newVersion=()=>remote?'remote':crypto.randomUUID?.()??'';
  const current=useRef({group,draft,remote,version:newVersion()});
  if(current.current.group!==group||current.current.draft!==draft||current.current.remote!==remote)
    current.current={group,draft,remote,version:newVersion()};
  const version=current.current.version;
  // A path left by a failed or interrupted import is never implicitly sent.
  const unresolved=!remote&&draft?.text!==draft?.plainVideoText&&draft?.text&&(pendingPath(draft.text,draft.pendingVideoPath)||ambiguousAudio(draft.text));
  const active=status?.group===group;
  const busy=active||!!unresolved;
  const error=active?status.error:unresolved?'媒体尚未附上。请选择文件或保留原文。':undefined;
  const discard=(videoId:string)=>void client.request('video.remove',{videoId}).catch(()=>{});
  const cancel=()=>{job.current?.abort();job.current=null;setStatus(undefined);};
  useLayoutEffect(()=>{setStatus(undefined);return ()=>{job.current?.abort();job.current=null;};},[group,store,remote]);
  useLayoutEffect(()=>{
    if(remote)return;
    function bind(e:Event) {
      const request=(e as CustomEvent<Attach>).detail;
      if(group!==request.id||version!==request.draftVersion||sending||(active&&!status?.error)||job.current||store.getSnapshot().get(group)!==draft)return;
      const next=bindClip(draft??{text:'',speaker:''},request);
      if(!next)return;
      store.update(group,()=>next);
      setStatus(undefined);
      if(request.action==='textOnly'||request.action==='remove')discard(request.videoId);
      e.preventDefault();
    }
    window.addEventListener('aliasagent:video-draft',bind);
    return ()=>window.removeEventListener('aliasagent:video-draft',bind);
  },[version,group,store,remote,active,status?.error,draft,sending]);

  function start(read:Promise<File>,match?:Match,controller=new AbortController()){
    job.current?.abort();
    job.current=controller;
    const original=store.getSnapshot().get(group);
    setStatus({group});
    void (async()=>{
      try{
        const file=await read;
        if(controller.signal.aborted)return;
        const uploaded:Info=await uploadVideo(client,file,group);
        const id=uploaded.videoId;
        if(controller.signal.aborted||store.getSnapshot().get(group)!==original){
          discard(id);
          if(!controller.signal.aborted)setStatus({group,error:'草稿已更改，请重新选择文件。'});
          return;
        }
        const next=bindClip(original??{text:'',speaker:''},{id:group,videoId:id,draftVersion:version,sha:uploaded.sha256,
          start:match?.start,end:match?.end});
        if(!next||!next.videos?.includes(id))discard(id);
        if(!next)throw Error('媒体路径与当前草稿不一致，请检查后重新选择。');
        store.update(group,()=>next);
        setStatus(undefined);
      }catch(e){if(!controller.signal.aborted)setStatus({group,error:String(e)});}
      finally{if(job.current===controller)job.current=null;}
    })();
  }
  return {version,busy,error,cancel(){
      cancel();
      if(draft?.text)store.update(group,current=>current===draft?{...current,plainVideoText:current.text,pendingVideoPath:undefined}:current??{text:'',speaker:''});
    },
    input(text:string,e:Event){
      cancel();
      const match=!remote && !sending && mp4(text);
      if(!match||match.path===draft?.pendingVideoPath)return;
      const controller=new AbortController();
      const file=receive(e,match.path,workspace,controller.signal);
      if(file)start(file,match,controller);
    },
    choose(file:File){start(Promise.resolve(file),busy?pendingPath(draft?.text??'',draft?.pendingVideoPath):undefined);},
    attach(videoId:string){
      if(current.current.group!==group||current.current.version!==version||busy||sending||store.getSnapshot().get(group)!==draft)
        throw Error('草稿已变化，请重试。');
      const next=bindClip(draft??{text:'',speaker:''},{id:group,videoId,draftVersion:version});
      if(!next)throw Error('无法加入草稿，请检查已有附件。');
      store.update(group,()=>next);
    },
    detach(videoId:string,action:'remove'|'textOnly'){
      store.update(group,current=>{
        if(!current)return {text:'',speaker:''};
        return bindClip(current,{id:group,draftVersion:version,videoId,action})??current;
      });
      if(action==='textOnly')discard(videoId);
    }};
}
