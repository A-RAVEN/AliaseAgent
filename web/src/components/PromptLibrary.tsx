import { usePhoneEditor } from '../layout/phoneNavigation';
import { focusEditor, type EditorRequest } from '../workspaceEditor';
import { useEffect, useRef, useState } from 'react';
import { RpcNotSentError } from '../protocol';
import { permissionSummary, requestId, suggestName } from './memberChoice';
import { TemplatesPage } from './TemplatesPage';
import { FolderPickerDialog } from './FolderPickerDialog';
import { MemberToolSubset, projectMemberToolSubset } from '../group/GroupEditors';
import { pickerStartPath, type WorkspaceDirsResult } from '../workspace/picker';
import type { CoreClient, InstanceOverrides, PromptComposition, PromptLayerEntry, PromptRef, RolePreset, SharedFragmentRef, TemplateSummary } from '../protocol';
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
  /** 五层分解（`prompt.preview` 新版才有；`prompt.snapshot` 仍只回 L3 段）。 */
  layers?: PromptLayerEntry[];
  promptLayersHash?: string;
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
/** 只读标签胶囊（一律 `<span>`：手机宽 44px 触控规则不挤气泡）。 */
const pill = 'rounded-full border px-2 text-xs';
const pillRole = pill + ' border-accent text-accent';
const pillNeutral = pill + ' border-line text-muted';
/** 气泡框色调：角色卡强调实线、数据库片段实线底纹、自动文件规则层虚线。 */
const bubbleTone = {
  role: 'rounded-panel border border-accent bg-surface p-3',
  fragment: 'rounded-panel border border-line bg-surface-2 p-3',
  file: 'rounded-panel border border-dashed border-line bg-surface p-3',
} as const;
/*** 可复用的圆角气泡框（角色卡 / 数据库片段 / 自动文件规则层）。 */
export function PromptBubbleCard({ tone, index, title, badges, path, summary, actions, children }: {
  tone: keyof typeof bubbleTone;
  index?: string;
  title: React.ReactNode;
  badges?: React.ReactNode;
  path?: string;
  summary?: string;
  actions?: React.ReactNode;
  children?: React.ReactNode;
}) {
  return <section className={bubbleTone[tone]} data-prompt-bubble={tone}>
    <div className="flex flex-wrap items-center gap-2">
      {index && <span className={pillNeutral}>{index}</span>}
      <div className="min-w-0 flex-1 font-semibold wrap-anywhere">{title}</div>
      {badges}
    </div>
    {path && <p className="mt-1 text-xs text-muted wrap-anywhere">{path}</p>}
    {summary && <p className="mt-1 text-xs text-muted wrap-anywhere">{summary}</p>}
    {children}
    {actions && <div className="mt-2 flex flex-wrap items-center gap-2">{actions}</div>}
  </section>;
}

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

function useScenes(client: CoreClient, refresh = 0, enabled = true) {
  return useResults<Scene[] | undefined>(
    () => enabled ? client.request<{ scenes: Scene[] }>('scene.list').then(({ scenes }) => scenes) : Promise.resolve(undefined),
    [client, refresh, enabled],
  );
}

