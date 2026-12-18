import { usePhoneEditor } from '../layout/phoneNavigation';
import { focusEditor, type EditorRequest } from '../workspaceEditor';
import { useEffect, useRef, useState } from 'react';
import { RpcNotSentError } from '../protocol';
import { permissionSummary, requestId, suggestName } from './memberChoice';
import { TemplatesPage } from './TemplatesPage';
import { MemberToolSubset, projectMemberToolSubset } from '../group/GroupEditors';
import type { CoreClient, PromptComposition, PromptRef, TemplateSummary } from '../protocol';
interface Scene { id: string; name: string }
interface Summary extends PromptRef {
  kind: 'role' | 'fragment';
  name: string;
  summary: string;
  tags: string[];
}
interface Item extends Summary {
  body: string;
  duties?: string[];
  deliverables?: string[];
  capabilities?: string[];
}
interface Preview {
  rendered: string;
  segments: { source: string; text: string; id?: string; name?: string; revision?: number }[];
  missingCapabilities?: string[];
}
export interface InstancePromptDraft {
  promptComposition?: PromptComposition | null;
  commonNotes?: string;
  privateNotes?: string;
  systemPromptAppend?: string;
}

const shared = 'shared';
const button = 'rounded-card border border-line px-2 py-1 text-xs hover:bg-surface-2 disabled:opacity-40';
const field = 'min-w-0 w-full rounded-card border border-line bg-bg px-2 py-1 text-sm';
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);
const refOf = ({ id, revision }: PromptRef): PromptRef => ({ id, revision });

function useResults<T>(load: () => Promise<T>, deps: React.DependencyList) {
  const [result, setResult] = useState<T>();
  const [error, setError] = useState('');
  useEffect(() => {
    let active = true;
    setResult(undefined);
    setError('');
    load().then(
      (value) => { if (active) setResult(value); },
      (failure: unknown) => { if (active) setError(errorText(failure)); },
    );
    return () => { active = false; };
  }, deps);
  return { result, error };
}

function useScenes(client: CoreClient, refresh = 0) {
  return useResults(
    () => client.request<{ scenes: Scene[] }>('scene.list').then(({ scenes }) => scenes),
    [client, refresh],
  );
}

function Search({ client, sceneId, refresh = 0, onPick, onTags }: {
  client: CoreClient; sceneId: string; refresh?: number; onPick: (item: Summary) => void; onTags?: (tags:string[])=>void;
}) {
  const [query, setQuery] = useState('');
  const { result, error } = useResults(
    () => client.request<{ items: Summary[] }>('prompt.search', { sceneId, query }),
    [client, sceneId, query, refresh],
  );
  useEffect(() => {
    if (result && !query) onTags?.([...new Set(result.items.flatMap(item => item.tags))]);
  }, [result,query,onTags]);
  return <div className="space-y-1">
    <label>搜索名称、摘要或标签<input className={field} value={query} onChange={(e) => setQuery(e.target.value)} /></label>
    {error && <p role="alert">{error}</p>}
    {result?.items.length === 0 && <p className="text-muted">没有匹配素材</p>}
    {result?.items.map((item) => <div key={item.id} className="flex items-center justify-between gap-2 rounded-card border border-line p-2">
      <span className="min-w-0 wrap-anywhere">{item.name} · {item.kind === 'role' ? '角色卡' : '片段'} · v{item.revision}
        <small className="block text-muted">{[item.summary, ...item.tags].filter(Boolean).join(' · ')}</small>
      </span>
      <button type="button" className={button + ' shrink-0'} onClick={() => onPick(item)}>查看</button>
    </div>)}
  </div>;
}

function ReadItem({ client, sceneId, reference, children }: {
  client: CoreClient; sceneId: string; reference: PromptRef;
  children: (item: Item) => React.ReactNode;
}) {
  const { result, error } = useResults(
    () => client.request<{ item: Item }>('prompt.read', { sceneId, ...refOf(reference) }),
    [client, sceneId, reference.id, reference.revision],
  );
  return <>
    {error && <p role="alert">{error}</p>}
    {result && children(result.item)}
  </>;
}

