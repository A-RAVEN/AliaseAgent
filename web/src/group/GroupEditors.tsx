import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { CoreClient, InstanceOverrides, TemplateSummary } from '../protocol';
import { InstancePromptFields, type InstancePromptDraft } from '../components/PromptLibrary';

const field = 'block w-full rounded-card border border-line bg-bg px-2 py-2';
const secondary = 'rounded-card border border-line px-3 py-2';
const primary = 'rounded-card bg-accent px-3 py-2 text-bg disabled:opacity-50';

export function templateMemberTools(
  summaries: TemplateSummary[] | undefined,
  template: string,
  catalog: string[],
): string[] | undefined {
  const authorized = summaries?.find(item => item.name === template)?.tools;
  return authorized && [...new Set(authorized)].filter(tool => catalog.includes(tool));
}

export function projectMemberToolSubset(
  tools: string[] | undefined,
  subset: string[] | undefined,
): string[] | undefined {
  if (tools === undefined || subset === undefined) return subset;
  return tools.filter(tool => subset.includes(tool));
}

export function MemberToolSubset({ tools, subset, disabled = false, memberId, onChange }: {
  tools: string[];
  subset: string[] | undefined;
  disabled?: boolean;
  memberId?: string;
  onChange: (subset: string[] | undefined) => void;
}) {
  const selected = projectMemberToolSubset(tools, subset) ?? tools;
  return <>
    <label className="block py-1">
      <input type="checkbox" checked={subset !== undefined} disabled={disabled}
        onChange={e => onChange(e.target.checked ? [...tools] : undefined)} /> 自定义工具子集
    </label>
    {tools.map(tool => <label key={tool} className="flex items-center gap-1">
      <input type="checkbox" checked={selected.includes(tool)} disabled={disabled}
        data-testid={memberId && `tool-${memberId}-${tool}`}
        onChange={e => onChange(e.target.checked
          ? [...selected, tool]
          : selected.filter(value => value !== tool))} />
      <span>{tool}</span>
    </label>)}
  </>;
}

function Editor({ title, testId, action, onSave, onClose, children }: {
  title: string; testId: string; action: string; onSave: () => Promise<void>;
  onClose: () => void; children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const lock = useRef(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => {
    const node = dialog.current!;
    if (node.showModal) node.showModal();
    else node.setAttribute('open', ''); // DOM test environments without native dialogs
    node.querySelector<HTMLElement>('[data-initial-focus]')?.focus();
    return () => { if (node.open && node.close) node.close(); };
  }, []);
  async function submit() {
    if (lock.current) return;
    lock.current = true;
    setSaving(true);
    setError('');
    try {
      await onSave();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      lock.current = false;
      setSaving(false);
    }
  }
  return <dialog ref={dialog} data-testid={testId} aria-label={title} aria-modal="true"
    onCancel={e => { e.preventDefault(); if (!lock.current) onClose(); }}
    onKeyDown={e => {
      if (e.key !== 'Escape') return;
      e.stopPropagation();
      if (e.nativeEvent.isComposing) return;
      e.preventDefault();
      if (!lock.current) onClose();
    }}
    className="fixed inset-0 m-auto group-editor-dialog overflow-y-auto rounded-panel border border-line bg-surface p-4 text-sm text-fg backdrop:bg-black/60">
    <h2 className="mb-3 text-base font-semibold">{title}</h2>
    <form onSubmit={e => { e.preventDefault(); void submit(); }}>
      <fieldset className="min-w-0 space-y-3" disabled={saving}>{children}</fieldset>
      {error && <p role="alert" className="mt-3 text-danger">{error}</p>}
      <div className="mt-4 flex justify-end gap-2">
        <button type="button" disabled={saving} className={secondary} onClick={onClose}>取消</button>
        <button type="submit" disabled={saving} data-testid={testId === 'member-add-dialog' ? 'member-add' : 'group-announcement-save'} className={primary}>{action}</button>
      </div>
    </form>
  </dialog>;
}

export function GroupSettingsDialog({ onClose, children }: { onClose: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current!;
    if (node.showModal) node.showModal();
    else node.setAttribute('open', '');
    return () => { if (node.open && node.close) node.close(); };
  }, []);
  return <dialog ref={dialog} data-testid="group-settings-dialog" aria-label="群设置" aria-modal="true"
    onCancel={event => { event.preventDefault(); onClose(); }}
    className="fixed inset-0 m-auto group-editor-dialog overflow-y-auto rounded-panel border border-line bg-surface p-4 text-sm text-fg backdrop:bg-black/60">
    <h2 className="mb-3 text-base font-semibold">群设置</h2>
    {children}
    <div className="mt-4 flex justify-end">
      <button type="button" data-testid="group-settings-close" className={secondary} onClick={onClose}>关闭</button>
    </div>
  </dialog>;
}

