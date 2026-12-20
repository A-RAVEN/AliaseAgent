import { useLayoutEffect, useState } from 'react';
import type { TemplateFormState } from '../manage/logic';
import type { CoreClient, MemoryStyle } from '../protocol';

const fields = [
  ['compactionInstructions', '通用整理要求'],
  ['compactionL1Instructions', 'L1 工作现场补充'],
  ['compactionL2Instructions', 'L2 长期记忆补充'],
] as const;

type Preferences = Pick<MemoryStyle, typeof fields[number][0]>;
type Draft = Preferences & { name: string; originalName?: string };

function requirements(source: TemplateFormState | MemoryStyle): Preferences {
  return {
    compactionInstructions: source.compactionInstructions ?? '',
    compactionL1Instructions: source.compactionL1Instructions ?? '',
    compactionL2Instructions: source.compactionL2Instructions ?? '',
  };
}

const button = 'rounded-card border border-line px-2 py-1 text-xs text-fg disabled:opacity-40';
const input = 'mt-1 block w-full rounded-card border border-line bg-surface p-2 text-sm text-fg';

function Instructions({ value, change }: {
  value: Preferences; change: (patch: Partial<Preferences>) => void;
}) {
  return fields.map(([field, label]) => (
    <label key={field} className="mt-2 block text-xs text-muted">{label}
      <textarea rows={2} className={input} value={value[field]}
        onChange={e => change({ [field]: e.target.value })} />
    </label>
  ));
}

export function MemoryStyleEditor({ client, styles, form, change, refresh, disabled, onEditing }: {
  client: CoreClient;
  styles: MemoryStyle[];
  form: TemplateFormState;
  change: (patch: Partial<TemplateFormState>) => void;
  refresh: () => Promise<void>;
  disabled: boolean;
  onEditing: (active: boolean) => void;
}) {
  const [draft, setDraft] = useState<Draft>();
  const [deleting, setDeleting] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const editing = !!draft || deleting;
  useLayoutEffect(() => {
    onEditing(editing);
    return () => onEditing(false);
  }, [editing, onEditing]);
  const selected = styles.find(s => s.name === form.compactionStyle);
  const local = requirements(form);
  const manual = Object.values(local).some(v => v.trim());
  const affected = selected?.users?.join('、');
  const cancel = () => { setDraft(undefined); setDeleting(false); setError(''); };

  const submit = async () => {
    if (draft?.originalName && !window.confirm('修改共享风格将同步影响 ' + (affected || '后续引用它的模板') + '。取消外层模板编辑也不会撤销，确认保存？')) return;
    setPending(true);
    setError('');
    try {
      if (deleting && selected) {
        await client.request('compactionStyle.delete', { name: selected.name });
        change({ compactionStyle: '', ...requirements(selected) });
      } else if (draft) {
        await client.request('compactionStyle.save', draft);
        change({ compactionStyle: draft.name.trim() });
      }
      cancel();
      await refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setPending(false);
    }
  };

  return <fieldset className="min-w-0 space-y-2 text-xs text-muted" disabled={disabled || pending}>
    <label className="block">记忆风格
      <select data-workspace-field="memoryStyle" className={input} value={form.compactionStyle ?? ''} disabled={!!draft || deleting}
        onChange={e => change({ compactionStyle: e.target.value })}>
        <option value="">{manual ? '自定义要求' : '默认整理'}</option>
        {form.compactionStyle && !selected && <option value={form.compactionStyle}>风格已失效，请重新选择</option>}
        {styles.map(style => <option key={style.name} value={style.name}>{style.name}</option>)}
      </select>
    </label>
    {selected && <details><summary className="cursor-pointer py-1">查看风格要求</summary>
      {[selected.compactionInstructions, selected.compactionL1Instructions, selected.compactionL2Instructions].map((text,i)=>
        text && <p key={i} className="whitespace-pre-wrap [overflow-wrap:anywhere]">{text}</p>)}
    </details>}
    {!draft && !deleting && <>
      {selected && <button type="button" className={button}
        onClick={() => change({ compactionStyle: '', ...requirements(selected) })}>只调整当前模板</button>}
      <details><summary className="cursor-pointer py-1">管理共享风格</summary>
      <div className="flex flex-wrap gap-2">
        {selected && <button type="button" className={button}
          onClick={() => setDraft({ ...requirements(selected), originalName: selected.name, name: selected.name })}>
          编辑风格
        </button>}
        <button type="button" className={button}
          onClick={() => setDraft({ ...requirements(selected ?? form), name: '' })}>
          {selected || manual ? '另存为新风格' : '新建风格'}
        </button>
        {selected && <>
          <button type="button" className={button} onClick={() => setDeleting(true)}>删除风格</button>
        </>}
      </div></details>
      {!form.compactionStyle && <details>
        <summary className="cursor-pointer">高级设置 · 自定义要求</summary>
        <Instructions value={local} change={change} />
      </details>}
    </>}
    {(draft || deleting) && <div className="space-y-2 rounded-card border border-line p-3">
      {(deleting || draft?.originalName) && affected && <p>使用中的模板有 {affected}。</p>}
      {deleting && <p>删除「{selected?.name}」后，引用它的模板会保留当前文字，改为自定义要求。</p>}
      {draft && <>
        <p>{draft.originalName ? '保存风格会同步更新所有引用它的模板。' : '新建后，请保存当前模板来应用此风格。'}</p>
        <label className="block">风格名称
          <input className={input} value={draft.name} onChange={e => setDraft({ ...draft, name: e.target.value })} />
        </label>
        <Instructions value={draft} change={patch => setDraft({ ...draft, ...patch })} />
      </>}
      {error && <p role="alert" className="text-danger">{error}</p>}
      <div className="flex gap-2">
        <button type="button" className={button} onClick={cancel}>取消操作</button>
        <button type="button" className={button} onClick={() => void submit()}
          disabled={draft ? !draft.name.trim() || !fields.some(([key]) => draft[key].trim()) : !selected}>
          {deleting ? '确认删除风格' : '保存风格'}
        </button>
      </div>
    </div>}
  </fieldset>;
}
