import { useEffect, useRef, useState } from 'react';
import type { CoreClient, GroupMemberSummary } from '../protocol';
import { Avatar,type AvatarData } from '../components/Avatar';
import { avatarSizes } from '../tokens';
import { userErrorMessage } from '../chat/userError';
import { Editor } from './GroupEditors';

interface Original {
  messageId: string;
  memberId: string;
  seq: number;
  author: string;
  authorId?:string;
  text?: string;
  retained: boolean;
  version: number;
  contentVersion?: string;
  valid: boolean;
  reason?: string;
}
interface Source {
  level: number;
  sourceRef: string;
  startSeq: number;
  endSeq: number;
  summary: string;
}
interface Page {
  items: Original[];
  nextCursor: string | null;
}
interface Library { items: Original[]; sources: Source[] }
type Props = {avatars?:Record<string,AvatarData>; client:CoreClient; sessionId:string; memberId:string};
const errorText = (err:unknown) => err instanceof Error ? err.message : String(err);
const link = 'rounded px-2 py-1 text-accent hover:underline disabled:opacity-50';
const label = (r:Original,avatars?:Props['avatars']) => {
  const image=r.authorId && avatars?.[r.authorId];
  return r.seq ? <span className="inline-flex items-center gap-1">{image&&<Avatar {...image} size={avatarSizes.bubble} label={r.author}/>}{`#${r.seq} · ${r.author}`}</span> : '原文不可用';
};

async function change({client, sessionId, memberId}:Props, row:Original, retained:boolean) {
  return client.request<{items:Original[];preview:{excessTokens:number}[]}>('context.retention.set', {
    sessionId,memberId,messageId:row.messageId,expectedVersion:row.version,retained,
    ...(retained ? {contentVersion:row.contentVersion} : {}),
  });
}

export function gatewayMember(member:GroupMemberSummary) {
  return member.removedAt == null && !member.effective?.error &&
    !['codex','antigravity'].includes(member.effective?.providerKind ?? '');
}

export function KeepMessage({avatars,client,sessionId,memberId,messageId,members,onClose}:Props & {
  members:GroupMemberSummary[]; messageId:string; onClose:()=>void;
}) {
  const [target, select] = useState(memberId);
  const [row,setRow] = useState<Original>();
  const [error,setError] = useState('');
  const [reload,setReload] = useState(0);
  const [notice,setNotice] = useState('');
  useEffect(()=>{
    let current=true;
    setError('');
    setNotice('');
    setRow(undefined);
    client.request<Original>('context.retention.get',{sessionId,memberId:target,messageId})
      .then(value=>{if(current)setRow(value);})
      .catch(e=>{if(current)setError(userErrorMessage(e));});
    return ()=>{current=false;};
  },[client,sessionId,target,messageId,reload]);
  const selected = row?.memberId === target && row.messageId === messageId ? row : undefined;
  return <Editor title="保留原文" testId="keep-message" action={selected?.retained ? '解除保留' : '保留'}
    blocked={!selected} onClose={onClose} onSave={async()=>{
      if(!selected) return false;
      try {
        const saved=await change({client,sessionId,memberId:target},selected,!selected.retained);
        const excess=saved.preview?.[0]?.excessTokens;
        if(excess>0){
          setNotice(`已保留。当前估算超出 ${excess} tokens，请先解除部分保留再发送。`);
          setRow(saved.items[0]);
          return false;
        }
      } catch(e) {
        const data = (e as {data?: {excessTokens?:number; releasableMessageIds?:string[]}})?.data;
        if (data?.excessTokens && errorText(e).includes('context_retention_budget')) {
          const n=data.releasableMessageIds?.length ?? 0;
          setNotice(`超出 ${data.excessTokens} tokens，本次未保留。` +
            (n ? `可在原文列表解除其他 ${n} 条保留后再试。` : '请缩短原文或增大上下文窗口。'));
          return false;
        }
        setRow(undefined);setError(userErrorMessage(e));return false;
      }
    }}>
    <p className="text-muted">压缩聊天记录后，所选成员仍能逐字看到这条消息。保留的文字占用上下文。</p>
    <div className="flex flex-wrap gap-2" role="group" aria-label="选择成员">
      {members.map(m=><button type="button" key={m.id} aria-pressed={target===m.id}
        className="rounded-card border border-line px-3 py-2 aria-pressed:border-accent aria-pressed:text-accent"
        onClick={()=>select(m.id)}>{m.name}</button>)}
    </div>
    {error ? <p role="alert">{error}<button type="button" className={link} onClick={()=>setReload(n=>n+1)}>重新读取</button></p>
      : selected ? <div className="space-y-1">
        <div className="text-xs text-muted">{label(selected,avatars)} {selected.retained && '· 已保留'}</div>
        <blockquote className="max-h-40 overflow-auto whitespace-pre-wrap border-l-2 border-accent pl-3 [overflow-wrap:anywhere]">{selected.reason ?? selected.text}</blockquote>
      </div> : <p role="status">正在核对原文…</p>}
    {notice && <p role="alert" className="text-warn">{notice}</p>}
  </Editor>;
}