export function AnnouncementEditor({ value, onSave, onClose }: {
  value: string; onSave: (value: string) => Promise<void>; onClose: () => void;
}) {
  const [draft, setDraft] = useState(value);
  return <Editor title="群公告" testId="group-announcement-dialog" action="保存" onSave={() => onSave(draft)} onClose={onClose}>
    <label className="block">公告内容<textarea data-testid="group-announcement-input" data-initial-focus
      value={draft} onChange={e => setDraft(e.target.value)} rows={7} className={field} /></label>
    <p className="text-xs text-muted">所有成员从下一次模型调用起使用新公告。留空保存可清空公告。</p>
  </Editor>;
}

export function AddMemberDialog({ client, groupId, commonNotes, templates, summaries, toolNames, onSaved, onClose }: {
  client: CoreClient; groupId: string; commonNotes?: string | null; templates: string[]; summaries?: TemplateSummary[];
  toolNames: string[]; onSaved: () => void; onClose: () => void;
}) {
  const [template, setTemplate] = useState(templates[0] ?? '');
  const [name, setName] = useState(template);
  const [named, setNamed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [draft, setDraft] = useState<InstancePromptDraft>({});
  const [subset, setSubset] = useState<string[] | undefined>();
  const selected = summaries?.find(item => item.name === template);
  const tools = templateMemberTools(summaries, template, toolNames);
  const projected = projectMemberToolSubset(tools, subset);
  async function add() {
    if (!template) throw new Error('请选择 Agent 模板');
    if (!name.trim()) throw new Error('请输入成员显示名');
    if (tools === undefined && subset !== undefined) throw new Error('无法读取目标模板的工具清单，请刷新后重试');
    const overrides: InstanceOverrides = {};
    if (draft.systemPromptAppend) overrides.systemPromptAppend = draft.systemPromptAppend;
    if (projected !== undefined) overrides.toolsSubset = projected;
    await client.request('group.member.add', {
      groupId, name: name.trim(), templateName: template,
      ...(draft.promptComposition !== undefined && { promptComposition: draft.promptComposition }),
      ...(draft.privateNotes !== undefined && { privateNotes: draft.privateNotes }),
      ...(Object.keys(overrides).length > 0 && { overrides }),
    });
    onSaved();
  }
  return <Editor title="添加成员" action="加入" testId="member-add-dialog" onSave={add} onClose={onClose}>
    <label className="block">Agent 模板<select data-testid="member-template-select" className={field} value={template} onChange={e => {
      const value = e.target.value;
      setTemplate(value);
      if (!named) setName(value);
      setDraft(({ promptComposition: _, ...rest }) => rest);
    }}>{templates.map(value => <option key={value}>{value}</option>)}</select></label>
    <label className="block">显示名<input data-initial-focus data-testid="member-name-input" value={name} className={field}
      onFocus={e => e.target.select()} onChange={e => { setName(e.target.value); setNamed(true); }} /></label>
    <button type="button" aria-expanded={expanded} className={secondary} onClick={() => setExpanded(!expanded)}>
      {expanded ? '收起成员提示词' : '配置成员提示词'}
    </button>
    {expanded && <InstancePromptFields key={template} client={client} groupId={groupId} groupCommonNotes={commonNotes}
      template={selected} tools={projected} draft={draft} onChange={setDraft} />}
    {((tools?.length ?? 0) > 0 || subset !== undefined) && <details><summary>配置成员工具</summary>
      <MemberToolSubset tools={tools ?? []} subset={subset} disabled={tools === undefined} onChange={setSubset} />
    </details>}
  </Editor>;
}
