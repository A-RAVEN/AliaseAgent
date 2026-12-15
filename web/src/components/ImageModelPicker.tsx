import type { ConfigGetResult, ImageGenerationTarget } from '../protocol';

type Providers = ConfigGetResult['providers'];

function optionKey(target: ImageGenerationTarget) {
  return JSON.stringify([target.provider_id, target.source, target.source === 'catalog' ? target.model : '']);
}

export function imageTargetLabel(target: ImageGenerationTarget | null, providers: Providers) {
  if (!target) return '尚未设置';
  const name = Object.entries(providers).find(([, value]) => value.provider_id === target.provider_id)?.[0];
  return (name ?? 'Provider 已删除') + ' / ' + target.model;
}

export function ImageModelPicker({ providers, value, onChange, defaultTarget, global = false }: {
  providers: Providers;
  value: ImageGenerationTarget | null;
  onChange: (target: ImageGenerationTarget | null) => void;
  defaultTarget?: ImageGenerationTarget | null;
  global?: boolean;
}) {
  const catalog: { label: string; target: ImageGenerationTarget }[] = [];
  const manual: typeof catalog = [];
  for (const [name, provider] of Object.entries(providers)) {
    const id = provider.provider_id;
    if (!id || provider.kind === 'codex' || provider.kind === 'antigravity') continue;
    for (const model of new Set(provider.image_models)) {
      catalog.push({ label: model + ' · ' + name, target: { provider_id: id, model, source: 'catalog' } });
    }
    manual.push({ label: '手填模型 ID · ' + name, target: {
      provider_id: id, model: value?.provider_id === id ? value.model : '', source: 'manual',
    } });
  }
  const choices = [...catalog, ...manual];
  const selected = value ? optionKey(value) : '';
  const missing = value && !choices.some(choice => optionKey(choice.target) === selected);
  const field = 'mt-1 block w-full rounded-card border border-line bg-bg px-2 py-1 text-sm text-fg';
  return <fieldset className="grid gap-2 rounded-card border border-line p-3">
    <legend className="px-1 text-sm font-semibold">{global ? '默认生图模型' : '生图工具使用的模型'}</legend>
    <label className="text-xs text-muted">生图模型
      <select className={field} value={selected} onChange={event => {
        onChange(choices.find(choice => optionKey(choice.target) === event.target.value)?.target ?? null);
      }}>
        <option value="">{global ? '未指定' : '跟随全局 · ' + imageTargetLabel(defaultTarget ?? null, providers)}</option>
        {missing && <option value={selected} disabled>{imageTargetLabel(value, providers)}（当前目录未列出）</option>}
        {catalog.map(({ label, target }) => <option key={optionKey(target)} value={optionKey(target)}>{label}</option>)}
        {manual.length > 0 && <optgroup label="手动指定模型">
          {manual.map(({ label, target }) => <option key={optionKey(target)} value={optionKey(target)}>{label}</option>)}
        </optgroup>}
      </select>
    </label>
    {value?.source === 'manual' && <label className="text-xs text-muted">完整生图模型 ID
        <input className={field} value={value.model} onChange={event => onChange({ ...value, model: event.target.value })}/>
      </label>}
  </fieldset>;
}
