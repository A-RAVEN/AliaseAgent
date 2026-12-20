import { useEffect, useState } from 'react';
import type { CoreClient } from '../protocol';
import { memoryStylePayload, type TemplateFormState } from '../manage/logic';

interface Preview {
  style?: string | null;
  provider: string;
  origin?: string | null;
  model: string;
  window: number;
  template: string;
  crossProvider: boolean;
  scope: string;
  route: string;
  version: string;
  needsReview: boolean;
  l1: string;
  l2: string;
}

export function useCompactionPreview(client: CoreClient, form: TemplateFormState | string | null, styles?: unknown) {
  const key = typeof form === 'string' ? JSON.stringify({ name: form }) :
    form && form.name.trim() && form.provider && form.model.trim() ? JSON.stringify({
      name: form.name.trim(), provider: form.provider, model: form.model.trim(),
      maxContextTokens: form.maxContextTokens, compactionTemplate: form.compactionTemplate ?? '',
      ...memoryStylePayload(form),
    }) : '';
  const [result, setResult] = useState<{ key: string; preview?: Preview; error?: string }>();
  useEffect(() => {
    if (!key) return;
    let active = true;
    const timer = setTimeout(() => {
      client.request<{ compactionPreview: Preview }>('template.list', { compactionPreview: JSON.parse(key) })
        .then(({ compactionPreview }) => {
          if (active) setResult({ key, preview: compactionPreview });
        }).catch((err: unknown) => {
          if (active) setResult({ key, error: err instanceof Error ? err.message : String(err) });
        });
    }, 200);
    return () => { active = false; clearTimeout(timer); };
  }, [client, key, styles]);
  return result?.key === key ? result : { key };
}

export function CompactionPreview({ result, expanded = false }: {
  result: ReturnType<typeof useCompactionPreview>; expanded?: boolean;
}) {
  const p = result.preview;
  if (!p) return <p className="text-xs text-muted">{result.error ??
    (result.key ? '正在核对整理目标…' : '填写模板名称和模型后可预览。')}</p>;
  return <div className="space-y-2 rounded-card border border-line bg-surface p-3 text-xs text-fg [overflow-wrap:anywhere]">
    <p>整理旧对话：较早的对话会被整理成摘要，供后续继续使用。</p>
    {p.style && <p className="font-semibold">记忆风格 · {p.style}</p>}
    <p className="font-semibold">整理模板 {p.template || '沿用当前模型'} · 整理服务 {p.provider} · 模型 {p.model}</p>
    {p.origin && <p className="text-muted">接收服务 {p.origin}</p>}
    <p className="text-muted"><span className="font-semibold">范围与生效时机</span>：<span>{p.scope}</span></p>
    {p.crossProvider && <p role="alert">跨服务发送，请在保存前核对接收方 {p.provider}。</p>}
    {p.needsReview && <p role="alert">整理服务或模型已变化，已停止发送。保存后使用上方新去向。</p>}
    <details open={expanded}>
      <summary className="cursor-pointer font-semibold">版本、窗口、层级与详细提示</summary>
      <div className="mt-1 space-y-2">
        <p className="text-muted">版本 {p.version} · 窗口 {p.window.toLocaleString()}</p>
        <p className="text-muted">整理方式 {p.route}</p>
        {(['l1', 'l2'] as const).map(level => <div key={level}>
          <p className="font-semibold">{level === 'l1' ? 'L1 · 工作现场' : 'L2 · 长期记忆'}</p>
          <p className="mt-1 whitespace-pre-wrap leading-relaxed">{p[level]}</p>
        </div>)}
      </div>
    </details>
  </div>;
}

export function SavedCompaction({ client, name, onClose }: {
  client: CoreClient; name: string; onClose: () => void;
}) {
  const result = useCompactionPreview(client, name);
  return <section className="flex h-full min-h-0 flex-col bg-surface text-fg">
    <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
      <h2 className="text-sm font-semibold">整理预览 · {name}</h2>
      <button type="button" onClick={onClose} className="rounded-card border border-line px-3 py-1 text-sm">关闭</button>
    </header>
    <div className="min-h-0 overflow-y-auto p-4">
      <CompactionPreview result={result} />
    </div>
  </section>;
}
