import { CodexAccount } from './CodexAccount';
import { usePhoneEditor } from '../layout/phoneNavigation';
// Provider 管理页（change `web-management-ui` 任务 3.3 / design D8）。
//
// 复用 provider-model-discovery 规范的四项守卫：
//   ① 删除被模板引用 ⇒ 拒绝并显示引用名单（核心返回的错误正文里带名单）；
//   ② 改名在同一保存动作里级联改写引用模板（payload 带 rename_from）；
//   ③ 密钥不明文：列表只显示 hasApiKey，编辑框是 password 且不回填原值，留空 = 沿用；
//   ④ 保存成功后自动探测一次。
import { useCallback, useRef, useState, useEffect } from 'react';

import {
  isExternalProvider,
  providerDeletePayload,
  providerSavePayload,
  providerSummaryText,
  type ProviderSummary,
} from '../manage/logic';
import type { ConnectionStatus, CoreClient, ConfigGetResult, ImageGenerationTarget, VideoGenerationTarget } from '../protocol';
import { ConfigurationPageLoadStatus, useConfigurationPageLoad } from './ConfigurationPageLoad';
import { ImageModelPicker, imageTargetLabel } from './ImageModelPicker';
import { VideoModelPicker, emptyVideoGenerationConfig, videoTargetLabel } from './VideoModelPicker';

interface ProviderView extends ProviderSummary {
  name: string;
  models: { id?: string; display_name?: string }[];
  discoveredAt: string | null;
}

interface ProviderDraftState {
  originalName: string | null;
  name: string;
  baseUrl: string;
  apiKey: string;
  /** `http`（缺省）/ `codex`。 */
  kind: 'http' | 'codex' | 'antigravity';
  command: string;
  startupTimeoutMs: string;
  shutdownTimeoutMs: string;
}

export interface ProvidersPageProps {
  editorRequest?: import('../workspaceEditor').EditorRequest;
  remote?: boolean;
  client: CoreClient;
  connectionStatus?: ConnectionStatus;
  onClose: () => void;
  onChanged: () => void;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function ProvidersPage({
  client, remote, editorRequest, connectionStatus = 'open', onClose, onChanged,
}: ProvidersPageProps) {
  const [providers, setProviders] = useState<ProviderView[]>([]);
  const [draft, setDraft] = useState<ProviderDraftState | null>(null);
  const phoneEditing = usePhoneEditor('provider-editor', draft, setDraft, null);
  const [error, setError] = useState<string | null>(null);
  const [notices, setNotices] = useState<Record<string, string>>({});
  const [deleteErrors, setDeleteErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [imageConfig, setImageConfig] = useState<ConfigGetResult>();
  const [imageDraft, setImageDraft] = useState<ImageGenerationTarget | null | undefined>();
  const [videoDraft, setVideoDraft] = useState<VideoGenerationTarget | null | undefined>();

  const videoSection = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const target=editorRequest?.editor;
    if(!editorRequest || target?.target!=='videoGeneration' || target.groupId || !videoSection.current) return;
    videoSection.current.open=true;
    videoSection.current.scrollIntoView?.({block:'center'});
    editorRequest.done();
  },[editorRequest,imageConfig]);
  const read = useCallback(async () => {
    const result = await client.request<ConfigGetResult>('config.get');
    const rows =
      Object.entries(result.providers).map(([name, value]) => ({
        name,
        baseUrl: value.baseUrl ?? '',
        hasApiKey: value.hasApiKey ?? false,
        kind: value.kind,
        command: value.command ?? null,
        startupTimeoutMs: value.startupTimeoutMs,
        shutdownTimeoutMs: value.shutdownTimeoutMs,
        models: value.models ?? [],
        discoveredAt: value.discoveredAt ?? null,
      }));
    return () => {
      setImageConfig(result);
      setProviders(rows);
    };
  }, [client]);
  const list = useConfigurationPageLoad(connectionStatus, read);
  const { load } = list;

  const summaryOf = (): Record<string, ProviderSummary> => {
    const summary: Record<string, ProviderSummary> = {};
    for (const provider of providers) {
      summary[provider.name] = {
        baseUrl: provider.baseUrl,
        hasApiKey: provider.hasApiKey,
        kind: provider.kind,
        command: provider.command,
        startupTimeoutMs: provider.startupTimeoutMs,
        shutdownTimeoutMs: provider.shutdownTimeoutMs,
      };
    }
    return summary;
  };

