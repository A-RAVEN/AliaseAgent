import { childMemberName } from './childMemberName';
import { useEffect, useRef, useState } from 'react';
import type { GroupSummary } from '../protocol';
import type { GroupViewProps } from './GroupView';

type Props = Pick<GroupViewProps, 'group' | 'sessions' | 'remote' | 'onNavigate' | 'client' | 'templates' | 'onReload' | 'onError' | 'editorRequest'>;
const status: Record<string, string> = {
  accepted: '已接收', running: '执行中', completed: '已完成', failed: '失败',
  cancelled: '已取消', interrupted: '中断', superseded: '已替换',
};
const control = 'min-h-8 max-w-full rounded-card border border-line bg-bg px-2 py-1';
const link = 'text-accent hover:underline';

export function GroupLinks({ editorRequest, group, sessions = [], remote, onNavigate, client, templates, onReload, onError }: Props) {
  const [groups, setGroups] = useState<GroupSummary[]>([]);
  const [busy, setBusy] = useState(false);
  const [source, setSource] = useState('');
  const [intent,setIntent] = useState<'child' | 'move' | 'grant'>();
  const [title,setTitle] = useState<string>();
  const [memberName,setMemberName] = useState<string>();
  const [choice,setChoice] = useState('');
  const [creator, setCreator] = useState('');
  const eligible = group.members.filter(m=>!m.removedAt);
  const selected = creator ? eligible.find(m=>m.id===creator) : eligible[0];
  const template = choice ? templates.includes(choice) ? choice : '' : templates[0] ?? '';
  const naming = childMemberName(template, selected?.name ?? '', [], memberName);
  const key = useRef('');
  const groupId = group.id;
  const [touched,setTouched]=useState(false);
  const disclosure=useRef<HTMLDetailsElement>(null);
  useEffect(()=>{
    const target=editorRequest?.editor;
    if (!editorRequest || target?.target!=='groupChild' || target.id!==groupId) return;
    if (!remote && !busy && !touched) {
      if (target.action==='close') {
        if(intent==='child'){
          setIntent(undefined);
          if(disclosure.current)disclosure.current.open=false;
        }
      } else if(target.templateName && templates.includes(target.templateName) &&
          group.members.some(m=>m.id===target.sourceMemberId && !m.removedAt)) {
        setCreator(target.sourceMemberId!);setChoice(target.templateName);setMemberName(undefined);setTitle(undefined);
        key.current='';setIntent('child');
        if(disclosure.current)disclosure.current.open=true;
      }
    }
    editorRequest.done();
  },[editorRequest,groupId,remote,busy,touched,templates,intent,group.members]);
  const others = sessions.filter(g => g.kind === 'group' && g.id !== groupId);
  const parent = others.find(g => g.id === group.parentGroupId);
  const children = others.filter(g => g.parentGroupId === groupId);
  const visitors = group.externalParticipants?.filter(p => !p.revokedAt) ?? [];
  const host = visitors.find(p => p.id === group.ownerMemberId);
  const history = group.delegations ?? [];
  const scoped = groups.find(g => g.id === source);
  const navigate = (id: string) => onNavigate?.(id).catch(e => onError(String(e)));
  const update = async (method: string, params: Record<string, unknown>) => {
    if (busy) return;
    setBusy(true);
    try {
      const result = await client.request<{group?: GroupSummary}>(method, params);
      if (method === 'group.child.create' && result.group) {
        key.current = '';
        await navigate(result.group.id);
      } else await onReload();
    } catch (e) { onError(String(e)); }
    finally { setBusy(false); }
  };
  const go = (id: string, label: string) =>
    <button key={id} className={link} onClick={() => void navigate(id)}>{label}</button>;
  if (remote && !parent && !children.length && !history.length && !visitors.length) return null;
  return <nav aria-label="群协作" className="shrink-0 border-b border-line px-4 py-1.5 text-xs">
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 [overflow-wrap:anywhere]">
      {remote && host && <strong>外部群主 · {host.name}</strong>}
      {parent && go(parent.id, '↑ ' + parent.title)}
      {children.map(g => go(g.id, '子群 · ' + g.title))}
      {!!history.length && <span>{history[0].previousRequestId ? '追问' : '委托'} · {status[history[0].status] ?? history[0].status}</span>}
    </div>
    <details ref={disclosure} className="max-h-[38vh] overflow-auto" onToggle={event => {
      if (!remote && event.currentTarget.open) void client.request<{groups: GroupSummary[]}>('group.list')
        .then(v => setGroups(v.groups.filter(g => g.id !== groupId))).catch(e => onError(String(e)));
    }}>
      <summary className="cursor-pointer py-1 text-muted">群协作{visitors.length > 0 && ' · ' + visitors.length + ' 位外部参与者'}{history.length > 0 && ' · ' + history.length + ' 笔委托'}{remote && ' · 仅电脑可管理'}</summary>
      {history.map(d => {
        const incoming = d.groupId === groupId;
        const target = others.find(g => g.id === (incoming ? d.sourceGroupId : d.groupId));
        return <div key={d.requestId} className="flex flex-wrap gap-2 py-1">
          {target ? go(target.id, (incoming ? '回到来源 · ' : '前往 · ') + target.title) : '关联群不可访问'}
          <span>#{d.triggerSeq} {status[d.status] ?? d.status}</span>
          {d.previousRequestId && <span>追问 #{history.find(h => h.requestId === d.previousRequestId)?.triggerSeq ?? '历史委托'}</span>}
        </div>;
      })}
      {visitors.map(p => <div key={p.id} className="flex flex-wrap items-center gap-2 py-1">
        <strong>{p.name} · {group.ownerMemberId === p.id ? '外部群主' : '外部参与者'}</strong>
        {[p.read && '读取', p.send && '发言', p.delegate && '委托'].filter(Boolean).join(' / ')}
        {p.sourceGroupId && others.some(g => g.id === p.sourceGroupId) && go(p.sourceGroupId, '归属群')}
        {!remote && group.ownerMemberId !== p.id && <>
          {p.read && p.send && p.delegate && <button className={link} disabled={busy} onClick={() =>
            void update('group.owner.transfer', {groupId, participantId:p.id, expectedOwnerMemberId:group.ownerMemberId})}>转让群主</button>}
          <button className="text-danger" disabled={busy} onClick={() =>
            void update('group.participant.revoke', {groupId, participantId:p.id})}>撤销</button>
        </>}
      </div>)}
      {remote ? <p className="py-2 text-muted">请在电脑端管理群关系和参与权限。</p> :
      <fieldset disabled={busy} className="space-y-3 py-2">
        <div className="flex flex-wrap gap-2">
          {([['child','建子群'],['move','移动群'],['grant','外部授权']] as const).map(([action,label]) =>
            <button type="button" key={action} className={control} aria-expanded={intent===action}
              onClick={() => {key.current=''; if(action==='child' && intent!=='child'){
                setCreator(selected?.id ?? creator); setChoice(template || choice);
              }
              setIntent(intent===action ? undefined : action);}}>{label}</button>)}
        </div>
        {intent === 'child' && <form data-workspace-editor="groupChild" data-workspace-id={groupId}
          data-dirty={touched} data-pending={busy} data-creator={selected?.id} data-template={template} data-auto={!memberName?.trim()} data-conflict={naming.conflict}
          className="flex flex-wrap items-center gap-2" onChange={() => { key.current = ''; setTouched(true); }} onSubmit={e => {
          e.preventDefault();
          if (naming.conflict || !selected || !template) return;
          const f = new FormData(e.currentTarget);
          key.current ||= crypto.randomUUID();
          void update('group.child.create', {parentGroupId:groupId, sourceMemberId:selected.id,
            clientRequestId:key.current, title:f.get('title'), ownerKind:f.get('kind'),
            members:[{name:naming.name.trim(),templateName:template}],
            workspace:f.has('share') ? group.workspace : null});
        }}>
          <strong>新子群</strong>
          <input className={control} aria-label="子群名称" name="title" required value={title ?? group.title + ' · ' + template} onChange={e=>setTitle(e.target.value)}/>
          <select aria-label="创建者" className={control} name="creator" value={selected?.id ?? ""} onChange={e=>setCreator(e.target.value)} required>
            {!selected && <option disabled value="">请重新选择创建者</option>}
            {eligible.map(m =>
            <option key={m.id} value={m.id}>创建者 · {m.name}</option>)}</select>
          <select aria-label="主持方式" className={control} name="kind"><option value="internal">内部成员主持</option><option value="external">创建者在原群主持</option></select>
          <input className={control} aria-label="首位内部成员" name="name" value={memberName ?? naming.name} placeholder={naming.suggestion} aria-invalid={naming.conflict}
            onChange={e=>setMemberName(e.target.value)} onBlur={()=>{if(!memberName?.trim()) setMemberName(undefined)}}/>
          {naming.conflict && <span role="alert">此名字已被创建者使用。
            <button className={link} type="button" onClick={()=>{key.current='';setMemberName(undefined)}}>改用 {naming.suggestion}</button></span>}
          <select aria-label="子群模板" className={control} name="template" required value={template} onChange={e=>setChoice(e.target.value)}>
            {!template && <option disabled value="">请重新选择模板</option>}
            {templates.map(t => <option key={t}>{t}</option>)}</select>
          {(!selected || !template) && <p role="alert">创建者或模板已不可用，请重新选择。</p>}
          {group.workspace && <label><input name="share" type="checkbox"/>共享 {group.workspace}</label>}
          <button className={control} disabled={busy || naming.conflict || !selected || !template}>创建子群</button>
          <p className="w-full text-muted">创建者可读、发言和委托。未共享时使用应用默认目录，可能与其他群共用。聊天记录与公告独立。</p>
        </form>}
        {intent === 'move' && <form className="flex flex-wrap items-center gap-2" onSubmit={e => {
          e.preventDefault();
          void update('group.parent.set', {groupId, expectedParentGroupId:group.parentGroupId ?? null,
            parentGroupId:new FormData(e.currentTarget).get('parent') || null});
        }}>
          <strong>上级群</strong>
          <select name="parent" className={control} defaultValue={group.parentGroupId ?? ''} aria-label="上级群">
            <option value="">根层</option>{others.map(g => <option key={g.id} value={g.id}>{g.title}</option>)}
          </select>
          <button className={control}>移动</button>
        </form>}
        {intent === 'grant' && <form className="flex flex-wrap items-center gap-2" onSubmit={e => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          void update('group.participant.grant', {groupId,sourceGroupId:source,sourceMemberId:f.get('member'),
            read:f.has('read'),send:f.has('send'),delegate:f.has('delegate')});
        }}>
          <strong>邀请</strong>
          <select className={control} aria-label="来源群" required value={source} onChange={e => setSource(e.target.value)}>
            <option value="">选择来源群</option>{groups.map(g => <option key={g.id} value={g.id}>{g.title}</option>)}
          </select>
          <select name="member" aria-label="来源成员" className={control} required>
            {scoped?.members.filter(m => !m.removedAt).map(m => <option key={m.id} value={m.id}>{m.name}</option>)}
          </select>
          <label><input name="read" type="checkbox"/>读取加入后的公开消息</label>
          <label><input name="send" type="checkbox"/>发言</label>
          <label><input name="delegate" type="checkbox"/>委托</label>
          <button className={control}>授予权限</button>
        </form>}
      </fieldset>}
    </details>
  </nav>;
}
