import { useLayoutEffect, useRef, useState } from 'react';
import { uploadVideo, type Info } from '../components/Video';
import type { CoreClient } from '../protocol';
import type { DraftStore } from '../chat/drafts';
import type { GroupComposerDraft as Draft } from './GroupView';

export type Clip = {sha?:string; original?:string; at?:number};
export type Attach = {id:string;draftVersion:string;videoId:string;action?:'attach'|'remove'|'textOnly';text?:string;start?:number;end?:number;sha?:string};
type Match = {start:number;end:number;path:string};
type ReadEvent=Event & {takeLocalMp4?:(token:string,path:string,workspace:string|null)=>boolean};
type Bridge=EventTarget & {postMessage:(v:unknown)=>void};
const max=32*1024*1024;

// Restrict recognition to an unambiguous standalone path or a delimited
// argument in a short question. Never scan rendered conversation text.
export function mp4(text:string):Match|undefined {
  if (text.length>4096 || /[\r\n`<>|*=\u0000-\u001f]|:\/\//u.test(text) ||
      (text.match(/\.mp4/gi)?.length??0)!==1) return;
  const line=text.trim();
  if (/^(?:代码|示例|日志|错误|命令|路径示例|输出|\d{4}-\d\d-\d\d|\d+:\d+|\[)/.test(line))return;
  const match=/^(?:(?![a-z]:[\\/]|["“']|\.{1,2}[\\/])(.{1,120}?(?:[：:，,？?！!\s]|(?=["“']))))?(["“']?)((?:[A-Za-z]:[\\/]|\.{1,2}[\\/])?[^"“”'：?？!！]+?\.mp4)(["”']?)(.*)$/iu.exec(line);
  if(!match)return;
  const [,prefix='',open,path,close,end]=match;
  if((open==='“'?'”':open)!==close || /^[\\/]/.test(path) || /[:]/.test(path.replace(/^[a-z]:[\\/]/i,'')) ||
      path.trim()!==path || (end && !/^(?:[，。！？?,\s]|\.(?:\s|$))/.test(end)) ||
      /^(?:INFO|TRACE|DEBUG|WARN|ERROR|LOG|PS\b|[>$#\[])/i.test(prefix) ||
      /(?:^|\s)(?:ffmpeg|ffprobe|cat|type|dir|copy|echo|start|python|cmd|powershell|Get-\w+)\s/i.test(prefix) ||
      (prefix && !/[：:，,？?！!]/u.test(prefix) && !/[\u4e00-\u9fff]/.test(prefix) && !/[?？]/.test(end)) ||
      (!open && !/^(?:[a-z]:[\\/]|\.{1,2}[\\/])/i.test(path) && /[\s]/.test(path)))return;
  const start=text.indexOf(line)+prefix.length;
  return {start,end:start+open.length+path.length+close.length,path};
}

// Editing surrounding prose can invalidate recognition, but does not
// authorize sending a previously identified path or another disk read.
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

export function bindClip(d:Draft,p:Attach):Draft|undefined {
  const videos=d.videos??[], clips={...d.clips};
  const id=p.videoId;
  if(p.action==='remove'||p.action==='textOnly'){
    if(!videos.includes(id))return;
    const clip=clips[id];
    let text=d.text;
    if(p.action==='textOnly'){
      if(!clip?.original)return;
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
    const found=pendingPath(text,d.pendingVideoPath);
    if(!found||found.start!==p.start||found.end!==p.end)return;
    item.at=found.start;
    item.original=text.slice(found.start,found.end);
    text=text.slice(0,found.start)+text.slice(found.end);
  }
  const existing=videos.find(v=>v===id||p.sha&&clips[v]?.sha===p.sha);
  if(!existing && videos.length>=4)return;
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
        if(part.done){stop();resolve(new File(parts,path.split(/[\\/]/).pop()!,{type:'video/mp4'}));}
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
  const unresolved=!remote&&draft?.text!==draft?.plainVideoText&&draft?.text&&pendingPath(draft.text,draft.pendingVideoPath);
  const active=status?.group===group;
  const busy=active||!!unresolved;
  const error=active?status.error:unresolved?'尚未附上视频。请选择文件，或仅发文字。':undefined;
  const discard=(videoId:string)=>void client.request('video.remove',{videoId}).catch(()=>{});
  const cancel=()=>{job.current?.abort();job.current=null;setStatus(undefined);};
  useLayoutEffect(()=>{setStatus(undefined);return ()=>{job.current?.abort();job.current=null;};},[group,store,remote]);
  useLayoutEffect(()=>{
    if(remote)return;
    function bind(e:Event) {
      const request=(e as CustomEvent<Attach>).detail;
      if(group!==request.id||version!==request.draftVersion||sending||active||job.current||store.getSnapshot().get(group)!==draft)return;
      const next=bindClip(draft??{text:'',speaker:''},request);
      if(!next)return;
      store.update(group,()=>next);
      if(request.action==='textOnly'||request.action==='remove')discard(request.videoId);
      e.preventDefault();
    }
    window.addEventListener('aliasagent:video-draft',bind);
    return ()=>window.removeEventListener('aliasagent:video-draft',bind);
  },[version,group,store,remote,active,draft,sending]);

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
          if(!controller.signal.aborted)setStatus({group,error:'草稿已更改，请重新选择视频。'});
          return;
        }
        const next=bindClip(original??{text:'',speaker:''},{id:group,videoId:id,draftVersion:version,sha:uploaded.sha256,
          start:match?.start,end:match?.end});
        if(!next||!next.videos?.includes(id))discard(id);
        if(!next)throw Error('每条消息最多附上四个视频，请检查草稿。');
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
    detach(videoId:string,action:'remove'|'textOnly'){
      store.update(group,current=>{
        if(!current)return {text:'',speaker:''};
        return bindClip(current,{id:group,draftVersion:version,videoId,action})??current;
      });
      if(action==='textOnly')discard(videoId);
    }};
}
