import {useEffect,useState,useRef} from 'react';
import type {GroupViewProps} from './GroupView';

type Props=Pick<GroupViewProps,'group'|'sessions'|'client'|'onReload'|'onError'|'onNavigate'|'remote'|'editorRequest'>;
export function failureReason(code:string){
  switch(code){
    case 'stopped':return '接收方已停止';
    case 'omitted':return '通知未进入模型上下文';
    case 'dispatch_failed':return '接收方暂时无法启动';
    default:return '接收方未能收到通知';
  }
}
export function Participants({group,sessions,client,onReload,onError,onNavigate,remote,editorRequest}:Props){
  const [opened,open]=useState('');
  const [confirm,setConfirm]=useState<'transfer'|'revoke'>();
  const [busy,setBusy]=useState(false);
  const current=useRef<HTMLDivElement>(null);
  const list=group.externalParticipants?.filter(p=>!p.revokedAt)??[];
  const select=(id:string)=>{open(id);setConfirm(undefined)};
  useEffect(()=>{
    const e=editorRequest?.editor;
    if(e?.target==='groupParticipant' && e.id===group.id){
      select(e.participantId??'');
      editorRequest?.done();
    }
  },[editorRequest,group.id]);
  useEffect(()=>{current.current?.scrollIntoView?.({block:'nearest'})},[opened]);
  if(!list.length)return null;
  const update=async(participantId:string)=>{
    if(busy||!confirm||remote)return;
    setBusy(true);
    try{
      const transfer=confirm==='transfer';
      await client.request(transfer?'group.owner.transfer':'group.participant.revoke',
        {groupId:group.id,participantId,...(transfer&&{expectedOwnerMemberId:group.ownerMemberId})});
      select('');await onReload();
    } catch(e){onError(String(e))} finally{setBusy(false)}
  };
  return <section aria-label="外部参与者" className="mt-4 space-y-2 text-xs">
    <h2 className="font-semibold text-muted">外部参与者（{list.length}）</h2>
    {list.map(p=>{
      const source=sessions?.find(s=>s.id===p.sourceGroupId && s.kind==='group');
      const owner=group.ownerMemberId===p.id;
      const show=opened===p.id;
      return <div key={p.id} ref={show?current:undefined} className="rounded-card border border-line p-2 [overflow-wrap:anywhere]">
        <button type="button" className="w-full text-left" aria-expanded={show} onClick={()=>select(show?'':p.id)}>
          <span className="float-right text-muted">{show?'▴':'▾'}</span>
          <strong className="text-sm">{p.name}</strong>{owner&&<span className="ml-2 text-accent">外部群主</span>}
          <span className="mt-1 block truncate text-muted" title={source?.title}>{source?'来自 '+source.title:'外部参与者'}</span>
        </button>
        {show&&<div className="mt-2 space-y-2" data-participant={p.id} data-target-group={group.id}>
          <p>{[p.read&&'读取',p.send&&'发言',p.delegate&&'委托'].filter(Boolean).join(' · ')||'暂无权限'}</p>
          {p.mentionFailure&&<p>上次点名未送达，{failureReason(p.mentionFailure)}。原消息仍在本群，可重新点名。</p>}
          <div className="flex flex-wrap gap-3">
            {source&&onNavigate&&<button className="text-accent" onClick={()=>void onNavigate(source.id).catch(e=>onError(String(e)))}>查看归属群</button>}
            {!remote&&!owner&&!confirm&&<>
              {p.read&&p.send&&p.delegate&&<button onClick={()=>setConfirm('transfer')}>转让群主</button>}
              <button className="text-danger" onClick={()=>setConfirm('revoke')}>撤销参与</button>
            </>}
          </div>
          {!remote&&!owner&&confirm&&<div className="space-y-2">
            <p>{confirm==='transfer'?'转让后将由 '+p.name+' 在归属群派工和验收。':'撤销后 '+p.name+' 将失去本群访问权限。历史消息保留。'}</p>
            <button disabled={busy} className="mr-3" onClick={()=>setConfirm(undefined)}>取消</button>
            <button disabled={busy} className="text-danger" onClick={()=>void update(p.id)}>确认{confirm==='transfer'?'转让':'撤销'}</button>
          </div>}
        </div>}
      </div>
    })}
  </section>
}