function Search({ client, sceneId, refresh = 0, onPick, onTags, kinds }: {
  client: CoreClient; sceneId: string; refresh?: number; onPick: (item: Summary) => void; onTags?: (tags:string[])=>void;
  /** 限定可选类型（群共享片段只允许 `fragment`；不传 = 角色卡与片段都可选）。 */
  kinds?: Array<'role' | 'fragment'>;
}) {
  const [query, setQuery] = useState('');
  const { result, error } = useResults(
    () => client.request<{ items: Summary[] }>('prompt.search', { sceneId, query }),
    [client, sceneId, query, refresh],
  );
  useEffect(() => {
    if (result && !query) onTags?.([...new Set(result.items.flatMap(item => item.tags))]);
  }, [result,query,onTags]);
  const items = result?.items?.filter((item) => !kinds || kinds.includes(item.kind));
  return <div className="space-y-2">
    <label>搜索名称、摘要或标签<input className={field} value={query} onChange={(e) => setQuery(e.target.value)} /></label>
    {error && <p role="alert">{error}</p>}
    {items?.length === 0 && <p className="text-muted">没有匹配素材</p>}
    {items && items.length > 0 && <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
      {items.map((item) => <article key={item.id}
        className="flex min-w-0 flex-col gap-2 rounded-panel border border-line bg-surface p-3 hover:bg-surface-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className={item.kind === 'role' ? pillRole : pillNeutral}>{item.kind === 'role' ? '角色卡' : '片段'}</span>
          <strong className="min-w-0 flex-1 wrap-anywhere">{item.name}</strong>
          <span className={pillNeutral}>v{item.revision}</span>
        </div>
        {item.summary && <p className="text-xs text-muted wrap-anywhere">{item.summary}</p>}
        {item.tags.length > 0 && <div className="flex flex-wrap gap-1">
          {item.tags.map((tag) => <span key={tag} className={pillNeutral}>{tag}</span>)}
        </div>}
        <button type="button" className={button + ' self-start'} onClick={() => onPick(item)}>查看</button>
      </article>)}
    </div>}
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

export function PromptLibrary({ client, onClose, onStateChange }: {
  client: CoreClient; onClose: () => void;
  onStateChange?: (state: { dirty: boolean; pending: boolean }) => void;
}) {
  const [sceneId, setSceneId] = useState('');
  const [name, setName] = useState('');
  const [draft, setDraft] = useState<Item>();
  // 打开/替换草稿时同步基准，用来判定草稿本身是否有未保存编辑。
  const [draftBase, setDraftBase] = useState<Item>();
  const [tag, setTag] = useState('');
  // 尚未点「添加标签」的输入只属于当前草稿：草稿结束（取消/关闭/保存成功）或被其他素材替换时一并清掉，
  // 不留下无主输入让素材库继续报 dirty；进入手机端编辑时草稿未变则保留原输入。
  const changeDraft = (next: Item | undefined) => {
    if (next !== draft) setTag('');
    setDraft(next);
    setDraftBase(next);
  };
  const phoneEditing = usePhoneEditor('prompt-item-editor', draft, changeDraft, undefined);
  const {result: catalog, error: catalogError} = useResults(
    () => client.request<{tools:string[]}>('template.list'), [client]);
  const suggested = draft?.body.trim().split(/[。！？\n]/)[0].slice(0,80) ?? '';
  const [tags,setTags] = useState<string[]>([]);
  const [selected, setSelected] = useState<PromptRef>();
  const [refresh, setRefresh] = useState(0);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const { result: scenes, error: scenesError } = useScenes(client, refresh);
  const initializedScene = useRef(false);
  useEffect(() => {
    if (initializedScene.current || !scenes) return;
    initializedScene.current = true;
    const defaultScene = scenes.find((scene) => scene.id !== shared)?.id ?? shared;
    setSceneId(defaultScene);
  }, [scenes]);
  const selectScene = (id: string) => {
    initializedScene.current = true;
    setSceneId(id);
    changeDraft(undefined);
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
  // 未保存的新场景名、已编辑的素材草稿与进行中的写入都计入工作区状态，防止外部导航卸载本页。
  const dirty = name.trim() !== '' || tag.trim() !== '' ||
    (draft !== undefined && JSON.stringify(draft) !== JSON.stringify(draftBase));
  useEffect(() => { onStateChange?.({ dirty, pending: busy }); }, [dirty, busy, onStateChange]);
  return <section aria-label="场景素材库" className="h-full space-y-3 overflow-y-auto bg-bg p-4 text-sm"
    data-workspace-editor="promptLibrary" data-dirty={dirty} data-pending={busy}>
    <header className="flex justify-between"><h2 className="text-xl font-semibold">场景素材库</h2>
      <button type="button" className={button} onClick={phoneEditing ? () => changeDraft(undefined) : onClose}>关闭</button></header>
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
          setTag(''); changeDraft(emptyItem);
        }}>新建素材</button>}
        <Search key={sceneId} client={client} sceneId={sceneId} refresh={refresh} onTags={setTags} onPick={(item) => {
          changeDraft(undefined);
          setSelected(refOf(item));
        }} />
        {selected && !draft && <ReadItem client={client} sceneId={sceneId} reference={selected}>{(item) => <>
          <ItemBody item={item} />
          <button type="button" className={button} onClick={() => {setTag('');changeDraft(item);}}>修订</button>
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
          <button type="button" className={button} onClick={() => changeDraft(undefined)}>取消</button>
          <button type="button" className={button} onClick={() => void perform(async () => {
            const { id, revision, ...values } = draft;
            if (tag.trim()) values.tags = [...new Set([...values.tags,tag.trim()])];
            const { item } = await client.request<{ item: Item }>('prompt.save', {
              sceneId, ...values, summary: values.summary.trim() || suggested,
              ...Object.fromEntries((['tags', 'duties', 'deliverables', 'capabilities'] as const)
                .map((key) => [key, (values[key] ?? []).map((entry) => entry.trim()).filter(Boolean)])),
              ...(id ? { id, baseRevision: revision } : {}),
            });
            changeDraft(undefined);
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
      {value.role && <PromptBubbleCard tone="role"
        title={<ReferenceLabel client={client} sceneId={sceneId} reference={value.role} />}
        actions={<button type="button" className={button} onClick={() => onChange({ ...value, role: undefined })}>移除角色卡</button>} />}
      <ol className="space-y-2">
        {fragments.map((entry, index) => <li key={entry.id}>
          <PromptBubbleCard tone="fragment" index={`#${index + 1}`}
            title={<ReferenceLabel client={client} sceneId={sceneId} reference={entry} />}
            actions={<>
              <button type="button" className={button} disabled={index === 0} onClick={() => changeOrder(index, -1)}>上移</button>
              <button type="button" className={button} disabled={index + 1 === fragments.length} onClick={() => changeOrder(index, 1)}>下移</button>
              <button type="button" className={button} onClick={() => onChange({ ...value, fragments: fragments.filter((_, i) => i !== index) })}>移除片段</button>
            </>} />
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

/**
 * 群级共享片段组装区（L2）：只允许 `kind='fragment'` 的素材，顺序即注入顺序。
 * 省略 = 保留、空数组 = 清空，由调用方决定是否发送。
 */
export function GroupSharedFragmentsEditor({ client, value, onChange, disabled, readOnly, addLabel = '选用群共享片段' }: {
  client: CoreClient; value: SharedFragmentRef[]; onChange: (value: SharedFragmentRef[]) => void;
  disabled?: boolean; readOnly?: boolean; addLabel?: string;
}) {
  const [catalog, setCatalog] = useState(shared);
  const [picking, setPicking] = useState(false);
  const { result: scenes, error } = useScenes(client, 0, picking);
  const [selected, setSelected] = useState<PromptRef>();
  const [revisionInput, setRevisionInput] = useState('');
  const changeOrder = (index: number, offset: number) => {
    const next = [...value];
    [next[index], next[index + offset]] = [next[index + offset], next[index]];
    onChange(next);
  };
  return <div className="space-y-2">
    {error && <p role="alert">{error}</p>}
    <ol className="space-y-2">
      {value.map((entry, index) => <li key={entry.id}>
        <PromptBubbleCard tone="fragment" index={`#${index + 1}`}
          title={<ReferenceLabel client={client} sceneId={entry.sceneId} reference={entry} />}
          actions={!readOnly && <>
            <button type="button" className={button} disabled={disabled || index === 0} onClick={() => changeOrder(index, -1)}>上移</button>
            <button type="button" className={button} disabled={disabled || index + 1 === value.length} onClick={() => changeOrder(index, 1)}>下移</button>
            <button type="button" className={button} disabled={disabled} onClick={() => onChange(value.filter((item) => item.id !== entry.id))}>移除片段</button>
          </>} />
      </li>)}
    </ol>
    {value.length === 0 && <p className="text-xs text-muted">还没有群共享片段：选用后按顺序注入 L1 工作区规则之后、L3 模板与公告之前。</p>}
    {!readOnly && <>
      <button type="button" className={button} data-testid="group-fragment-add" disabled={disabled}
        onClick={() => setPicking(!picking)}>{picking ? '收起片段选择' : '添加片段'}</button>
      {picking && <>
        <label>片段来源<select className={field} value={catalog} disabled={disabled} onChange={(e) => {
          setCatalog(e.target.value);
          setSelected(undefined);
        }}>
          <option value={shared}>共享库</option>
          {scenes?.filter((scene) => scene.id !== shared).map((scene) => <option key={scene.id} value={scene.id}>{scene.name}</option>)}
        </select></label>
        <Search key={catalog} client={client} sceneId={catalog} kinds={['fragment']} onPick={(item) => {
          setSelected(refOf(item));
          setRevisionInput(String(item.revision));
        }} />
        {selected && <>
          <label>修订版本<input className={field} type="number" min={1} value={revisionInput} onChange={(e) => setRevisionInput(e.target.value)} /></label>
          <button type="button" className={button} disabled={disabled || !Number.isInteger(Number(revisionInput)) || Number(revisionInput) < 1}
            onClick={() => setSelected({ ...selected, revision: Number(revisionInput) })}>读取版本</button>
          <ReadItem client={client} sceneId={catalog} reference={selected}>{(item) => <>
            <ItemBody item={item} />
            <button type="button" className={button} disabled={disabled} onClick={() => {
              const reference = refOf(item);
              onChange(value.some((entry) => entry.id === item.id)
                ? value.map((entry) => entry.id === item.id ? { sceneId: entry.sceneId, ...reference, name: item.name } : entry)
                : [...value, { sceneId: catalog, ...reference, name: item.name }]);
            }}>{addLabel}</button>
          </>}</ReadItem>
        </>}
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

const layerLabels: Record<string, string> = {
  L0: 'L0 全局规则',
  L1: 'L1 项目规则',
  L2: 'L2 群共享片段',
  L3: 'L3 模板与说明',
  L4: 'L4 运行时协议',
};
const statusLabels: Record<string, string> = { loaded: '已加载', truncated: '已截断', skipped: '已跳过' };
const statusTone: Record<string, string> = {
  loaded: pill + ' border-ok text-ok',
  truncated: pill + ' border-warn text-warn',
  skipped: pillNeutral,
};

/** L0→L4 串行气泡流：自动文件层虚线气泡带路径与状态徽章，数据库片段用实线气泡。 */
function LayerBubbles({ layers, showText = true }: { layers: PromptLayerEntry[]; showText?: boolean }) {
  let ordinal = 0;
  return <ol className="space-y-2">
    {layers.map((layer, index) => {
      const file = layer.layer === 'L0' || layer.layer === 'L1';
      const badge = file ? layer.layer : layer.layer === 'L2' ? `#${++ordinal}` : layer.layer;
      const title = [layerLabels[layer.layer] ?? layer.layer, layer.name ?? layer.id,
        layer.revision ? 'v' + layer.revision : ''].filter(Boolean).join(' · ');
      const reason = layer.reason ? '原因：' + layer.reason : '';
      const digest = showText ? '' : layer.sha256.slice(0, 12) + '…';
      return <li key={layer.layer + index}>
        <PromptBubbleCard tone={file ? 'file' : 'fragment'} index={badge} title={title}
          badges={<span className={statusTone[layer.status] ?? pillNeutral}>{statusLabels[layer.status] ?? layer.status}</span>}
          path={layer.path}
          summary={[reason, digest, `${layer.tokens} tokens`, `${layer.chars} 字符`].filter(Boolean).join(' · ')}>
          {showText && layer.text ? <pre className="mt-2 whitespace-pre-wrap break-words">{layer.text}</pre> : null}
        </PromptBubbleCard>
      </li>;
    })}
  </ol>;
}

/**
 * 只读的「已加载规则来源（L0–L4）」气泡列表（成员视图 / 群设置复用）。
 *
 * 只吃 `group.view` 的摘要元数据（无 `text`、`path` 仅文件名），正文去本机
 * `prompt.layers.inspect` 看（change `add-layered-prompts-and-card-assembly` D4）。
 */
export function PromptLayerSources({ layers, hint }: { layers?: PromptLayerEntry[]; hint?: string }) {
  if (!layers?.length) return <p className="text-xs text-muted" data-testid="prompt-layers-empty">
    {hint ?? '这个成员还没有可读的规则来源。'}
  </p>;
  return <div data-testid="prompt-layer-sources">
    <LayerBubbles layers={layers} showText={false} />
  </div>;
}

function PreviewBody({ preview }: { preview: Preview }) {
  return <div className="space-y-2">
    {preview.missingCapabilities?.length ? <p role="status" className="text-warn">缺少能力 · {preview.missingCapabilities.join('、')}</p> : null}
    {preview.layers?.length
      ? <LayerBubbles layers={preview.layers} />
      : <ol className="space-y-2">{preview.segments.map((segment, index) => <li key={index}>
        <PromptBubbleCard tone="fragment" index={`#${index + 1}`}
          title={<>{sourceLabels[segment.source] ?? segment.source}{segment.name || segment.id ? ' · ' + (segment.name ?? segment.id) : ''}{segment.revision ? ' · v' + segment.revision : ''}</>}>
          <pre className="mt-2 whitespace-pre-wrap break-words">{segment.text}</pre>
        </PromptBubbleCard>
      </li>)}</ol>}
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
  /** 统筹角色预设名（仅统筹群模式生效；未选 = 不套用）。 */
  rolePreset?: string;
}

// A lost response may outlive the form. Keep the exact request in the
// current window, isolated by verified root. Never persist notes to disk.
const unfinished = new Map<string, {
  people: PersonDraft[]; notes: string; params: Record<string, unknown>;
  fragments?: SharedFragmentRef[]; workspaceRules?: boolean;
  coordinator?: boolean; workspace?: string;
}>();

/**
 * 统筹角色预设 → 成员 overrides（与 CLI `dev_group.rs::resolve_preset_overrides` 同源）：
 * `toolsSubset = preset.tools ∩ template.tools`（再与手选子集取交，仅收紧不越权），
 * `systemPromptAppend` 取预设提示词（非空时把用户手填的实例追加说明接在其后），
 * `writablePaths` 仅在预设声明为数组时原样透传（缺席 ≠ 空数组）。
 */
export function coordinatorPresetOverrides(
  preset: RolePreset,
  templateTools: string[] | undefined,
  subset: string[] | undefined,
  manualAppend?: string,
): InstanceOverrides {
  const allowed = projectMemberToolSubset(templateTools, subset) ?? templateTools ?? [];
  const presetTools = Array.isArray(preset.tools) ? preset.tools : [];
  const toolsSubset = [...new Set(presetTools.filter((tool) => allowed.includes(tool)))];
  const presetPrompt = preset.systemPrompt?.trim() ?? '';
  const custom = manualAppend?.trim() ?? '';
  const systemPromptAppend = [presetPrompt, custom].filter(Boolean).join('\n\n');
  return {
    toolsSubset,
    ...(systemPromptAppend ? { systemPromptAppend } : {}),
    ...(Array.isArray(preset.writablePaths) ? { writablePaths: [...preset.writablePaths] } : {}),
  };
}

export function ConfiguredCreation({ client, templates, canSubmit = true, requiresUpdate, scope, onClose, onCreate, onTemplatesChanged, editorRequest, remote = false, rolePresets = [], listWorkspaceDirs }: {
  editorRequest?: EditorRequest;
  client: CoreClient; templates: TemplateSummary[]; scope?: string; onClose: () => void;
  onTemplatesChanged?: () => void;
  canSubmit?: boolean;
  requiresUpdate?: boolean;
  /** 配对移动端：不渲染统筹群建群控件（只读活跃列表边界）。 */
  remote?: boolean;
  /** `template.list` 的只读角色预设（含 `coordinator-*`）。 */
  rolePresets?: RolePreset[];
  /** `workspace.listDirs`：供 `FolderPickerDialog` 选择统筹群工作区。 */
  listWorkspaceDirs?: (path: string | null) => Promise<WorkspaceDirsResult>;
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
  const [fragments, setFragments] = useState<SharedFragmentRef[]>(saved?.fragments ?? []);
  const [workspaceRules, setWorkspaceRules] = useState(saved?.workspaceRules ?? true);
  const [coordinatorMode, setCoordinatorMode] = useState(saved?.coordinator ?? false);
  const [workspacePath, setWorkspacePath] = useState(saved?.workspace ?? '');
  const [workspacePickerOpen, setWorkspacePickerOpen] = useState(false);
  const coordinator = !remote && coordinatorMode;
  const coordinatorPresets = coordinator
    ? rolePresets.filter((preset) => preset.name.startsWith('coordinator-'))
    : [];
  const coordinatorMissingWorkspace = coordinator && workspacePath.trim().length === 0;
  // 首屏克制：新增项默认在折叠区，展开后才挂载子编辑器（不提前发 scene.list）。
  const [extrasOpen, setExtrasOpen] = useState(false);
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
    const template = available(person.templateName);
    const toolsSubset = projectMemberToolSubset(template?.tools, person.subset);
    const preset = coordinator && person.rolePreset
      ? rolePresets.find((item) => item.name === person.rolePreset)
      : undefined;
    const overrides: InstanceOverrides = preset
      ? coordinatorPresetOverrides(preset, template?.tools, person.subset, systemPromptAppend)
      : {...(systemPromptAppend && {systemPromptAppend}), ...(toolsSubset && {toolsSubset})};
    return {name:person.name.trim(),templateName:person.templateName,...notes,
      ...(Object.keys(overrides).length > 0 && {overrides})};
  }
  const [confirmedAbsent, setConfirmedAbsent] = useState(false);
  async function submit() {
    if (!canSubmit || locked.current || (!pending && (invalid || coordinatorMissingWorkspace))) return;
    locked.current = true;
    setBusy(true);
    setError('');
    const params = pending ?? {clientRequestId:requestId(), owner:payload(owner),
      ...(commonNotes && {commonNotes}), ...(others.length && {members:others.map(payload)}),
      ...(fragments.length > 0 && {sharedFragments: fragments.map(({sceneId, id, revision}) => ({sceneId, id, revision}))}),
      ...(!workspaceRules && {loadWorkspaceInstructions: false}),
      ...(coordinator && {workspaceIsolationEnabled: true, workspace: workspacePath.trim()})};
    try {
      if (scope) unfinished.set(scope, {people, notes: commonNotes, params, fragments, workspaceRules,
        coordinator, workspace: workspacePath});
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
    data-dirty={!!commonNotes || fragments.length > 0 || !workspaceRules || coordinator || workspacePath.trim().length > 0 || JSON.stringify(people) !== JSON.stringify(baseline.current)}
    data-pending={busy || !!pending}>
    {editing && <TemplatesPage client={client} onCreated={done} onChanged={() => onTemplatesChanged?.()} onClose={() => done()} />}
    <fieldset hidden={!!editing} disabled={busy || !!pending} className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4">
      <h2 className="text-xl font-semibold">和谁聊天</h2>
      {!remote && <div className="space-y-2 rounded-panel border border-line bg-surface p-3">
        <label className="flex flex-wrap items-center gap-2">
          <input type="checkbox" data-testid="coordinator-mode-toggle" checked={coordinatorMode}
            onChange={(e) => setCoordinatorMode(e.target.checked)} />
          开启统筹群模式（多子群并行）
        </label>
        {coordinator && <>
          <p className="text-xs text-muted">开启后群主可按工作区拉起隔离子群并行工作；请先选择工作区目录，并可按需为成员套用统筹角色预设。</p>
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" data-testid="coordinator-workspace-pick" className={button}
              disabled={!listWorkspaceDirs} onClick={() => setWorkspacePickerOpen(true)}>选择工作区目录…</button>
            <span data-testid="coordinator-workspace-path" className="min-w-0 flex-1 truncate text-xs">
              {workspacePath || '尚未选择工作区目录'}
            </span>
          </div>
          {coordinatorMissingWorkspace && <p className="text-xs text-warn">请先选择工作区目录后再提交。</p>}
        </>}
      </div>}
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
          {coordinator && (coordinatorPresets.length > 0
            ? <label className="block">统筹角色预设
                <select className={field} data-testid={`role-preset-${person.key}`} value={person.rolePreset ?? ''}
                  onChange={(e) => patch(person.key, { rolePreset: e.target.value || undefined })}>
                  <option value="">无预设</option>
                  {coordinatorPresets.map((preset) => <option key={preset.name} value={preset.name}>
                    {preset.label ? `${preset.label}（${preset.name}）` : preset.name}
                  </option>)}
                </select>
              </label>
            : <p className="text-xs text-muted">当前核心未提供统筹角色预设（template.list 无 rolePresets），可升级电脑端后使用。</p>)}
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
      <details className="rounded-panel border border-line bg-surface p-3" onToggle={(e) => setExtrasOpen(e.currentTarget.open)}>
        <summary className="cursor-pointer">群共享片段与工作区规则 · {fragments.length} 条片段 · 工作区规则{workspaceRules ? '开' : '关'}</summary>
        <div className="mt-2 space-y-2">
          <label className="flex flex-wrap items-center gap-2">
            <input type="checkbox" checked={workspaceRules} onChange={(e) => setWorkspaceRules(e.target.checked)} />
            自动加载工作区规则（AGENTS.md / CLAUDE.md）
          </label>
          <p className="text-xs text-muted">规则文件按 L0 全局 → L1 工作区 → L2 群共享片段 → L3 模板与公告 → L4 运行时协议的顺序注入；外部执行器（Codex/Antigravity）会用它们自己的发现机制而不重复写入。</p>
          {extrasOpen && <GroupSharedFragmentsEditor client={client} value={fragments} onChange={setFragments} />}
        </div>
      </details>
      {invalid && <p className="text-warn">请为第 {people.indexOf(invalid)+1} 位选择有效模板和不重复的显示名。
        {!available(invalid.templateName) && <button type="button" className={button} onClick={onTemplatesChanged}>刷新模板</button>}
      </p>}
    </fieldset>
    {!editing && <footer className="border-t border-line p-3 pb-prompt-safe">
      {error && <p role="alert" className="text-danger">{error}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" data-workspace-cancel className={button} disabled={busy} onClick={() => {
          if (confirmedAbsent && scope && unfinished.get(scope)?.params === pending) unfinished.delete(scope);
          onClose();
        }}>取消</button>
        <button type="button" data-workspace-save className="rounded-card bg-accent px-4 py-2 text-bg disabled:opacity-40"
          disabled={!canSubmit || busy || (!pending && (!!invalid || coordinatorMissingWorkspace))} onClick={() => void submit()}>
          {requiresUpdate ? '请更新电脑端后建群' : !canSubmit ? '等待电脑确认建群能力' : confirmedAbsent ? '重试建群' : pending ? '核对建群结果' : others.length ? '创建群聊 · ' + people.length + ' 人' : '和 ' + owner.name + ' 开聊'}
        </button>
      </div>
    </footer>}
    {workspacePickerOpen && listWorkspaceDirs && <FolderPickerDialog
      title="选择统筹群工作区"
      initialPath={pickerStartPath(workspacePath || null)}
      listDirs={listWorkspaceDirs}
      onConfirm={async (path) => { setWorkspacePath(path); return null; }}
      onClose={() => setWorkspacePickerOpen(false)}
    />}
  </section>;
}