const emptyItem: Item = { id: '', revision: 0, kind: 'role', name: '', summary: '', tags: [], body: '' };

export function PromptLibrary({ client, onClose }: { client: CoreClient; onClose: () => void }) {
  const [sceneId, setSceneId] = useState('');
  const [name, setName] = useState('');
  const [draft, setDraft] = useState<Item>();
  const phoneEditing = usePhoneEditor('prompt-item-editor', draft, setDraft, undefined);
  const {result: catalog, error: catalogError} = useResults(
    () => client.request<{tools:string[]}>('template.list'), [client]);
  const suggested = draft?.body.trim().split(/[。！？\n]/)[0].slice(0,80) ?? '';
  const [tag, setTag] = useState('');
  const [tags,setTags] = useState<string[]>([]);
  const [selected, setSelected] = useState<PromptRef>();
  const [refresh, setRefresh] = useState(0);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const { result: scenes, error: scenesError } = useScenes(client, refresh);
  const selectScene = (id: string) => {
    setSceneId(id);
    setDraft(undefined);
    setSelected(undefined);
  };
  const perform = async (action: () => Promise<void>) => {
    setBusy(true);
    setError('');
    try {
      await action();
      setRefresh((value) => value + 1);
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  };
  return <section aria-label="场景素材库" className="h-full space-y-3 overflow-y-auto bg-bg p-4 text-sm">
    <header className="flex justify-between"><h2 className="text-xl font-semibold">场景素材库</h2>
      <button type="button" className={button} onClick={phoneEditing ? () => setDraft(undefined) : onClose}>关闭</button></header>
    {(error || scenesError) && <p role="alert">{error || scenesError}</p>}
    <fieldset disabled={busy} className="space-y-2">
      <label>场景<select className={field} value={sceneId} onChange={(e) => selectScene(e.target.value)}>
        <option value="">选择场景</option><option value={shared}>共享库</option>
        {scenes?.filter((scene) => scene.id !== shared).map((scene) => <option key={scene.id} value={scene.id}>{scene.name}</option>)}
      </select></label>
      <label>新场景名称<input className={field} value={name} onChange={(e) => setName(e.target.value)} /></label>
      <button type="button" className={button} disabled={!name.trim()} onClick={() => void perform(async () => {
        const { scene } = await client.request<{ scene: Scene }>('scene.create', { name: name.trim() });
        selectScene(scene.id);
        setName('');
      })}>创建场景</button>
      {sceneId && <>
        {sceneId !== shared && <button type="button" className={button} onClick={() => {
          setSelected(undefined);
          setTag(''); setDraft(emptyItem);
        }}>新建素材</button>}
        <Search key={sceneId} client={client} sceneId={sceneId} refresh={refresh} onTags={setTags} onPick={(item) => {
          setDraft(undefined);
          setSelected(refOf(item));
        }} />
        {selected && !draft && <ReadItem client={client} sceneId={sceneId} reference={selected}>{(item) => <>
          <ItemBody item={item} />
          <button type="button" className={button} onClick={() => {setTag('');setDraft(item);}}>修订</button>
          {sceneId !== shared && <>
            <button type="button" className={button} onClick={() => void perform(async () => {
              await client.request('prompt.publish', { sceneId, ...refOf(item) });
            })}>发布到共享库</button>
          </>}
          <button type="button" className={button} onClick={() => void perform(async () => {
            await client.request('prompt.archive', { sceneId, ...refOf(item) });
            setSelected(undefined);
          })}>归档</button>
        </>}</ReadItem>}
        {draft && <div className="min-w-0 space-y-2 rounded-card border border-line p-3">
          <label>素材类型<select className={field} value={draft.kind} disabled={!!draft.id}
            onChange={(e) => setDraft({ ...draft, kind: e.target.value as Item['kind'] })}>
            <option value="role">角色卡</option><option value="fragment">片段</option>
          </select></label>
          <label>名称<input className={field} value={draft.name} onChange={e => setDraft({...draft,name:e.target.value})}/></label>
          <label>Markdown 正文<textarea rows={6} className={field} value={draft.body} onChange={e => setDraft({...draft,body:e.target.value})}/></label>
          <details>
            <summary className="cursor-pointer">用途摘要、标签与能力 · {draft.summary || suggested || '填写正文后建议摘要'}</summary>
            <label>用途摘要<input className={field} placeholder={suggested} value={draft.summary}
              onChange={e => setDraft({...draft,summary:e.target.value})}/></label>
            <div className="flex flex-wrap gap-1">
              {draft.tags.map(t => <button type="button" className={button} key={t}
                onClick={() => setDraft({...draft,tags:draft.tags.filter(s=>s!==t)})}>{t} ×</button>)}
              <input className={field} aria-label="标签" list="known-tags" value={tag} onChange={e=>setTag(e.target.value)}/>
              <datalist id="known-tags">{tags.map(t=><option key={t} value={t}/>)}</datalist>
              <button type="button" className={button} disabled={!tag.trim()} onClick={()=>{
                setDraft({...draft,tags:[...new Set([...draft.tags,tag.trim()])]});setTag('');
              }}>添加标签</button>
            </div>
            {draft.kind === 'role' && <>
              <ListField label="职责" value={draft.duties ?? []} onChange={duties=>setDraft({...draft,duties})}/>
              <ListField label="交付" value={draft.deliverables ?? []} onChange={deliverables=>setDraft({...draft,deliverables})}/>
              <fieldset><legend>所需能力</legend>
                {catalogError && <p role="alert">{catalogError}</p>}
                {[...new Set([...(draft.capabilities ?? []), ...catalog?.tools ?? []])].map(tool =>
                  <label key={tool} className="mr-3 inline-flex items-center gap-1">
                    <input type="checkbox" checked={draft.capabilities?.includes(tool) ?? false} onChange={e =>
                      setDraft({...draft,capabilities:e.target.checked ? [...draft.capabilities ?? [],tool] : draft.capabilities?.filter(t=>t!==tool)})}/>
                    {tool}{catalog?.tools && !catalog.tools.includes(tool) && '（已失效）'}
                  </label>)}
              </fieldset>
            </>}
          </details>
          <button type="button" className={button} onClick={() => setDraft(undefined)}>取消</button>
          <button type="button" className={button} onClick={() => void perform(async () => {
            const { id, revision, ...values } = draft;
            if (tag.trim()) values.tags = [...new Set([...values.tags,tag.trim()])];
            const { item } = await client.request<{ item: Item }>('prompt.save', {
              sceneId, ...values, summary: values.summary.trim() || suggested,
              ...Object.fromEntries((['tags', 'duties', 'deliverables', 'capabilities'] as const)
                .map((key) => [key, (values[key] ?? []).map((entry) => entry.trim()).filter(Boolean)])),
              ...(id ? { id, baseRevision: revision } : {}),
            });
            setDraft(undefined);
            setSelected(refOf(item));
          })}>保存素材</button>
        </div>}
      </>}
    </fieldset>
  </section>;
}

function ListField({ label, value, onChange }: { label: string; value: string[]; onChange: (value: string[]) => void }) {
  return <label>{label}<textarea className={field} value={value.join('\n')} onChange={(e) => onChange(e.target.value.split('\n'))} /></label>;
}

function ItemBody({ item }: { item: Item }) {
  return <div className="rounded-card border border-line p-2">
    <h3>{item.name} · v{item.revision}</h3>
    <pre className="whitespace-pre-wrap break-words">{item.body}</pre>
    {item.duties?.length ? <p>职责 · {item.duties.join('、')}</p> : null}
    {item.deliverables?.length ? <p>交付 · {item.deliverables.join('、')}</p> : null}
    {item.capabilities?.length ? <p>能力 · {item.capabilities.join('、')}</p> : null}
  </div>;
}

export function CompositionEditor({ client, value, onChange }: {
  client: CoreClient; value?: PromptComposition | null; onChange: (value: PromptComposition | null) => void;
}) {
  const { result: scenes, error } = useScenes(client);
  const [browseShared, setBrowseShared] = useState(false);
  const [selected, setSelected] = useState<PromptRef>();
  const [revisionInput, setRevisionInput] = useState('');
  const sceneId = value?.sceneId ?? '';
  const catalog = browseShared ? shared : sceneId;
  const fragments = value?.fragments ?? [];
  const changeOrder = (index: number, offset: number) => {
    if (!value) return;
    const next = [...fragments];
    [next[index], next[index + offset]] = [next[index + offset], next[index]];
    onChange({ ...value, fragments: next });
  };
  return <div className="space-y-2">
    {error && <p role="alert">{error}</p>}
    <label>组合场景<select className={field} value={sceneId} onChange={(e) => {
      setSelected(undefined);
      setBrowseShared(false);
      onChange(e.target.value ? { sceneId: e.target.value, fragments: [] } : null);
    }}>
      <option value="">无场景组合</option>
      {sceneId && !scenes?.some((scene) => scene.id === sceneId) && <option value={sceneId}>{sceneId}</option>}
      {scenes?.filter((scene) => scene.id !== shared).map((scene) => <option key={scene.id} value={scene.id}>{scene.name}</option>)}
    </select></label>
    {value && <>
      {value.role && <div className="flex items-center justify-between gap-2">
        <ReferenceLabel client={client} sceneId={sceneId} reference={value.role} />
        <button type="button" className={button} onClick={() => onChange({ ...value, role: undefined })}>移除角色卡</button>
      </div>}
      <ol className="space-y-1">
        {fragments.map((entry, index) => <li key={entry.id} className="flex flex-wrap items-center gap-1">
          <ReferenceLabel client={client} sceneId={sceneId} reference={entry} />
          <button type="button" className={button} disabled={index === 0} onClick={() => changeOrder(index, -1)}>上移</button>
          <button type="button" className={button} disabled={index + 1 === fragments.length} onClick={() => changeOrder(index, 1)}>下移</button>
          <button type="button" className={button} onClick={() => onChange({ ...value, fragments: fragments.filter((_, i) => i !== index) })}>移除片段</button>
        </li>)}
      </ol>
      <label><input type="checkbox" checked={browseShared} onChange={(e) => {
        setBrowseShared(e.target.checked);
        setSelected(undefined);
      }} /> 浏览共享库</label>
      <Search key={catalog} client={client} sceneId={catalog} onPick={(item) => {
        setSelected(refOf(item));
        setRevisionInput(String(item.revision));
      }} />
      {selected && <>
        <label>修订版本<input className={field} type="number" min={1} value={revisionInput} onChange={(e) => setRevisionInput(e.target.value)} /></label>
        <button type="button" className={button} disabled={!Number.isInteger(Number(revisionInput)) || Number(revisionInput) < 1}
          onClick={() => setSelected({ ...selected, revision: Number(revisionInput) })}>读取版本</button>
        <ReadItem client={client} sceneId={catalog} reference={selected}>{(item) => <>
          <ItemBody item={item} />
          <button type="button" className={button} onClick={() => {
            const reference = refOf(item);
            if (item.kind === 'role') onChange({ ...value, role: reference });
            else onChange({
              ...value,
              fragments: fragments.some((entry) => entry.id === item.id)
                ? fragments.map((entry) => entry.id === item.id ? reference : entry)
                : [...fragments, reference],
            });
          }}>{item.kind === 'role' ? '选用角色卡' : '选用片段版本'}</button>
        </>}</ReadItem>
      </>}
    </>}
  </div>;
}

function ReferenceLabel({ client, sceneId, reference }: { client: CoreClient; sceneId: string; reference: PromptRef }) {
  const { result } = useResults(async () => {
    try {
      return await client.request<{ item: Item }>('prompt.read', { sceneId, ...refOf(reference) });
    } catch {
      return client.request<{ item: Item }>('prompt.read', { sceneId: shared, ...refOf(reference) });
    }
  }, [client, sceneId, reference.id, reference.revision]);
  return <details><summary>{result?.item.name ?? reference.id} · v{reference.revision}</summary>
    {result && <ItemBody item={result.item} />}
  </details>;
}

const sourceLabels: Record<string, string> = {
  system_prompt: '模板系统提示词',
  role: '角色卡',
  fragment: '片段',
  common_notes: '本次共用说明',
  private_notes: '本次专属说明',
  append: '实例追加说明',
};

function PreviewBody({ preview }: { preview: Preview }) {
  return <div className="space-y-2">
    {preview.missingCapabilities?.length ? <p role="status" className="text-warn">缺少能力 · {preview.missingCapabilities.join('、')}</p> : null}
    <ol>{preview.segments.map((segment, index) => <li key={index} className="rounded-card border border-line p-2">
      <strong>{sourceLabels[segment.source] ?? segment.source}{segment.name || segment.id ? ' · ' + (segment.name ?? segment.id) : ''}{segment.revision ? ' · v' + segment.revision : ''}</strong>
      <pre className="whitespace-pre-wrap break-words">{segment.text}</pre>
    </li>)}</ol>
    <details><summary>完整组装正文</summary><pre className="whitespace-pre-wrap break-words">{preview.rendered}</pre></details>
  </div>;
}

export function PromptPreview({ client, draft }: { client: CoreClient; draft: InstancePromptDraft & {
  systemPrompt?: string; tools?: string[]; groupId?: string;
} }) {
  const key = JSON.stringify(draft);
  const [state, setState] = useState<{ key: string; preview?: Preview; error?: string }>();
  const [busy, setBusy] = useState(false);
  return <div className="space-y-2">
    <button type="button" className={button} disabled={busy} onClick={async () => {
      setBusy(true);
      try {
        setState({ key, preview: await client.request<Preview>('prompt.preview', { ...draft }) });
      } catch (failure) {
        setState({ key, error: errorText(failure) });
      } finally {
        setBusy(false);
      }
    }}>预览提示词</button>
    {state?.key === key && state.error && <p role="alert">{state.error}</p>}
    {state?.key === key && state.preview && <PreviewBody preview={state.preview} />}
  </div>;
}

export function SavedPrompt({ client, sessionId, memberId, inline }: { client: CoreClient; sessionId: string; memberId?: string; inline?: boolean }) {
  const [open, setOpen] = useState(false);
  if (inline) return <SavedPromptBody client={client} sessionId={sessionId} memberId={memberId} />;
  return <details onToggle={(e) => setOpen(e.currentTarget.open)}>
    <summary className="cursor-pointer text-xs text-muted">已保存的提示词</summary>
    {open && <SavedPromptBody client={client} sessionId={sessionId} memberId={memberId} />}
  </details>;
}

function SavedPromptBody({ client, sessionId, memberId }: { client: CoreClient; sessionId: string; memberId?: string }) {
  const { result, error } = useResults(
    () => client.request<{ snapshot: Preview | null }>('prompt.snapshot', { sessionId, memberId }),
    [client, sessionId, memberId],
  );
  if (error) return <p role="alert">{error}</p>;
  if (!result) return <p>读取中…</p>;
  return result.snapshot ? <PreviewBody preview={result.snapshot} /> : <p>此实例没有提示词快照。</p>;
}

export function InstancePromptFields({ client, draft, template, tools, onChange, groupId, groupCommonNotes, sharedReadOnly }: {
  client: CoreClient; draft: InstancePromptDraft; template?: TemplateSummary; tools?: string[];
  onChange: (value: InstancePromptDraft) => void; groupId?: string; groupCommonNotes?: string | null; sharedReadOnly?: boolean;
}) {
  const [editComposition, setEditComposition] = useState(false);
  const composition = draft.promptComposition === undefined ? template?.promptComposition : draft.promptComposition;
  return <div className="space-y-2">
    {groupId || sharedReadOnly ? <p className="whitespace-pre-wrap">群公告 · {groupCommonNotes || '无'}</p> :
      <label>本次共用说明<textarea data-workspace-field="commonNotes" className={field} value={draft.commonNotes ?? ''} onChange={(e) => onChange({ ...draft, commonNotes: e.target.value })} /></label>}
    <label>本次专属说明<textarea className={field} value={draft.privateNotes ?? ''} onChange={(e) => onChange({ ...draft, privateNotes: e.target.value })} /></label>
    <label>实例追加说明<textarea className={field} value={draft.systemPromptAppend ?? ''} onChange={(e) => onChange({ ...draft, systemPromptAppend: e.target.value })} /></label>
    <button type="button" className={button} onClick={() => setEditComposition(!editComposition)}>调整本次场景组合</button>
    {editComposition && <CompositionEditor client={client} value={composition} onChange={(promptComposition) => onChange({ ...draft, promptComposition })} />}
    {groupId && <p className="text-muted">群主身份与成员名单随群设置生成。</p>}
    <PromptPreview client={client} draft={{ ...draft, promptComposition: composition, systemPrompt: template?.system_prompt,
      tools: tools ?? template?.tools, groupId }} />
  </div>;
}


interface PersonDraft {
  key: string;
  templateName: string;
  name: string;
  manual?: boolean;
  prompt: InstancePromptDraft;
  subset?: string[];
}

// A lost response may outlive the form. Keep the exact request in the
// current window, isolated by verified root. Never persist notes to disk.
const unfinished = new Map<string, { people: PersonDraft[]; notes: string; params: Record<string, unknown> }>();

export function ConfiguredCreation({ client, templates, canSubmit = true, requiresUpdate, scope, onClose, onCreate, onTemplatesChanged, editorRequest }: {
  editorRequest?: EditorRequest;
  client: CoreClient; templates: TemplateSummary[]; scope?: string; onClose: () => void;
  onTemplatesChanged?: () => void;
  canSubmit?: boolean;
  requiresUpdate?: boolean;
  onCreate: (kind: 'group', params: Record<string, unknown>, lookup?: boolean) => Promise<boolean>;
}) {
  const saved = scope ? unfinished.get(scope) : undefined;
  const preference = scope && 'aliasagent:last-owner:' + scope;
  function initial() {
    let last: string | null = null;
    try { if (preference) last = localStorage.getItem(preference); } catch { /* optional preference */ }
    const templateName = (templates.find(t => t.name === last) ??
      templates.find(t => t.name === 'general') ?? templates[0])?.name ?? '';
    return [{key:'owner', templateName, name:templateName, prompt:{}}];
  }
  const [people, setPeople] = useState<PersonDraft[]>(saved?.people ?? initial);
  const [owner, ...others] = people;
  const [commonNotes, setNotes] = useState(saved?.notes ?? '');
  const baseline = useRef(people);
  useEffect(() => {
    if (editorRequest?.editor.target !== 'groupCreate') return;
    focusEditor(editorRequest.editor);
    editorRequest.done();
  }, [editorRequest]);
  const [editing, setEditing] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [pending, setPending] = useState<Record<string, unknown> | undefined>(saved?.params);
  const locked = useRef(false);
  const lastFocus = useRef<HTMLButtonElement | null>(null);
  const available = (name: string) => templates.find(t => t.name === name);
  const patch = (key: string, data: Partial<PersonDraft>) =>
    setPeople(previous => previous.map(item => item.key === key ? {...item, ...data} : item));
  function add(templateName: string) {
    const name = suggestName(templateName, people.map(p => p.name));
    setPeople([...people, { key: requestId(), templateName, name, prompt: {} }]);
  }
  function choose(person: PersonDraft, templateName: string) {
    const names = people.filter(item => item !== person).map(p => p.name);
    const {promptComposition: _, ...prompt} = person.prompt;
    patch(person.key, { templateName, prompt, name: person.manual ? person.name : suggestName(templateName, names) });
  }
  const invalid = people.find(person => !available(person.templateName) || !person.name.trim() ||
    people.some(other => other !== person && other.name.trim() === person.name.trim()));
  function payload(person: PersonDraft) {
    const {commonNotes: _, systemPromptAppend, ...notes} = person.prompt;
    const toolsSubset = projectMemberToolSubset(available(person.templateName)?.tools, person.subset);
    const overrides = {...(systemPromptAppend && {systemPromptAppend}), ...(toolsSubset && {toolsSubset})};
    return {name:person.name.trim(),templateName:person.templateName,...notes,
      ...(Object.keys(overrides).length > 0 && {overrides})};
  }
  const [confirmedAbsent, setConfirmedAbsent] = useState(false);
  async function submit() {
    if (!canSubmit || locked.current || (!pending && invalid)) return;
    locked.current = true;
    setBusy(true);
    setError('');
    const params = pending ?? {clientRequestId:requestId(), owner:payload(owner),
      ...(commonNotes && {commonNotes}), ...(others.length && {members:others.map(payload)})};
    try {
      if (scope) unfinished.set(scope, {people, notes: commonNotes, params});
      const lookup = !!pending && !confirmedAbsent;
      setConfirmedAbsent(false);
      if (await (lookup ? onCreate('group',params,true) : onCreate('group',params))) {
        if (scope && unfinished.get(scope)?.params === params) unfinished.delete(scope);
        try { if (preference) localStorage.setItem(preference,owner.templateName); } catch { /* already created */ }
        onClose();
      } else if (lookup) {
        setConfirmedAbsent(true);
        setError('未查到已创建的群。可用原请求重试。');
      }
    } catch (failure) {
      const message = errorText(failure);
      const unknown = !/^\[-?\d+\]/.test(message) && !(failure instanceof RpcNotSentError) && !message.includes('请先升级');
      const resolved = /group_deleted|request_conflict/.test(message);
      const retry = !resolved && (unknown || (!!pending && !confirmedAbsent) || (!!pending && failure instanceof RpcNotSentError));
      if (!retry && scope && unfinished.get(scope)?.params === params) unfinished.delete(scope);
      setPending(retry ? params : undefined);
      setError(retry ? '尚未确认建群结果，请恢复连接后核对原请求。' + message : message);
    } finally { locked.current = false; setBusy(false); }
  }
  useEffect(() => {
    if (import.meta.env.MODE !== 'paired-acceptance' || editing || !canSubmit || busy || pending) return;
    return client.onPairedAction?.(action => {
      if (action === 'prepareGroup' && people.length === 1 && available('复审原文核查')) {
        choose(owner, '复审原文核查');
        setNotes('移动端重连核对');
      }
      if (action === 'submitGroup' && owner.templateName === '复审原文核查' &&
          commonNotes === '移动端重连核对' && people.length === 1) void submit();
    });
  });
  function done(name?: string) {
    if (name && editing === 'add') add(name);
    else if (name) choose(people.find(p => p.key === editing) ?? owner, name);
    setEditing(undefined);
    requestAnimationFrame(() => lastFocus.current?.focus());
  }
  const newTemplate = (key:string) => <button type="button" className={button}
    onClick={e => { lastFocus.current = e.currentTarget; setEditing(key); }}>新增模板</button>;
  return <section aria-label="新建群聊" className="flex h-full min-h-0 flex-col bg-bg text-sm"
    data-workspace-editor={!editing ? 'groupCreate' : undefined} data-members={people.length}
    data-dirty={!!commonNotes || JSON.stringify(people) !== JSON.stringify(baseline.current)}
    data-pending={busy || !!pending}>
    {editing && <TemplatesPage client={client} onCreated={done} onChanged={() => onTemplatesChanged?.()} onClose={() => done()} />}
    <fieldset hidden={!!editing} disabled={busy || !!pending} className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4">
      <h2 className="text-xl font-semibold">和谁聊天</h2>
      {people.map((person,index) => {
        const template = available(person.templateName);
        const projected = projectMemberToolSubset(template?.tools,person.subset);
        return <article key={person.key} className="space-y-2 rounded-panel border border-line bg-surface p-3">
          <div className="flex items-center gap-2">
            <label className="min-w-0 flex-1">{index ? '成员模板' : '群主模板'}
              <select className={field} value={person.templateName} onChange={e => choose(person,e.target.value)}>
                {!template && <option value={person.templateName} disabled>请选择可用模板</option>}
                {templates.map(t => <option key={t.name}>{t.name}</option>)}
              </select>
            </label>
            {newTemplate(person.key)}
            {index > 0 && <>
              <button type="button" className={button} onClick={() => setPeople([person,...others.filter(p => p !== person)])}>设为群主</button>
              <button type="button" className={button} onClick={() => setPeople(people.filter(p => p !== person))}>移除</button>
            </>}
          </div>
          <p className="text-xs text-muted">{template?.model || '默认模型'} · {permissionSummary(projected ?? template?.tools)}</p>
          <details><summary className="cursor-pointer">{person.name || '未命名'} · 改名</summary>
            <input data-workspace-field={!index ? 'ownerName' : undefined} aria-label="显示名" className={field} value={person.name} onChange={e => patch(person.key,{manual:true,name:e.target.value})}/>
          </details>
          <details><summary className="cursor-pointer">本次特别要求</summary>
            <InstancePromptFields key={person.templateName} client={client} template={template} tools={projected}
              draft={{...person.prompt, commonNotes}} sharedReadOnly={!!index} groupCommonNotes={commonNotes}
              onChange={prompt => {if (!index) setNotes(prompt.commonNotes ?? ''); patch(person.key,{prompt});}} />
            <MemberToolSubset tools={template?.tools ?? []} subset={projected} disabled={!template}
              onChange={subset => patch(person.key,{subset})} />
          </details>
        </article>;
      })}
      <div className="flex flex-wrap items-center gap-2">
        <span>邀请同伴</span>
        {templates.map(t => <button type="button" className={button} key={t.name} onClick={() => add(t.name)}>＋ {t.name}</button>)}
        {templates.length > 0 && newTemplate('add')}
      </div>
      <p className="text-xs text-muted">全体成员共享群公告和群工作目录。专属说明只交给指定成员。</p>
      {invalid && <p className="text-warn">请为第 {people.indexOf(invalid)+1} 位选择有效模板和不重复的显示名。
        {!available(invalid.templateName) && <button type="button" className={button} onClick={onTemplatesChanged}>刷新模板</button>}
      </p>}
    </fieldset>
    {!editing && <footer className="border-t border-line p-3 pb-[max(12px,env(safe-area-inset-bottom))]">
      {error && <p role="alert" className="text-danger">{error}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" data-workspace-cancel className={button} disabled={busy} onClick={() => {
          if (confirmedAbsent && scope && unfinished.get(scope)?.params === pending) unfinished.delete(scope);
          onClose();
        }}>取消</button>
        <button type="button" data-workspace-save className="rounded-card bg-accent px-4 py-2 text-bg disabled:opacity-40"
          disabled={!canSubmit || busy || (!pending && !!invalid)} onClick={() => void submit()}>
          {requiresUpdate ? '请更新电脑端后建群' : !canSubmit ? '等待电脑确认建群能力' : confirmedAbsent ? '重试建群' : pending ? '核对建群结果' : others.length ? '创建群聊 · ' + people.length + ' 人' : '和 ' + owner.name + ' 开聊'}
        </button>
      </div>
    </footer>}
  </section>;
}