  const probes = useRef(new Map<string, symbol>());
  const probe = async (name: string) => {
    const request = Symbol(name);
    probes.current.set(name, request);
    try {
      const report = await client.request<{
        ok: boolean;
        entries: { id?: string }[];
        added: number;
        updated: number;
        removed: number;
        dropped: number;
        discoveredAt: string | null;
        error: string | null;
        errorFilePath?: string | null;
        preview?: string | null;
      }>('provider.probe', { providerName: name });
      if (probes.current.get(name) !== request) return;
      const text = report.ok
        ? `探测成功：新增 ${report.added}，更新 ${report.updated}，移除 ${report.removed}，` +
          `丢弃 ${report.dropped}；目录 ${report.entries.length} 条，` +
          `检查时间 ${report.discoveredAt ?? '(缺失)'}`
        : `探测失败：${report.error ?? '(未知原因)'}` +
          (report.errorFilePath ? `（完整响应见 ${report.errorFilePath}）` : '');
      setNotices((previous) => ({ ...previous, [name]: text }));
      await load();
      onChanged();
    } catch (probeError: unknown) {
      if (probes.current.get(name) !== request) return;
      setNotices((previous) => ({ ...previous, [name]: `探测失败：${errorText(probeError)}` }));
    }
  };

  const save = async () => {
    if (!draft) return;
    setError(null);
    setBusy(true);
    try {
      const table = providerSavePayload({
        existing: summaryOf(),
        draft: {
          originalName: draft.originalName,
          name: draft.name,
          baseUrl: draft.baseUrl,
          apiKey: draft.apiKey,
          kind: draft.kind,
          command: draft.command,
          startupTimeoutMs: draft.startupTimeoutMs,
          shutdownTimeoutMs: draft.shutdownTimeoutMs,
        },
      });
      await client.request('config.save', { providers: table });
      if (draft.originalName) probes.current.delete(draft.originalName);
      probes.current.delete(draft.name.trim());
      setDraft(null);
      await load();
      onChanged();
      // ④ 保存成功后自动探测一次（新增 / 改名 / 改地址 / 改密钥都算一次保存动作）。
      await probe(draft.name.trim());
    } catch (saveError: unknown) {
      setError(errorText(saveError));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (name: string) => {
    setError(null);
    setDeleteErrors((previous) => {
      const next = { ...previous };
      delete next[name];
      return next;
    });
    try {
      await client.request('config.save', {
        providers: providerDeletePayload(summaryOf(), name),
      });
      probes.current.delete(name);
      await load();
      onChanged();
    } catch (deleteError: unknown) {
      setDeleteErrors((previous) => ({ ...previous, [name]: errorText(deleteError) }));
    }
  };

  return (
    <section
      data-testid="providers-page"
      className="flex h-full flex-col bg-bg text-fg"
      aria-label="Provider 管理"
    >
      <header className="flex items-center justify-between border-b border-line px-4 py-3">
        <div>
          <h2 data-provider-editing={!!draft || busy || imageDraft!==undefined} className="text-xl font-semibold">模型服务</h2>
          <p className="text-xs text-muted">
            编辑时留空即可保留原密钥。保存后会检查服务。目录只反映上次获取的结果。
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            data-testid="provider-add"
            disabled={!list.loaded}
            onClick={() => {
              setError(null);
              setDraft({
                originalName: null,
                name: '',
                baseUrl: '',
                apiKey: '',
                kind: 'http',
                command: '',
                startupTimeoutMs: '',
                shutdownTimeoutMs: '',
              });
            }}
            className="rounded-card bg-accent px-3 py-1 text-sm font-semibold text-bg"
          >
            添加服务
          </button>
          <button
            type="button"
            data-testid="providers-close"
            onClick={phoneEditing ? () => setDraft(null) : onClose}
            className="rounded-card border border-line px-3 py-1 text-sm text-muted hover:text-fg"
          >
            关闭
          </button>
        </div>
      </header>
      {!remote && connectionStatus==='open' && <div className="contents" data-workspace-editor="codexAccount"><CodexAccount client={client} mode="manage" /></div>}

      <ConfigurationPageLoadStatus status={connectionStatus} result={list} />
      {error && (
        <p
          data-testid="providers-error"
          className="border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm text-danger"
        >
          {error}
        </p>
      )}

      {imageConfig && <details className="border-b border-line px-4 py-2">
        <summary className="cursor-pointer text-sm">视频画面分析</summary>
        <label className="mt-2 flex flex-wrap items-center gap-2 text-xs">
          为不能看图的成员授权视觉模型接收所选画面、时间与问题
          <select className="rounded-card border border-line bg-surface p-2" disabled={busy}
            value={imageConfig.video_analysis_default ? JSON.stringify([imageConfig.video_analysis_default.provider_id,imageConfig.video_analysis_default.model]) : ''}
            onChange={async e=>{
              const [provider_id,model]=e.target.value?JSON.parse(e.target.value):[];
              setBusy(true);
              try {await client.request('videoAnalysis.setDefault',{target:model?{provider_id,model}:null});await load();onChanged();}
              catch(error){setError(errorText(error))}finally{setBusy(false)}
            }}>
            <option value="">不委托</option>
            {Object.entries(imageConfig.providers).flatMap(([name,p])=>p.provider_id&&!p.kind?p.models?.filter(m=>m.id&&m.kind!=='video'&&(m.context_window??0)>0&&m.modalities?.input?.includes('image')).map(m=>
              <option key={p.provider_id+m.id!} value={JSON.stringify([p.provider_id,m.id])}>{name} · {m.display_name||m.id}</option>)??[]:[])}
          </select>
        </label>
        <p className="my-2 text-xs text-muted">选择即授权发送选定画面、时间与问题，可能产生费用。不会发送其他群聊内容。</p>
      </details>}
      {imageConfig && <details className="border-b border-line px-4 py-2">
        <summary className="cursor-pointer text-sm">全局工具设置 · 图片生成</summary>
        <div className="mt-2 max-w-xl space-y-2">
          <ImageModelPicker global providers={imageConfig.providers}
            value={imageDraft === undefined ? imageConfig.image_generation_default ?? null : imageDraft}
            onChange={setImageDraft} />
          <div className="flex items-center gap-2">
            <button type="button" className="rounded-card border border-line px-3 py-1 text-sm"
              disabled={busy || !list.current || imageDraft === undefined || (imageDraft !== null && !imageDraft.model.trim())}
              onClick={async () => {
                setBusy(true);
                setError(null);
                try {
                  await client.request('imageGeneration.setDefault', { target: imageDraft });
                  await load();
                  setImageDraft(undefined);
                  onChanged();
                } catch (e) { setError(errorText(e)); } finally { setBusy(false); }
              }}>保存默认模型</button>
            <span className="text-xs text-muted">当前：{imageTargetLabel(imageConfig.image_generation_default ?? null, imageConfig.providers)}</span>
          </div>
        </div>
      </details>}
      {imageConfig && <details ref={videoSection} data-workspace-editor="videoGeneration" data-video-group="global"
        data-video-target={imageConfig.video_generation_default ? 'set' : 'unset'}
        data-video-source={imageConfig.video_generation_default?.source ?? 'unset'}
        data-video-available={imageConfig.video_generation?.default?.available ? 'true' : 'false'}
        data-video-reason={imageConfig.video_generation?.default?.reason ?? ''}
        className="border-b border-line px-4 py-2">
        <summary className="cursor-pointer text-sm">全局工具设置 · 视频生成</summary>
        <div className="mt-2 max-w-xl space-y-2">
          {providers.filter(p=>!isExternalProvider(p) && p.hasApiKey).map(p=>
            <button key={p.name} type="button" className="mr-2 text-xs text-accent" disabled={busy}
              onClick={async()=>{
                setBusy(true);setError(null);
                try {
                  await client.request('provider.probe',{providerName:p.name,video:true});
                  await load();onChanged();
                } catch(e){setError(errorText(e))} finally{setBusy(false)}
              }}>检查 {p.name} 的视频模型</button>)}
          <VideoModelPicker global config={imageConfig.video_generation ?? emptyVideoGenerationConfig}
            value={videoDraft === undefined ? imageConfig.video_generation_default ?? null : videoDraft}
            onChange={setVideoDraft} />
          <div className="flex items-center gap-2">
            <button type="button" className="rounded-card border border-line px-3 py-1 text-sm"
              disabled={busy || !list.current || videoDraft === undefined}
              onClick={async () => {
                setBusy(true);
                setError(null);
                try {
                  await client.request('videoGeneration.setDefault', { target: videoDraft });
                  await load();
                  setVideoDraft(undefined);
                  onChanged();
                } catch (e) { setError(errorText(e)); } finally { setBusy(false); }
              }}>保存视频生成目标</button>
            <span className="text-xs text-muted">当前：{videoTargetLabel(imageConfig.video_generation_default ?? null, imageConfig.video_generation?.candidates ?? [],imageConfig.video_generation?.manual)}</span>
          </div>
        </div>
      </details>}

      {draft && (
        <div className="border-b border-line px-4 py-3">
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <label className="text-xs text-muted">
              Provider 名
              <input
                data-testid="provider-form-name"
                value={draft.name}
                onChange={(event) => setDraft({ ...draft, name: event.target.value })}
                className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
              />
            </label>
            <label className="text-xs text-muted">
              类型
              <select
                data-testid="provider-form-kind"
                value={draft.kind}
                onChange={(event) =>
                  setDraft({ ...draft, kind: event.target.value as 'http' | 'codex' | 'antigravity' })
                }
                className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
              >
                <option value="http">HTTP（网关 + 密钥）</option>
                <option value="antigravity">Antigravity（agy CLI）</option>
                <option value="codex">Codex（外部 harness）</option>
              </select>
            </label>
            {draft.kind === 'http' ? (
              <>
                <label className="text-xs text-muted">
                  网关地址
                  <input
                    data-testid="provider-form-base-url"
                    value={draft.baseUrl}
                    onChange={(event) =>
                      setDraft({ ...draft, baseUrl: event.target.value })
                    }
                    placeholder="http://127.0.0.1:3425"
                    className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                </label>
                <details className="col-span-full" key={draft.originalName ?? 'new'} open={!draft.originalName}>
                  <summary className="cursor-pointer text-xs">{draft.originalName ? '更换密钥' : '设置密钥'}</summary>
                <label className="col-span-full text-xs text-muted">
                  API Key（留空 = 沿用原密钥；新增必须填）
                  <input
                    data-testid="provider-form-api-key"
                    type="password"
                    value={draft.apiKey}
                    onChange={(event) =>
                      setDraft({ ...draft, apiKey: event.target.value })
                    }
                    placeholder={draft.originalName ? '(留空沿用原密钥)' : ''}
                    className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                </label></details>
              </>
            ) : (
              <details className="col-span-full space-y-2" key={draft.originalName ?? draft.kind} open={!!error || !!(draft.originalName && notices[draft.originalName]?.startsWith('探测失败'))}>
                <summary className="cursor-pointer text-xs">自动查找本地程序 · 设置路径和超时</summary>
                <label className="col-span-full text-xs text-muted">
                  {draft.kind === 'antigravity' ? 'agy 命令（留空查找 PATH 和本地安装目录，需先登录 CLI）' : '命令（留空自动发现 Codex）'}
                  <input
                    data-testid="provider-form-command"
                    value={draft.command}
                    onChange={(event) =>
                      setDraft({ ...draft, command: event.target.value })
                    }
                    placeholder={draft.kind === 'antigravity' ? 'agy.exe 的绝对路径' : 'codex.exe 的绝对路径'}
                    className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                </label>
                <label className="text-xs text-muted">
                  启动超时（毫秒，留空 = 60000）
                  <input
                    data-testid="provider-form-startup-timeout"
                    value={draft.startupTimeoutMs}
                    onChange={(event) =>
                      setDraft({ ...draft, startupTimeoutMs: event.target.value })
                    }
                    className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                </label>
                <label className="text-xs text-muted">
                  关闭超时（毫秒，留空 = 5000）
                  <input
                    data-testid="provider-form-shutdown-timeout"
                    value={draft.shutdownTimeoutMs}
                    onChange={(event) =>
                      setDraft({ ...draft, shutdownTimeoutMs: event.target.value })
                    }
                    className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                </label>
              </details>
            )}
          </div>
          <div className="mt-2 flex justify-end gap-2">
            <button
              type="button"
              data-testid="provider-form-cancel"
              onClick={() => setDraft(null)}
              className="rounded-card border border-line px-3 py-1 text-sm text-muted hover:text-fg"
            >
              取消
            </button>
            <button
              type="button"
              data-testid="provider-form-save"
              disabled={busy || !list.current}
              onClick={() => void save()}
              className="rounded-card bg-accent px-3 py-1 text-sm font-semibold text-bg disabled:opacity-40"
            >
              保存
            </button>
          </div>
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
        {providers.length === 0 ? (
          list.current && <p className="text-sm text-muted">还没有任何 Provider：点「添加服务」开始。</p>
        ) : (
          <ul className="space-y-2">
            {providers.map((provider) => (
              <li
                key={provider.name}
                data-testid="provider-row"
                data-name={provider.name}
                className="rounded-card border border-line bg-surface px-3 py-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <button type="button" className="block min-h-9 max-w-full truncate text-left text-sm font-semibold text-fg hover:text-accent"
                      data-testid="provider-edit"
                      onClick={() => {
                        setError(null);
                        setDraft({
                          originalName: provider.name,
                          name: provider.name,
                          baseUrl: provider.baseUrl,
                          apiKey: '',
                          kind: provider.kind === 'antigravity' ? 'antigravity' : isExternalProvider(provider) ? 'codex' : 'http',
                          command: provider.command ?? '',
                          startupTimeoutMs: String(provider.startupTimeoutMs ?? ''),
                          shutdownTimeoutMs: String(provider.shutdownTimeoutMs ?? ''),
                        });
                      }}
                    >{provider.name}</button>
                    <p className="text-xs text-muted [overflow-wrap:anywhere]">
                      {provider.discoveredAt ? '上次获取于 '+provider.discoveredAt : provider.models.length ? '已有缓存，检查时间未知' : '尚未检查'}
                      {' · '+provider.models.filter(m=>m.id?.trim()).length+' 个目录模型'}
                    </p>
                    <details className="text-xs text-muted [overflow-wrap:anywhere]">
                      <summary className="cursor-pointer py-1">连接详情</summary>
                      {providerSummaryText(provider)}
                    </details>
                    {!isExternalProvider(provider) && <p className="text-xs text-muted">
                      生图目录 · {imageConfig?.providers[provider.name]?.image_discovery_status === 'ready'
                        ? (imageConfig.providers[provider.name].image_models?.length ?? 0) + ' 个模型'
                        : imageConfig?.providers[provider.name]?.image_discovery_status === 'error' ? '探测失败' : '未能确认'}
                      {imageConfig?.providers[provider.name]?.image_discovered_at &&
                        ' · 最近成功 ' + imageConfig.providers[provider.name].image_discovered_at}
                    </p>}
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    {notices[provider.name]?.startsWith('探测失败') && <button type="button" className="text-xs text-accent"
                      disabled={!list.current} onClick={() => void probe(provider.name)}>重试探测</button>}
                    <details>
                      <summary className="cursor-pointer p-2 text-sm">更多</summary>
                      <div className="flex gap-1">
                    <button
                      type="button"
                      data-testid="provider-probe"
                      disabled={!list.current}
                      onClick={() => void probe(provider.name)}
                      className="rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg"
                    >
                      探测
                    </button>
                    <button
                      type="button"
                      data-testid="provider-delete"
                      disabled={!list.current}
                      onClick={() => { if (window.confirm('确认删除服务「' + provider.name + '」？')) void remove(provider.name); }}
                      className="rounded-card border border-danger/40 px-2 py-1 text-xs text-danger"
                    >
                      删除
                    </button></div></details>
                  </div>
                </div>
                {notices[provider.name] && (
                  <p
                    data-testid="provider-report"
                    className="mt-1 rounded-card bg-surface-2 px-2 py-1 text-xs text-muted"
                  >
                    {notices[provider.name]}
                  </p>
                )}
                {deleteErrors[provider.name] && (
                  <p
                    data-testid="provider-delete-error"
                    className="mt-1 text-xs text-danger"
                  >
                    {deleteErrors[provider.name]}
                  </p>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
