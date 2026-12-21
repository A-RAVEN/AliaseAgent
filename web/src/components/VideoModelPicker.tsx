// 视频生成目标选择器（change `add-async-video-generation` 1.1/1.2）：
// 复用生图选择器的交互（全局未设置/模板跟随全局、固定候选、手填、不可用保留），
// 只读写目标对象，保存或选择都不会触发生成请求。
import type { VideoGenerationConfig, VideoGenerationTarget } from '../protocol';

type Candidates = VideoGenerationConfig['candidates'];

export const emptyVideoGenerationConfig: VideoGenerationConfig = {
  candidates: [],
  default: { target: null, available: false, reason: '当前核心未提供视频生成目录' },
};

function optionKey(target: VideoGenerationTarget) {
  return JSON.stringify([target.provider_id, target.source, target.source === 'default' ? '' : target.model]);
}

const sourceLabels: Record<VideoGenerationTarget['source'], string> = {
  catalog: '目录声明的视频输出模型',
  manual: '手填完整 provider/model',
  default: '网关默认路由（不指定模型）',
};

export function videoTargetLabel(target: VideoGenerationTarget | null, candidates: Candidates, manual?: VideoGenerationConfig['manual']) {
  if (!target) return '尚未设置';
  const name = [...candidates,...(manual ?? [])].find(candidate => candidate.provider_id === target.provider_id)?.provider;
  if (target.source === 'default') return (name ?? '来源暂不可用') + ' / 网关默认路由（不指定模型）';
  return (name ?? '来源暂不可用') + ' / ' + target.model;
}

/** 当前选中的目标是否可用及禁用原因；null 表示未发现禁用原因。 */
export function videoTargetReason(target: VideoGenerationTarget | null, config: VideoGenerationConfig) {
  if (!target) return config.default.reason ?? '尚未设置视频生成目标';
  const match = config.candidates.find(candidate => optionKey(candidate) === optionKey(target));
  if (match?.available || target.source==='manual' && config.manual?.some(m=>m.provider_id===target.provider_id) && /^[^\s/]+\/\S+$/.test(target.model)) return null;
  return match?.reason ?? '当前目录未列出该目标，可能已不可用';
}

export function VideoModelPicker({ config, value, onChange, defaultTarget, global = false }: {
  config: VideoGenerationConfig;
  value: VideoGenerationTarget | null;
  onChange: (target: VideoGenerationTarget | null) => void;
  defaultTarget?: VideoGenerationTarget | null;
  global?: boolean;
}) {
  const providers: { name: string; id: string }[] = [];
  for (const candidate of config.manual ?? config.candidates) {
    if (!providers.some(provider => provider.id === candidate.provider_id)) {
      providers.push({ name: candidate.provider, id: candidate.provider_id });
    }
  }
  const choices: { label: string; target: VideoGenerationTarget; available: boolean; reason: string | null }[] =
    config.candidates.map(candidate => ({
      label: candidate.label,
      target: { provider_id: candidate.provider_id, model: candidate.model, source: candidate.source },
      available: candidate.available,
      reason: candidate.reason,
    }));
  const manual: typeof choices = providers.map(provider => ({
    label: '手填模型 ID · ' + provider.name,
    target: {
      provider_id: provider.id,
      model: value?.provider_id === provider.id && value.model ? value.model : '',
      source: 'manual' as const,
    },
    available: true,
    reason: null,
  }));
  const selected = value ? optionKey(value) : '';
  const missing = value && !choices.concat(manual).some(choice => optionKey(choice.target) === selected);
  const reason = value ? videoTargetReason(value, config) : null;
  const available=value ? !reason : config.default.available;
  const selectedReason=value ? reason : config.default.reason;
  const field = 'mt-1 block w-full rounded-card border border-line bg-bg px-2 py-1 text-sm text-fg';
  return <fieldset className="grid gap-2 rounded-card border border-line p-3">
    <legend className="px-1 text-sm font-semibold">{global ? '默认视频生成模型' : '视频生成使用的模型'}</legend>
    <label className="text-xs text-muted">视频生成模型
      <select data-workspace-field="videoModel" data-source={value?.source ?? (global?'unset':'inherit')}
        data-available={available} data-reason={selectedReason ?? ''} className={field} value={selected} onChange={event => {
        onChange(choices.concat(manual).find(choice => optionKey(choice.target) === event.target.value)?.target ?? null);
      }}>
        <option value="">{global ? '未设置' : '跟随全局 · ' + videoTargetLabel(defaultTarget ?? null, config.candidates, config.manual)}</option>
        {missing && <option value={selected} disabled>
          {videoTargetLabel(value, config.candidates,config.manual)}（{reason ?? '当前不可用'}）
        </option>}
        {choices.length > 0 && <optgroup label="目录中的视频生成目标">
          {choices.map(choice => <option key={optionKey(choice.target)} value={optionKey(choice.target)} disabled={!choice.available}>
            {choice.label}{!choice.available && choice.reason ? '（不可用：' + choice.reason + '）' : ''}
          </option>)}
        </optgroup>}
        {manual.length > 0 && <optgroup label="手动指定模型">
          {manual.map(choice => <option key={optionKey(choice.target)} value={optionKey(choice.target)}>{choice.label}</option>)}
        </optgroup>}
      </select>
    </label>
    {value ? <p className="text-xs text-muted">
      来源：{sourceLabels[value.source]}{reason ? ' · 不可用：' + reason : ' · 可用'}
    </p> : <p className="text-xs text-muted">
      {global ? (config.default.target ? '保留原设置，未保存前不改变。' : '尚未设置视频生成目标。') : '未固定时跟随全局：' + (config.default.target ? '已设置目标' : '尚未设置') + '。'}
    </p>}
    {defaultTarget && !global && !config.default.available && config.default.reason &&
      <p className="text-xs text-muted">全局目标不可用：{config.default.reason}</p>}
    {value?.source === 'manual' && <label className="text-xs text-muted">完整视频模型 ID（provider/model）
      <input className={field} value={value.model} onChange={event => onChange({ ...value, model: event.target.value })}/>
    </label>}
    <p className="text-xs text-muted">保存设置不会生成视频。实际生成可能计费。</p>
  </fieldset>;
}
