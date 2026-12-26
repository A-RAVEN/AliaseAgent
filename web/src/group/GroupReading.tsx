import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { CoreClient } from '../protocol';

type Mode = 'default' | 'all' | 'brief';
type Choice = {template:string; service:string; origin:string; model:string; confirmation:string};
type Prefs = {display:Mode; enabled:boolean; selected?:string; choices:Choice[]; scope:string};
type Result = {status:'available'|'pending'|'failed'|'ready'; text?:string; request?:string; message?:string;
  source:{groupId:string; clientSendId:string; seq:number; target:Choice}};

export function useGroupReading(client:CoreClient,groupId:string,anchor:()=>void) {
  const [saved,setSaved]=useState<{groupId:string; prefs:Prefs}>();
  const [preview,setPreview]=useState<{groupId:string; prefs:Prefs}>();
  const [choice,setChoice]=useState(0);
  const [error,setError]=useState('');
  const [tick,setTick]=useState(0);
  const serial=useRef(0);
  const prefs=saved?.groupId===groupId ? saved.prefs : undefined;
  const mode=prefs?.display ?? 'default';
  const prompt=preview?.groupId===groupId?preview.prefs:undefined;
  const selected=prompt?.choices[choice];
  async function update(action:string,args:Record<string,unknown>={}) {
    const id=++serial.current;
    setError('');
    try {
      const next=await client.request<Prefs>('group.reading',{groupId,action,...args});
      if(id!==serial.current || !Array.isArray(next?.choices)) return;
      if(action==='preview'){
        setChoice(Math.max(0,next.choices.findIndex(t=>t.template===next.selected)));
        setPreview({groupId,prefs:next});
      } else {
        setSaved({groupId,prefs:next});
        setTick(t=>t+1);
      }
    } catch {
      if(id!==serial.current)return;
      if(action==='state')setSaved(undefined);
      setError('阅读设置未能确认。若已启用精简，自动摘要可能仍在运行，请检查摘要设置。');
    }
  }
  useEffect(()=>{
    const refresh=()=>{void update('state')};
    if(!client.onReading)return;
    refresh();
    const stop=client.onReading?.(id=>{if(id===groupId)refresh()});
    const off=client.onEvent?.(e=>{if(e.type==='config.changed'){setSaved(undefined);refresh()}
      if(e.type==='group.work' && e.groupId===groupId && ['complete','withdraw','release','reopen','cancel','delete','fail','resolve','settle'].includes(String(e.data.action)))setTick(t=>t+1);});
    const disconnect=client.onStatus?.(s=>{if(s==='open')refresh();else {serial.current++;setSaved(undefined);setPreview(undefined)}});
    return ()=>{serial.current++;stop?.();off?.();disconnect?.()};
  },[client,groupId]);
  const change=(display:Mode,fromWorkspace=false)=>{
    if(!fromWorkspace && display==='brief'&&!prefs?.enabled){void update('preview');return}
    anchor();
    setPreview(undefined);
    if(!client.onReading && display!=='brief')setSaved({groupId,prefs:{choices:[],enabled:false,scope:'',...prefs,display}});
    if(client.onReading)void update('mode',{display});
  };
  const menu=<>
    <select aria-label="群聊阅读方式" className="min-h-8 rounded-card bg-surface px-2 text-xs text-accent"
      value={mode} onChange={e=>e.target.value==='settings'?void update('preview'):change(e.target.value as Mode)}>
      <option value="default">默认</option><option value="all">全部消息</option>{client.onReading && <option value="brief">精简</option>}
      {prefs?.enabled && <option value="settings">摘要设置</option>}
    </select>
    {error && <span role="status" className="text-xs text-muted">{error}</span>}
  </>;
  const panel=prompt && <div role="region" aria-label="摘要设置" className="space-y-2 rounded-card border border-line bg-surface-2 p-3 text-sm">
    {selected ? <>
      <div className="flex flex-wrap items-center gap-2">
        <label>用哪个模板生成摘要？
          <select className="max-w-full rounded-card bg-surface p-1" value={choice} onChange={e=>setChoice(Number(e.target.value))}>
            {prompt.choices.map((t,i)=><option key={t.template} value={i}>{t.template}</option>)}
          </select>
        </label>
        <span className="break-all">{selected.service} · {selected.model} · {selected.origin}</span>
      </div>
      <p>{prompt.scope}</p>
    </> : <p>没有可用的网关模板，仍显示原文。</p>}
    <div className="flex flex-wrap gap-4">
      {selected && <button type="button" className="text-accent" onClick={()=>{
        anchor();setPreview(undefined);
        void update('enable',{template:selected.template,confirmation:selected.confirmation,confirm:true});
      }}>同意发送并启用精简</button>}
      {prompt.enabled && <button type="button" onClick={()=>{anchor();setPreview(undefined);void update('disable')}}>停用摘要</button>}
      <button type="button" onClick={()=>setPreview(undefined)}>取消</button>
    </div>
  </div>;
  return {mode,change,menu,panel,tick,error};
}

export function BriefAnswer({client,groupId,send,seq,tick,locate,children}:{
  client:CoreClient;groupId:string;send:string;seq:number;tick:number;locate?:{seq:number};children:ReactNode
}){
  const [result,setResult]=useState<Result>();
  const [show,setShow]=useState(!!locate);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState(false);
  const serial=useRef(0);
  useEffect(()=>{if(locate)setShow(true)},[locate]);
  async function read(action:'get'|'generate'|'retry') {
    const id=++serial.current;
    setBusy(true);
    setError(false);
    try{
      const v=await client.request<Result>('group.reading',{groupId,clientSendId:send,seq,action,
        ...(action==='retry'?{request:result?.request}:{})});
      if(v?.source?.groupId!==groupId||v.source.clientSendId!==send||v.source.seq!==seq)throw new Error();
      if(id===serial.current)setResult(v);
    }catch{if(id===serial.current){setResult(undefined);setError(true)}}
    finally{if(id===serial.current)setBusy(false)}
  }
  useEffect(()=>{setResult(undefined);void read('get');return ()=>{serial.current++}},[client,groupId,send,seq,tick]);
  const ready=result?.status==='ready'&&result.text?.trim();
  return <>
    <div className="mb-1 flex flex-wrap items-center gap-2 text-xs text-muted">
      {ready && <>AI 摘要 · {result.source.target.model}
        <button type="button" className="text-accent" onClick={()=>setShow(!show)}>{show?'查看摘要':'查看原文'}</button></>}
      {error && <>当前无法生成摘要，显示原文。<button type="button" onClick={()=>void read('get')}>重新检查</button></>}
      {(busy||result?.status==='pending') && '正在读取摘要…'}
      {!busy && result?.status==='available' && <button type="button" className="text-accent" onClick={()=>void read('generate')}>生成这条摘要（可能收费）</button>}
      {!busy && result?.status==='failed' && <>{result.message}
        <button type="button" className="text-accent" onClick={()=>void read('retry')}>重试摘要（可能收费）</button></>}
    </div>
    {ready && !show ? <div data-brief-text className="whitespace-pre-wrap break-words">{result.text}</div> : children}
  </>;
}
