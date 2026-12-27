import {useEffect,useRef,useState} from 'react';
import type {CoreClient} from '../protocol';

type Row = {damaged?:boolean;
  seq:number; kind:string; restricted?:boolean; createdAt?:number; bytes:number; attemptId:string;
  clientSendId?:string; callId?:string; sha256:string; base64?:string; nextOffset?:number|null;
};
type Page = {gap?:string;unresolved?:number;events:Row[]; nextCursor:number|null; incomplete:number; legacy:number};
type Scope = {client:CoreClient; sessionId:string; memberId:string;view?:"summaries"|"revisions"};
const HEX_PREVIEW_BYTES = 16 * 1024;
const names:Record<string,string> = {
  'summary.l1':'一级摘要','summary.l2':'二级摘要','message.revision':'消息修订前版本',
  'summary.unavailable':'未保存摘要正文，仅有历史信息',
  'media.extracted':'工具提取的媒体','tool.dispatch':'执行参数','summary.sources':'摘要来源',
  'summary.validation':'摘要校验','summary.decision':'摘要采用记录','http.status':'网关状态',
  'external.request':'外部请求','external.started':'外部执行开始','external.finished':'外部执行结束',
  dispatch:'准备发送',request:'发给模型的正文',uploaded:'发送确认',snapshot:'当次上下文',
  response:'收到的响应片段',terminal:'模型响应结束',finished:'请求结果',
  'tool.requested':'模型请求工具','tool.started':'开始执行工具','tool.result':'工具执行结果',
  'tool.output':'工具原始返回','tool.refused':'未执行的工具','control.accepted':'协作决定',
  'step.finished':'步骤结果','message.private':'成员私有消息','message.public':'公开消息',
  'external.unbound':'尚未归属的外部片段（受保护）','external.in':'外部执行器返回原文','external.intent':'发往外部执行器的内容','external.event':'外部成员事件'
};

function formatHexSlice(chunks:Uint8Array[], limit:number):{text:string;shown:number;total:number}{
  const total=chunks.reduce((sum,c)=>sum+c.length,0);
  const shown=Math.min(limit,total);
  const parts:string[]=[];
  let left=shown;
  for(const bytes of chunks){
    if(left<=0) break;
    const take=Math.min(left,bytes.length);
    for(let i=0;i<take;i++) parts.push(bytes[i].toString(16).padStart(2,'0'));
    left-=take;
  }
  return {text:'原始字节（十六进制）\n'+parts.join(' '),shown,total};
}

