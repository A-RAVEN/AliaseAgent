import {useEffect,useState,useRef} from 'react';
import {Avatar} from '../components/Avatar';
import {avatarSizes} from '../tokens';
import type {GroupViewProps} from './GroupView';

type Props=Pick<GroupViewProps,'memberAvatars'|'group'|'sessions'|'client'|'onReload'|'onError'|'onNavigate'|'remote'|'editorRequest'>;
export function failureReason(code:string){
  switch(code){
    case 'stopped':return '接收方已停止';
    case 'omitted':return '通知未进入模型上下文';
    case 'dispatch_failed':return '接收方暂时无法启动';
    default:return '接收方未能收到通知';
  }
}
export function Participants({memberAvatars={},group,sessions,client,onReload,onError,onNavigate,remote,editorRequest}:Props){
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
  const [invite,setInvite]=useState(false);
  const [chosen,choose]=useState('');
  const [scope,setScope]=useState('read');
  const available=remote?[]:group.availableCallers??[];
  // 已归档群（change `add-isolated-caller-group-lifecycle` D4）：界面仅保留只读回看，
  // 不再开放邀请/转让/撤销入口。
  const archived=Boolean(group.archivedAt);
  const locked=remote||archived;
  const selected=available.find(c=>c.callerId===chosen);
  useEffect(()=>{
    if(invite&&!selected){setInvite(false);choose('');setScope('read')}
  },[invite,selected]);
  if(!list.length&&!available.length)return null;
  const grant=async()=>{
    if(!selected||busy||locked)return;
    setBusy(true);
    try {
      await client.request('group.participant.grant',{groupId:group.id,callerId:selected.callerId,
        read:scope!=='post',send:scope!=='read',delegate:scope==='delegate'});
      setInvite(false);setScope('read');choose('');await onReload();
    }catch(e){onError(String(e))}finally{setBusy(false)}
  };
  const update=async(participantId:string)=>{
    if(busy||!confirm||locked)return;
    setBusy(true);
    try{
      const transfer=confirm==='transfer';
      await client.request(transfer?'group.owner.transfer':'group.participant.revoke',
        {groupId:group.id,participantId,...(transfer&&{expectedOwnerMemberId:group.ownerMemberId})});
      select('');await onReload();
    } catch(e){onError(String(e))} finally{setBusy(false)}
  };
  return <section aria-label="外部参与者" className="mt-4 space-y-2 text-xs">
    <div className="flex items-center justify-between gap-2">
      <h2 className="font-semibold text-muted">外部参与者（{list.length}）</h2>
      {!archived&&!!available.length&&!invite&&<button type="button" className="text-accent"
        onClick={()=>{choose(available[0].callerId);setScope('read');setInvite(true)}}>邀请应用外 Agent</button>}
    </div>
    {invite&&selected&&!archived&&<fieldset disabled={busy||archived} className="space-y-2 rounded-card border border-line p-2">
      <label className="block">邀请到「{group.title}」
        <select className="block w-full bg-panel p-1" aria-label="应用外调用者" value={chosen}
          onChange={e=>{choose(e.target.value);setScope('read')}}>
          {available.map(c=><option key={c.callerId} value={c.callerId}>{c.name}</option>)}
        </select>
      </label>
      <select aria-label="参与权限" className="block w-full bg-panel p-1" value={scope} onChange={e=>setScope(e.target.value)}>
        <option value="read">只读</option><option value="post">只发言</option>
        <option value="both">读取和发言</option><option value="delegate">读取、发言和委托</option>
      </select>
      <p>{scope==='post'?'不能读取群消息。':'只可读取加入后的公开消息。'}
        {scope!=='read'&&'点名可能唤醒其他群的模型并产生费用。'}
        {scope==='delegate'&&'委托还会请求本群模型回复，可能产生费用。'}</p>
      <button onClick={()=>setInvite(false)}>取消</button>
      <button className="ml-3 text-accent" onClick={()=>void grant()}>邀请 {selected.name}</button>
    </fieldset>}
    {list.map(p=>{
      const source=sessions?.find(s=>s.id===p.sourceGroupId && s.kind==='group');
      const owner=group.ownerMemberId===p.id;
      const outside=p.sourceKind==='independent';
      const image=memberAvatars[p.id]??{source:'identicon' as const,dataUrl:null,seed:p.avatarSeed??p.id};
      const show=opened===p.id;
      return <div key={p.id} ref={show?current:undefined} className="rounded-card border border-line p-2 [overflow-wrap:anywhere]">
        <button type="button" className="w-full text-left" aria-expanded={show} onClick={()=>select(show?'':p.id)}>
          <span className="float-right text-muted">{show?'▴':'▾'}</span>
          <span className="float-left mr-2"><Avatar {...image} size={avatarSizes.member} label={p.name} testId={'participant-avatar-'+p.id}/></span>
          <strong className="text-sm">{p.name}</strong>
          {outside && (
            <span
              data-testid={'participant-presence-' + p.id}
              data-online={p.online ? 'true' : 'false'}
              className={p.online ? 'ml-2 inline-flex items-center gap-1 text-accent' : 'ml-2 inline-flex items-center gap-1 text-muted'}
            >
              <span
                aria-hidden="true"
                className={p.online ? 'inline-block h-2 w-2 rounded-full bg-ok' : 'inline-block h-2 w-2 rounded-full bg-muted'}
              />
              {p.online ? '在线' : '离线'}
            </span>
          )}
          {owner&&<span className="ml-2 text-accent">外部群主</span>}
          <span className="mt-1 block truncate text-muted" title={source?.title}>{outside?'应用外':source?'来自 '+source.title:'外部参与者'}</span>
        </button>
        {show&&<div className="mt-2 space-y-2" data-participant={p.id} data-target-group={group.id}>
          <p>{[p.read&&'读取',p.send&&'发言',p.delegate&&'委托'].filter(Boolean).join(' · ')||'暂无权限'}</p>
          {outside&&p.read&&<p>只可读取加入后的公开消息</p>}
          {p.mentionFailure&&<p>上次点名未送达，{failureReason(p.mentionFailure)}。原消息仍在本群，可重新点名。</p>}
          <div className="flex flex-wrap gap-3">
            {source&&onNavigate&&<button className="text-accent" onClick={()=>void onNavigate(source.id).catch(e=>onError(String(e)))}>查看归属群</button>}
            {!locked&&!owner&&!confirm&&<>
              {!outside&&p.read&&p.send&&p.delegate&&<button onClick={()=>setConfirm('transfer')}>转让群主</button>}
              <button className="text-danger" onClick={()=>setConfirm('revoke')}>撤销参与</button>
            </>}
          </div>
          {!locked&&!owner&&confirm&&<div className="space-y-2">
            <p>{confirm==='transfer'?'转让后将由 '+p.name+' 在归属群派工和验收。':'撤销后 '+p.name+' 将失去本群访问权限。历史消息保留。'}</p>
            <button disabled={busy} className="mr-3" onClick={()=>setConfirm(undefined)}>取消</button>
            <button disabled={busy} className="text-danger" onClick={()=>void update(p.id)}>确认{confirm==='transfer'?'转让':'撤销'}</button>
          </div>}
        </div>}
      </div>
    })}
  </section>
}
