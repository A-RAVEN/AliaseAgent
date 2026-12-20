// 首启向导（change `web-management-ui` 任务 3.5 / design D11）。
//
// 流程：
//   ① 填 provider 三要素 → ② `provider.probeFetch`（**只探测不写盘**）
//   → ③ 选 catalog **首项**模型（不硬编码任何模型名）→ ④ 建 general（模态可选 image）
//   → ⑤ Start：`config.save`（带探测到的目录）+ `template.save` + 组合根同步（核心做）。
//
// 探测失败或中途放弃都不写盘（probeFetch 不落盘）——不会留半份配置。
import { capabilities } from './ModelSearch';
import { useEffect, useState, useRef } from 'react';

import {
  pickDefaultModel,
  wizardProviderPayload,
  wizardTemplatePayload,
} from '../manage/logic';
import type { CoreClient } from '../protocol';

import type { CatalogEntry } from '../protocol';

export interface WizardProps {
  client: CoreClient;
  onDone: () => void;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function Wizard({ client, onDone }: WizardProps) {
  const [providerName, setProviderName] = useState('magpie');
  const [baseUrl, setBaseUrl] = useState('');
  const [apiKey, setApiKey] = useState('');
  const [localAntigravity, setLocalAntigravity] = useState<string>();
  const [localTools, setLocalTools] = useState<Record<string, string[]>>({});
  const [localCodex, setLocalCodex] = useState<string>();
  const [step, setStep] = useState<'provider' | 'model'>('provider');
  const [entries, setEntries] = useState<CatalogEntry[]>([]);
  const [selectedModel, setSelectedModel] = useState('');
  const [includeImage, setIncludeImage] = useState(false);
  const [defaultTools, setDefaultTools] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [probing, setProbing] = useState(false);
  const [saving, setSaving] = useState(false);
  const busy = probing || saving;

  useEffect(() => {
    client
      .request<{ defaultTools: string[]; localCodex?: string; localAntigravity?: string; executionTargets?: {provider: string; recommendedTools?: string[]}[] }>('template.list', { includeLocalCodex: true, includeLocalAntigravity: true })
      .then((result) => {
        setDefaultTools(result.defaultTools ?? []);
        setLocalCodex(result.localCodex);
        setLocalAntigravity(result.localAntigravity);
        setLocalTools(Object.fromEntries((result.executionTargets ?? []).map(t => [t.provider, t.recommendedTools ?? result.defaultTools ?? []])));
      })
      .catch(() => setDefaultTools([]));
  }, [client]);

  const revision = useRef(0);
  const [override,setOverride]=useState<boolean>();
  const [pending,setPending]=useState<string>();
  const invalidate=()=>{
    if(saving)return;
    revision.current++;
    setProbing(false);
    setEntries([]); setPending(undefined);setOverride(undefined);setError(null);
  };
  const choose=(id:string, confirmed=false)=>{
    const caps=capabilities(entries.find(e=>e.id===id));
    if(!confirmed && caps.known && override!==undefined && override!==caps.inputs.includes('image')){
      setPending(id);return;
    }
    setSelectedModel(id);setPending(undefined);
    setIncludeImage(caps.known ? caps.inputs.includes('image') : override ?? false);
    if(caps.known)setOverride(undefined);
  };
  const probe = async () => {
    const current=++revision.current;
    setError(null);
    setProbing(true);
    try {
      const result = await client.request<{
        ok: boolean;
        entries: CatalogEntry[];
        error: string | null;
        errorFilePath?: string | null;
      }>('provider.probeFetch', {
        providerName: providerName.trim(),
        baseUrl: baseUrl.trim(),
        apiKey: apiKey.trim(),
      });
      if(current!==revision.current)return;
      if (!result.ok) {
        setError(
          `探测失败：${result.error ?? '(未知原因)'}` +
            (result.errorFilePath ? `（完整响应见 ${result.errorFilePath}）` : ''),
        );
        return;
      }
      if (result.entries.length === 0) {
        setError('探测成功但目录为空：这个网关没有返回任何模型，无法确定模型名与上下文窗口。');
        return;
      }
      // 首项即默认值 —— **不硬编码**任何模型名（design D11）。
      const first = pickDefaultModel(result.entries);
      if (first === null) {
        setError('目录条目缺少模型 id：无法确定模型名，向导不会写出配置。');
        return;
      }
      setEntries(result.entries);
      setSelectedModel(first);
      setIncludeImage(capabilities(result.entries.find(e=>e.id===first)).inputs.includes('image'));
      setStep('model');
    } catch (probeError: unknown) {
      if(current!==revision.current)return;
      setError(`探测失败：${errorText(probeError)}`);
    } finally {
      if(current===revision.current)setProbing(false);
    }
  };

  const startLocal = async (target: string) => {
    if(busy)return;
    setSaving(true);
    setError(null);
    try {
      await client.request('template.save', wizardTemplatePayload({
        providerName: target, model: '', includeImage: false, defaultTools: localTools[target] ?? defaultTools,
      }));
      onDone();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setSaving(false);
    }
  };

  const start = async () => {
    setError(null);
    if (pending || busy) return;
    if (!selectedModel) {
      setError('还没有选中模型：先探测目录并选择首项。');
      return;
    }
    setSaving(true);
    try {
      const providerPayload = wizardProviderPayload({
        name: providerName,
        baseUrl,
        apiKey,
        models: entries,
      });
      await client.request('config.save', providerPayload);
      await client.request(
        'template.save',
        wizardTemplatePayload({
          providerName: providerName.trim(),
          model: selectedModel,
          includeImage,
          defaultTools,
        }),
      );
      onDone();
    } catch (startError: unknown) {
      setError(`首启配置写入失败：${errorText(startError)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <section
      data-testid="wizard"
      className="mx-auto mt-16 w-full max-w-xl rounded-panel border border-line bg-surface p-6 text-fg shadow-e2"
      aria-label="首启向导"
    >
      <h2 className="text-xl font-semibold">首次启动：选择 Agent 的运行方式</h2>
      <p className="mt-1 text-xs text-muted">
        可以连接模型网关，也可以使用检测到的本地 Codex 或 Antigravity。
      </p>

      {error && (
        <p
          data-testid="wizard-error"
          className="mt-3 rounded-card border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger"
        >
          {error}
        </p>
      )}

      {step === 'provider' && localAntigravity && (
        <button type="button" disabled={busy} onClick={() => void startLocal(localAntigravity)}
          className="mt-4 me-2 rounded-card bg-accent px-3 py-2 text-sm font-semibold text-bg">
          使用本地 Antigravity
        </button>
      )}
      {step === 'provider' && localCodex && (
        <button type="button" disabled={busy} onClick={() => void startLocal(localCodex)}
          className="mt-4 rounded-card bg-accent px-3 py-2 text-sm font-semibold text-bg">
          使用本地 Codex
        </button>
      )}
      {step === 'provider' ? (
        <div className="mt-4 space-y-2">
          <label className="block text-xs text-muted">
            Provider 名
            <input
              data-testid="wizard-provider-name" disabled={saving}
              value={providerName}
              onChange={(event) => {invalidate(); setProviderName(event.target.value)}}
              className="mt-1 h-9 w-full rounded-card border border-line bg-bg px-2 text-sm text-fg"
            />
          </label>
          <label className="block text-xs text-muted">
            网关地址
            <input
              data-testid="wizard-base-url" disabled={saving}
              value={baseUrl}
              onChange={(event) => {invalidate(); setBaseUrl(event.target.value)}}
              placeholder="http://127.0.0.1:3425"
              className="mt-1 h-9 w-full rounded-card border border-line bg-bg px-2 text-sm text-fg"
            />
          </label>
          <label className="block text-xs text-muted">
            API Key
            <input
              data-testid="wizard-api-key" disabled={saving}
              type="password"
              value={apiKey}
              onChange={(event) => {invalidate(); setApiKey(event.target.value)}}
              className="mt-1 h-9 w-full rounded-card border border-line bg-bg px-2 text-sm text-fg"
            />
          </label>
          <div className="flex justify-end">
            <button
              type="button"
              data-testid="wizard-next"
              disabled={busy}
              onClick={() => void probe()}
              className="rounded-card bg-accent px-4 py-2 text-sm font-semibold text-bg disabled:opacity-40"
            >
              下一步（探测模型目录）
            </button>
          </div>
        </div>
      ) : (
        <div className="mt-4 space-y-3">
          <p className="text-xs text-muted">
            探测到 {entries.length} 个模型；默认选目录首项（可改）。
          </p>
          <label className="block text-xs text-muted">
            模型
            <select
              data-testid="wizard-model-select" disabled={saving}
              value={selectedModel}
              onChange={(event) => choose(event.target.value)}
              className="mt-1 h-9 w-full rounded-card border border-line bg-bg px-2 text-sm text-fg"
            >
              {entries.map((entry) => (
                <option key={entry.id} value={entry.id}>
                  {entry.display_name ?? entry.id}
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-center gap-2 text-sm text-fg">
            <input
              type="checkbox"
              data-testid="wizard-include-image" disabled={saving}
              checked={includeImage}
              onChange={(event) => {setOverride(event.target.checked);setIncludeImage(event.target.checked);setPending(undefined)}}
            />
            允许使用图片
          </label>
          {pending && <div role="alert">新模型的看图能力与手动设置不同。
            <button type="button" onClick={()=>choose(pending,true)}>改用目录设置</button>
            <button type="button" onClick={()=>setPending(undefined)}>取消选择</button>
          </div>}
          {!capabilities(entries.find(e=>e.id===selectedModel)).known && <p className="text-xs text-muted">目录未说明看图能力，确认模型支持后再启用。</p>}
          <p className="text-xs text-muted">
            开始后才会保存服务，并用这个模型创建 general 模板。
          </p>
          <div className="flex justify-between">
            <button
              type="button"
              data-testid="wizard-back" disabled={saving}
              onClick={() => {invalidate();setStep('provider')}}
              className="rounded-card border border-line px-3 py-2 text-sm text-muted hover:text-fg"
            >
              上一步
            </button>
            <button
              type="button"
              data-testid="wizard-start"
              disabled={busy || !!pending}
              onClick={() => void start()}
              className="rounded-card bg-accent px-4 py-2 text-sm font-semibold text-bg disabled:opacity-40"
            >
              Start
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