type Navigation = {origin?: {sourceRef?:string} | null};
function PageView({avatars,client,sessionId,memberId,source,origin}:Props & Navigation & {source:Source}) {
  const detail=useRef<HTMLDetailsElement>(null);
  useEffect(()=>{
    if(origin?.sourceRef===source.sourceRef && detail.current) detail.current.open=true;
  },[origin,source.sourceRef]);
  const [page,setPage]=useState<Page>();
  const [error,setError]=useState('');
  const [busy,setBusy]=useState(false);
  const pending=useRef(false);
  async function load(cursor?:string){
    if(pending.current) return;
    pending.current=true;
    setBusy(true);setError('');
    try {
      const next=await client.request<Page>('context.source.read',{sessionId,memberId,sourceRef:source.sourceRef,...(cursor?{cursor}:{})});
      setPage(next);
    } catch(e) {setPage(undefined);setError(userErrorMessage(e));}
    finally {pending.current=false;setBusy(false);}
  }
  return <details ref={detail} className="py-1" onToggle={e=>{
    if(e.currentTarget.open) void load();
    else setPage(undefined);
  }}>
    <summary className="cursor-pointer py-1">第 {source.level} 层 · #{source.startSeq}–{source.endSeq}　{source.summary}</summary>
    {error && <p role="alert">{error}<button type="button" className={link} onClick={()=>void load()}>重新核对</button></p>}
    <div className="max-h-60 overflow-auto" key={page?.nextCursor ?? "end"}>
    {busy ? <p role="status">读取原话…</p> : page?.items.map(item=><blockquote key={item.messageId}
      className="my-2 whitespace-pre-wrap border-l-2 border-line pl-2 [overflow-wrap:anywhere]">
      <span className="block text-muted">{label(item,avatars)}</span>{item.text}
    </blockquote>)}
    </div>
    {page?.nextCursor && <button className={link} type="button" disabled={busy}
      onClick={()=>void load(page.nextCursor!)}>下一页原文</button>}
  </details>;
}

export function ContextSources(props:Props & Navigation & {revision?:string; jump:(seq:number)=>void; loaded:Set<number>}) {
  const {client,sessionId,memberId,revision}=props;
  const [library,setLibrary]=useState<Library>();
  const [refresh,reload]=useState(0);
  const [error,setError]=useState('');
  const [saving,setSaving]=useState(false);
  const lock=useRef(false);
  useEffect(()=>client.onEvent?.(event=>{
    if(event.type==='context.retention.changed' && event.sessionId===sessionId &&
       event.memberId===memberId && !lock.current) reload(n=>n+1);
  }),[client,sessionId,memberId]);
  useEffect(()=>{
    let current=true;
    setLibrary(undefined);
    setError('');
    Promise.resolve(client.request<Library>('context.retention.list',{sessionId,memberId}))
      .then(data=>{if(current && data?.items && data?.sources)setLibrary(data);})
      .catch(e=>{if(current)setError(userErrorMessage(e));});
    return ()=>{current=false;};
  },[client,sessionId,memberId,revision,refresh,props.origin]);
  async function release(row:Original){
    if(lock.current)return;
    lock.current=true; setSaving(true);setError('');
    try{await change(props,row,false);}
    catch(e){setError(userErrorMessage(e));}
    finally{lock.current=false;setSaving(false);reload(n=>n+1);}
  }
  if(!error && !library?.items.length && !library?.sources.length)return null;
  return <div className="mb-3 space-y-2 rounded-card border border-line p-3 text-xs [overflow-wrap:anywhere]">
    {error && <div role="alert">{error}<button className={link} type="button" onClick={()=>{setError('');reload(n=>n+1);}}>重新读取</button></div>}
    {!!library?.items.length && <div>
      <h3 className="font-semibold">保留原文 · {library.items.length}</h3>
      {library.items.map(row=><div key={row.messageId} className="mt-2">
        <div className="flex flex-wrap items-center">
          <span className="mr-auto text-muted">{label(row,props.avatars)}</span>
          {row.valid && <button type="button" className={link} onClick={()=>props.jump(row.seq)}>定位</button>}
          <button type="button" className={link} disabled={saving} onClick={()=>void release(row)}>解除保留</button>
        </div>
        {row.valid ? <div className="max-h-24 overflow-auto whitespace-pre-wrap">{row.text}</div> : <span className="text-warn">{row.reason}</span>}
      </div>)}
    </div>}
    {!!library?.sources.length && <div>
      <h3 className="font-semibold">摘要来源 · {library.sources.length}</h3>
      {library.sources.map(source=><PageView key={source.sourceRef} {...props} source={source}/>)}
    </div>}
  </div>;
}
