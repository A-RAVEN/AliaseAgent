import { usePhoneEditor } from '../layout/phoneNavigation';
import { useEffect, useState } from 'react';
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

function Search({ client, sceneId, refresh = 0, onPick }: {
  client: CoreClient; sceneId: string; refresh?: number; onPick: (item: Summary) => void;
}) {
  const [query, setQuery] = useState('');
  const { result, error } = useResults(
    () => client.request<{ items: Summary[] }>('prompt.search', { sceneId, query }),
    [client, sceneId, query, refresh],
  );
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
          setDraft(emptyItem);
        }}>新建素材</button>}
        <Search key={sceneId} client={client} sceneId={sceneId} refresh={refresh} onPick={(item) => {
          setDraft(undefined);
          setSelected(refOf(item));
        }} />
        {selected && !draft && <ReadItem client={client} sceneId={sceneId} reference={selected}>{(item) => <>
          <ItemBody item={item} />
          <button type="button" className={button} onClick={() => setDraft(item)}>修订</button>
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
          {([['name', '名称'], ['summary', '用途摘要'], ['body', 'Markdown 正文']] as const).map(([key, label]) =>
            <label key={key}>{label}<textarea className={field} rows={key === 'body' ? 6 : 1} value={draft[key]}
              onChange={(e) => setDraft({ ...draft, [key]: e.target.value })} /></label>)}
          <ListField label="标签（每行一项）" value={draft.tags} onChange={(tags) => setDraft({ ...draft, tags })} />
          {draft.kind === 'role' && ([['duties', '职责'], ['deliverables', '交付'], ['capabilities', '所需能力']] as const)
            .map(([key, label]) => <ListField key={key} label={label + '（每行一项）'} value={draft[key] ?? []}
              onChange={(values) => setDraft({ ...draft, [key]: values })} />)}
          <button type="button" className={button} onClick={() => setDraft(undefined)}>取消</button>
          <button type="button" className={button} onClick={() => void perform(async () => {
            const { id, revision, ...values } = draft;
            const { item } = await client.request<{ item: Item }>('prompt.save', {
              sceneId, ...values,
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

export function InstancePromptFields({ client, draft, template, tools, onChange, groupId, groupCommonNotes }: {
  client: CoreClient; draft: InstancePromptDraft; template?: TemplateSummary; tools?: string[];
  onChange: (value: InstancePromptDraft) => void; groupId?: string; groupCommonNotes?: string | null;
}) {
  const [editComposition, setEditComposition] = useState(false);
  const composition = draft.promptComposition === undefined ? template?.promptComposition : draft.promptComposition;
  return <div className="space-y-2">
    {groupId ? <p className="whitespace-pre-wrap">群公告 · {groupCommonNotes || '无'}</p> :
      <label>本次共用说明<textarea className={field} value={draft.commonNotes ?? ''} onChange={(e) => onChange({ ...draft, commonNotes: e.target.value })} /></label>}
    <label>本次专属说明<textarea className={field} value={draft.privateNotes ?? ''} onChange={(e) => onChange({ ...draft, privateNotes: e.target.value })} /></label>
    <label>实例追加说明<textarea className={field} value={draft.systemPromptAppend ?? ''} onChange={(e) => onChange({ ...draft, systemPromptAppend: e.target.value })} /></label>
    <button type="button" className={button} onClick={() => setEditComposition(!editComposition)}>调整本次场景组合</button>
    {editComposition && <CompositionEditor client={client} value={composition} onChange={(promptComposition) => onChange({ ...draft, promptComposition })} />}
    {groupId && <p className="text-muted">群主身份与成员名单随群设置生成。</p>}
    <PromptPreview client={client} draft={{ ...draft, promptComposition: composition, systemPrompt: template?.system_prompt,
      tools: tools ?? template?.tools, groupId }} />
  </div>;
}


export function ConfiguredCreation({ client, templates, onClose, onCreate }: {
  client: CoreClient; templates: TemplateSummary[]; onClose: () => void;
  onCreate: (kind: 'single' | 'group', params: Record<string, unknown>) => Promise<boolean>;
}) {
  const [kind, setKind] = useState<'single' | 'group'>('single');
  const [agentType, setAgentType] = useState(templates.find((entry) => entry.name === 'general')?.name ?? templates[0]?.name ?? '');
  const [draft, setDraft] = useState<InstancePromptDraft>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  return <section aria-label="配置新会话" className="h-full space-y-3 overflow-y-auto bg-bg p-4 text-sm">
    <h2 className="text-xl font-semibold">配置新会话</h2>
    {error && <p role="alert">{error}</p>}
    <fieldset className="space-y-2" disabled={busy}>
      <label>会话类型<select className={field} value={kind} onChange={(e) => {
        setKind(e.target.value === 'group' ? 'group' : 'single');
        setDraft({});
      }}><option value="single">单聊</option><option value="group">群聊</option></select></label>
      {kind === 'single' ? <>
        <label>Agent 模板<select className={field} value={agentType} onChange={(e) => {
          setAgentType(e.target.value);
          setDraft(({ promptComposition: _, ...rest }) => rest);
        }}>
          {templates.map((entry) => <option key={entry.name} value={entry.name}>{entry.name}</option>)}
        </select></label>
        <InstancePromptFields key={agentType} client={client} draft={draft} onChange={setDraft}
          template={templates.find((entry) => entry.name === agentType)} />
      </> : <label>群公告<textarea className={field} value={draft.commonNotes ?? ''}
        onChange={(e) => setDraft({ commonNotes: e.target.value })} /></label>}
      <button type="button" className={button} onClick={onClose}>取消</button>
      <button type="button" className={button} disabled={kind === 'single' && !agentType} onClick={async () => {
        setBusy(true);
        setError('');
        try {
          const { systemPromptAppend, ...notes } = draft;
          const params = kind === 'single'
            ? { agentType, ...notes, ...(systemPromptAppend ? { overrides: { systemPromptAppend } } : {}) }
            : { commonNotes: draft.commonNotes };
          const created = await onCreate(kind, params);
          if (created) onClose();
        } catch (failure) {
          setError(errorText(failure));
        } finally {
          setBusy(false);
        }
      }}>创建</button>
    </fieldset>
  </section>;
}