function Original({row,client,sessionId,memberId,view}:Scope & {row:Row}) {
  const [raw,setRaw]=useState<string>();
  const [binary,setBinary]=useState<Uint8Array[]>();
  const [hexLimit,setHexLimit]=useState(HEX_PREVIEW_BYTES);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState('');
  const tokenRef=useRef(0);
  useEffect(()=>()=>{tokenRef.current++;},[]);
  async function load(){
    const token=++tokenRef.current;
    setBusy(true);
    setError('');
    try {
      const decoder=new TextDecoder('utf-8',{fatal:true,ignoreBOM:true});
      const chunks:Uint8Array[]=[];
      let offset=0;
      for (;;) {
        if(tokenRef.current!==token) return;
        const page=await client.request<Page>('context.history',{sessionId,memberId,view,eventSeq:row.seq,offset});
        if(tokenRef.current!==token) return;
        const item=page.events[0];
        if(item?.seq!==row.seq || item.sha256!==row.sha256 || item.base64===undefined) throw Error('原件不匹配');
        const bytes=Uint8Array.from(atob(item.base64),c=>c.charCodeAt(0));
        chunks.push(bytes);
        offset+=bytes.length;
        if(item.nextOffset==null) break;
        if(!bytes.length || item.nextOffset!==offset) throw Error('原件分页不连续');
      }
      if(tokenRef.current!==token) return;
      if(offset!==row.bytes) throw Error('原件长度不符');
      try {
        setBinary(undefined);
        setRaw(chunks.map(bytes=>decoder.decode(bytes,{stream:true})).join('')+decoder.decode());
      } catch {
        setBinary(chunks);
        setHexLimit(HEX_PREVIEW_BYTES);
        setRaw(undefined);
      }
    } catch(e){
      if(tokenRef.current===token) setError(String(e));
    } finally {
      if(tokenRef.current===token) setBusy(false);
    }
  }
  if(row.restricted) return <p>记录 {row.seq} · 涉及受保护的配置，正文不可见。</p>;
  const hexView=binary?formatHexSlice(binary,hexLimit):null;
  return <details onToggle={e=>{
    if(e.currentTarget.open){
      if(raw===undefined && binary===undefined && !busy) void load();
    } else if(busy){
      tokenRef.current++;
      setBusy(false);
    }
  }}>
    <summary>{row.createdAt ? new Date(row.createdAt).toLocaleString() : "记录 "+row.seq} · {names[row.kind]??row.kind} · {row.bytes} 字节</summary>
    <p className="break-all text-muted">记录 {row.seq} {row.attemptId && ' · 请求 '+row.attemptId} {row.callId && ' · 调用 '+row.callId}</p>
    {busy && '正在读取…'}
    {error && <p role="alert">{error} <button onClick={load}>重试</button></p>}
    {raw!==undefined && <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-all">{raw}</pre>}
    {hexView && <>
      <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-all">{hexView.text}</pre>
      {hexView.shown<hexView.total && <p>已显示 {hexView.shown} / {hexView.total} 字节 <button type="button" onClick={()=>setHexLimit(v=>v+HEX_PREVIEW_BYTES)}>继续显示更多字节</button></p>}
    </>}
  </details>;
}

type Filter = Pick<Row,'clientSendId'> & {attemptId?:string};
export function History(props:Scope){
  return <MemberHistory key={JSON.stringify([props.sessionId,props.memberId])} {...props}/>;
}
function MemberHistory(props:Scope){
  const [filter,select]=useState<Filter>({});
  const [view,setView]=useState<Scope["view"]>();
  const [open,setOpen]=useState(false);
  return <details className="my-2 text-xs" onToggle={e=>setOpen(e.currentTarget.open)}>
    <summary>查看历次请求与工具记录</summary>
    <select aria-label="历史类型" value={view??""} onChange={e=>{select({});setView((e.target.value||undefined) as Scope["view"]);}}>
      <option value="">历次请求与工具记录</option>
      <option value="summaries">已保存的摘要</option>
      <option value="revisions">消息修订记录</option>
    </select>
    {filter.attemptId && <span> · 当前请求 {filter.clientSendId && <button type="button" onClick={()=>select({clientSendId:filter.clientSendId})}>返回本次发送</button>}</span>}
    {filter.clientSendId && !filter.attemptId && <span> · 当前发送</span>}
    {(filter.clientSendId || filter.attemptId) && <button type="button" className="ml-2" onClick={()=>select({})}>查看全部记录</button>}
    {open && <HistoryPage key={JSON.stringify([view,filter])} {...props} view={view} filter={filter} select={select}/>}
  </details>
}
function HistoryPage({filter,select,...props}:Scope & {filter:Filter;select:(value:Filter)=>void}){
  const {client,sessionId,memberId}=props;
  const [page,setPage]=useState<Page>();
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState('');
  async function load(cursor=0){
    setBusy(true);
    setError('');
    try {
      const next=await client.request<Page>('context.history',{sessionId,memberId,view:props.view,...filter,cursor});
      setPage({...next,events:[...(cursor && page?page.events:[]),...next.events]});
    } catch(e){setError(String(e));} finally{setBusy(false);}
  }
  useEffect(()=>{void load()},[]);
  return <div className="my-2 text-xs">
    {page?.gap && <p role="alert">{page.gap}</p>}
    {!!page?.unresolved && <p role="alert">有 {page.unresolved} 次操作还没有结果，请先核对执行情况，避免重复操作。</p>}
    {!!page?.legacy && <p>有 {page.legacy} 次旧请求未保存原件，仍可查看已有用量。</p>}
    {!!page?.incomplete && <p role="alert">有 {page.incomplete} 次请求尚无完整结果，未自动重发。</p>}
    {page?.events.length===0 && !page.legacy && !page.incomplete && <p>暂无此类记录。</p>}
    {page?.events.map((row,i)=>{
      const prior=page.events[i-1];
      return <div key={row.seq}>
        {!props.view && !filter.attemptId && row.attemptId && prior?.attemptId!==row.attemptId &&
          <div className="flex gap-2 mt-2">
            {row.clientSendId && !filter.clientSendId && prior?.clientSendId!==row.clientSendId &&
              <button type="button" onClick={()=>select({clientSendId:row.clientSendId})}>只看这次发送</button>}
            <button type="button" onClick={()=>select({clientSendId:row.clientSendId,attemptId:row.attemptId})}>只看这次请求</button>
          </div>}
        {row.damaged?<p role="alert">摘要 {row.seq} 原件缺失或损坏。</p>:<Original {...props} row={row}/>}
      </div>;
    })}
    {error && <p role="alert">{error}</p>}
    {busy?'正在读取…':<button type="button" onClick={()=>void load(page?.nextCursor??0)}>{error?'重试':page?.nextCursor?'继续查看':'刷新'}</button>}
  </div>;
}
