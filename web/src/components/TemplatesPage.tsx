import { usePhoneEditor, usePhonePages } from '../layout/phoneNavigation';
// 模板编辑页（change `web-management-ui` 任务 3.4 / design D9）。
//
// 字段：provider / model / tools / systemPrompt / thinkingEffort（执行层合法集合，
// 由核心 `template.list` 给出）/ maxContextTokens / **input_modalities 模态勾选** /
// 压缩阈值。被引用的整理模板改名由核心核对。
//
// 生效时机（design D9 的两类）由核心 `effectiveNote` 原样显示 —— web 不复制文案。
// 保存走 `template.save`（核心复用 AgentTemplateController.validate/save，未开放
// 字段原样保留），失败原因直接显示核心给的那句（含字段名）。
import { useCallback, useEffect, useRef, useState } from 'react';

import { uploadAvatarFile } from '../avatars/upload';
import {
  defaultEffortForCatalogEntry,
  effortOptionsForCatalogEntry,
  isExternalProvider,
  templateSavePayload,
  type TemplateFormState,
} from '../manage/logic';
import { avatarSizes } from '../tokens';
import type {
  CatalogEntry,
  ConfigGetResult,
  ConnectionStatus,
  CoreClient,
  PromptComposition,
  MemoryStyle,
  TemplateListResult,
  TemplateSummary,
  TemplateToolGroup,
} from '../protocol';
import { MemoryStyleEditor } from './MemoryStyleEditor';
import { CompactionPreview, useCompactionPreview } from './CompactionPreview';
import { Avatar } from './Avatar';
import { CompositionEditor, PromptLibrary, PromptPreview } from './PromptLibrary';
import { TemplateToolLibrary } from './TemplateToolLibrary';
import { ImageModelPicker } from './ImageModelPicker';
import { ConfigurationPageLoadStatus, useConfigurationPageLoad } from './ConfigurationPageLoad';

export interface TemplatesPageProps {
  client: CoreClient;
  connectionStatus?: ConnectionStatus;
  onClose: () => void;
  onChanged: () => void;
  /**
   * 头像路径 → data URL 的**共用缓存**（change `chat-bubbles-avatars` D2：四个调用点
   * 共用 App 层那一份去重缓存，本组件不自己发 `attachment.read`）。
   */
  avatarDataUrls?: Record<string, string | null>;
  /** 请求 App 层补取若干头像路径的字节（上传完后预览要用）。 */
  onResolveAvatar?: (paths: string[]) => void;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function formFromTemplate(template: TemplateSummary): TemplateFormState {
  return {
    imageGenerationModel: template.image_generation_model ?? null,
    originalName: template.name,
    name: template.name,
    provider: template.provider ?? '',
    model: template.model ?? '',
    thinkingEffort: template.thinking_effort ?? '',
    systemPrompt: template.system_prompt ?? '',
    tools: [...(template.tools ?? [])],
    maxContextTokens:
      template.max_context_tokens === null || template.max_context_tokens === undefined
        ? ''
        : String(template.max_context_tokens),
    inputModalities: [
      ...(template.input_modalities ?? ['text']),
    ],
    compactionStyle: template.compaction_style ?? '',
    compactionTemplate: template.compaction_template ?? '',
    compactionInstructions: template.compaction_instructions ?? '',
    compactionL1Instructions: template.compaction_l1_instructions ?? '',
    compactionL2Instructions: template.compaction_l2_instructions ?? '',
    compactionThresholdPercent:
      template.compaction_threshold_percent === undefined
        ? ''
        : String(template.compaction_threshold_percent),
    compactionWaitThresholdPercent:
      template.compaction_wait_threshold_percent === undefined
        ? ''
        : String(template.compaction_wait_threshold_percent),
  };
}

const EMPTY_FORM: TemplateFormState = {
  originalName: null,
  name: '',
  provider: '',
  model: '',
  thinkingEffort: '',
  systemPrompt: '',
  tools: [],
  maxContextTokens: '',
  inputModalities: ['text'],
  compactionThresholdPercent: '',
  compactionWaitThresholdPercent: '',
};

export function TemplatesPage({
  client,
  connectionStatus = 'open',
  onClose,
  onChanged,
  avatarDataUrls,
  onResolveAvatar,
}: TemplatesPageProps) {
  const [deriveSource, setDeriveSource] = useState<string>();
  const navigation = usePhonePages();
  const [showLibrary, setShowLibrary] = useState(false);
  const openLibrary = () => {
    if (navigation?.phone) {
      navigation.open({
        name: 'prompt-library',
        enter: () => setShowLibrary(true),
        leave: () => setShowLibrary(false),
      });
    } else {
      setShowLibrary(true);
    }
  };
  const closeLibrary = () => {
    if (navigation?.top === 'prompt-library') navigation.back('prompt-library');
    else setShowLibrary(false);
  };
  const [showComposition, setShowComposition] = useState(false);
  const [composition, setComposition] = useState<PromptComposition | null>();
  const [styles, setStyles] = useState<MemoryStyle[]>([]);
  const [editingStyle, setEditingStyle] = useState(false);
  const [templates, setTemplates] = useState<TemplateSummary[]>([]);
  const [toolGroups, setToolGroups] = useState<TemplateToolGroup[]>([]);
  const [targets, setTargets] = useState<TemplateListResult['executionTargets']>();
  const [localAntigravity, setLocalAntigravity] = useState<string>();
  const [localCodex, setLocalCodex] = useState<string>();
  const [providers, setProviders] = useState<string[]>([]);
  const [imageConfig, setImageConfig] = useState<ConfigGetResult>();
  const [defaultTools, setDefaultTools] = useState<string[]>([]);
  const [thinkingEfforts, setThinkingEfforts] = useState<string[]>([]);
  const [allowedModalities, setAllowedModalities] = useState<string[]>(['text', 'image']);
  const [effectiveNote, setEffectiveNote] = useState('');
  const [catalogs, setCatalogs] = useState<Record<string, CatalogEntry[]>>({});
  const [providerKinds, setProviderKinds] = useState<Record<string, string | undefined>>({});
  const [probingProvider, setProbingProvider] = useState<string | null>(null);
  const [form, setForm] = useState<TemplateFormState | null>(null);
  const phoneEditing = usePhoneEditor('template-editor', form, setForm, null);
  const [toolsEdited, setToolsEdited] = useState(false);
  const [formVersion, setFormVersion] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [deleteErrors, setDeleteErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  // 头像三态草稿：undefined = 没碰（保存时不带该字段）、null = 清除、字符串 = 设为该路径。
  const [avatarDraft, setAvatarDraft] = useState<string | null | undefined>(undefined);
  const avatarFileRef = useRef<HTMLInputElement | null>(null);

  const read = useCallback(async () => {
    const [list, config] = await Promise.all([
      client.request<TemplateListResult>('template.list', { includeLocalCodex: true, includeLocalAntigravity: true }),
      client.request<ConfigGetResult>('config.get'),
    ]);
    return () => {
      setTemplates(list.templates);
      setStyles(list.compactionStyles ?? []);
      setImageConfig(config);
      setToolGroups(list.toolGroups ?? [{
        id: 'all',
        label: '可选工具',
        tools: list.tools.map((name) => ({ name, summary: '' })),
      }]);
      setTargets(list.executionTargets);
      setLocalCodex(list.localCodex);
      setLocalAntigravity(list.localAntigravity);
      const locals = [list.localCodex, list.localAntigravity].filter((v): v is string => !!v);
      setProviders([...new Set([...list.providers, ...locals])]);
      setDefaultTools(list.defaultTools ?? []);
      setThinkingEfforts(list.thinkingEfforts ?? []);
      if ((list.allowedModalities ?? []).length > 0) {
        setAllowedModalities(list.allowedModalities);
      }
      setEffectiveNote(list.effectiveNote ?? '');
      const catalogMap: Record<string, CatalogEntry[]> = {};
      const kindMap: Record<string, string | undefined> = {};
      for (const [name, provider] of Object.entries(config.providers)) {
        catalogMap[name] = provider.models ?? [];
        kindMap[name] = provider.kind;
      }
      setCatalogs((previous) => {
        for (const name of locals) {
          if (previous[name]) catalogMap[name] = previous[name];
        }
        return catalogMap;
      });
      if (list.localAntigravity) kindMap[list.localAntigravity] = 'antigravity';
      if (list.localCodex) kindMap[list.localCodex] = 'codex';
      setProviderKinds(kindMap);
    };
  }, [client]);
  const list = useConfigurationPageLoad(connectionStatus, read, true);
  const { load } = list;

  // 列表里各模板的头像字节交给 App 层共用缓存去取（组件不自己发 attachment.read）。
  useEffect(() => {
    const paths = templates
      .map((template) => template.avatar_path)
      .filter((path): path is string => typeof path === 'string' && path.length > 0);
    if (paths.length > 0) onResolveAvatar?.(paths);
  }, [templates, onResolveAvatar]);

  /** 某模板已保存的头像路径（列表里的 `avatar_path`）。 */
  const savedAvatarPath = (templateName: string | null | undefined): string | null => {
    if (!templateName) return null;
    const row = templates.find((template) => template.name === templateName);
    return typeof row?.avatar_path === 'string' && row.avatar_path.length > 0
      ? row.avatar_path
      : null;
  };

  /** 预览用路径：草稿优先（undefined = 没碰，看已保存值）。 */
  const previewPath =
    avatarDraft === undefined ? savedAvatarPath(form?.originalName ?? deriveSource) : avatarDraft;
  const previewDataUrl = previewPath !== null ? avatarDataUrls?.[previewPath] ?? null : null;

  /** 目录里的模型条目（当前 form 的 provider）。 */
  const catalog = form ? (catalogs[form.provider] ?? []) : [];
  const providerIsExternal = form
    ? isExternalProvider({ kind: providerKinds[form.provider] })
    : false;
  const review = useCompactionPreview(client, providerIsExternal ? null : form, styles);
  const renameAllowed = form?.originalName && form.originalName !== 'general' &&
    templates.some(t => t.compaction_template === form.originalName);
  const isLocal = (name: string) => name === localCodex || name === localAntigravity;
  const targetName = (name: string) => name === localAntigravity ? '本地 Antigravity' : name === localCodex ? '本地 Codex' : name;
  const agy = form && providerKinds[form.provider] === 'antigravity';
  const runtime = agy ? 'Antigravity' : 'Codex';
  const selectedEntry = form
    ? catalog.find((entry) => entry.id === form.model)
    : undefined;
  const effortOptions = providerIsExternal
    ? effortOptionsForCatalogEntry(selectedEntry, agy ? [] : thinkingEfforts)
    : thinkingEfforts;

  /** Codex provider 的模型目录为空：先探测一次（loading 可见；失败退回自由文本）。 */
  const ensureExternalCatalog = useCallback(
    async (providerName: string) => {
      if (!providerName) return;
      if (isExternalProvider({ kind: providerKinds[providerName] }) !== true) return;
      if ((catalogs[providerName] ?? []).length > 0) return;
      setProbingProvider(providerName);
      try {
        await client.request('provider.probe', { providerName });
        await load();
      } catch {
        // 失败不阻塞保存：界面会退回模型自由文本 + 可见提示。
      } finally {
        setProbingProvider(current => current === providerName ? null : current);
      }
    },
    [catalogs, client, load, providerKinds],
  );

  const selectedProvider = form?.provider;
  useEffect(() => {
    if (connectionStatus !== 'open' || !selectedProvider || (selectedProvider !== localCodex && selectedProvider !== localAntigravity)) return;
    let active = true;
    client.request<{ entries: CatalogEntry[] }>('provider.probe', { providerName: selectedProvider })
      .then(result => {
        if (active && result.entries?.length) setCatalogs(previous => ({ ...previous, [selectedProvider]: result.entries }));
      })
      .catch(() => {}); // The CLI default and manual model ID are available offline.
    return () => { active = false; };
  }, [client, connectionStatus, selectedProvider, localCodex, localAntigravity]);

  const onPickCatalogModel = (modelId: string) => {
    if (!form) return;
    const entry = catalog.find((item) => item.id === modelId);
    const next: TemplateFormState = { ...form, model: modelId };
    if (entry) {
      if (providerIsExternal) {
        // Codex：档位来自该模型的 supportedReasoningEfforts；缺省预选默认档。
        next.thinkingEffort = defaultEffortForCatalogEntry(entry, agy ? [] : thinkingEfforts);
      } else {
        // **动作时**回填（目录后续刷新不改已保存模板）。
        if (typeof entry.context_window === 'number' && entry.context_window > 0) {
          next.maxContextTokens = String(entry.context_window);
        }
        const input = (entry.modalities?.input ?? []).filter((value) =>
          allowedModalities.includes(value),
        );
        if (input.length > 0) next.inputModalities = input;
      }
    }
    setForm(next);
  };

  const toggle = (list: string[], value: string): string[] =>
    list.includes(value) ? list.filter((item) => item !== value) : [...list, value];

  const recommendedTools = (provider: string) =>
    [...new Set(targets?.find((target) => target.provider === provider)?.recommendedTools ?? defaultTools)];

  const save = async () => {
    if (!form) return;
    setError(null);
    setBusy(true);
    try {
      const payload = templateSavePayload(form);
      if (providerIsExternal && (form.originalName || form.compactionStyle || deriveSource)) {
        for (const field of ['compactionStyle', 'compactionTemplate', 'compactionInstructions', 'compactionL1Instructions', 'compactionL2Instructions']) {
          payload[field] = '';
        }
      } else if (form.compactionTemplate) {
        if (!review.preview) throw new Error(review.error ?? '请等待目标核对完成');
        payload.compactionRoute = review.preview.route;
      }
      if (composition !== undefined) payload.promptComposition = composition;
      // 头像三态（design D3）：没碰 ⇒ 不带（= 不改）；清除 ⇒ 空串；设置 ⇒ 该路径。
      if (avatarDraft !== undefined) payload.avatarPath = avatarDraft ?? '';
      if (deriveSource) {
        const { name, ...changes } = payload;
        await client.request('template.derive', { source: deriveSource, name, changes });
      } else {
        await client.request('template.save', payload);
      }
      setForm(null);
      setAvatarDraft(undefined);
      await load();
      onChanged();
    } catch (saveError: unknown) {
      setError(errorText(saveError));
    } finally {
      setBusy(false);
    }
  };

  /** 选图：读文件 → `attachment.upload`（核心做上限与魔数校验）→ 先存草稿，保存时才提交。 */
  const onPickAvatar = async (file: File | undefined) => {
    if (!file || !form) return;
    setError(null);
    setBusy(true);
    try {
      const uploaded = await uploadAvatarFile(client, file);
      setAvatarDraft(uploaded.path);
      onResolveAvatar?.([uploaded.path]);
    } catch (uploadError: unknown) {
      setError(`头像上传失败：${errorText(uploadError)}`);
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
      await client.request('template.delete', { templateName: name });
      await load();
      onChanged();
    } catch (deleteError: unknown) {
      setDeleteErrors((previous) => ({ ...previous, [name]: errorText(deleteError) }));
    }
  };

  if (showLibrary) return <PromptLibrary client={client} onClose={closeLibrary} />;

  return (
    <section
      data-testid="templates-page"
      className="flex h-full flex-col bg-bg text-fg"
      aria-label="Agent 模板管理"
    >
      <header className="flex items-center justify-between border-b border-line px-4 py-3">
        <div>
          <h2 className="text-xl font-semibold">Agent 模板</h2>
          <p data-testid="template-effective-note" className="text-xs text-muted">
            {effectiveNote}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button type="button" className="rounded-card border border-line px-3 py-1 text-sm"
            onClick={openLibrary}>场景素材库</button>
          <button
            type="button"
            data-testid="template-add"
            disabled={providers.length === 0}
            onClick={() => {
              setError(null);
              setAvatarDraft(undefined);
              setToolsEdited(false);
              setDeriveSource(undefined);
              setComposition(undefined);
              setShowComposition(false);
              setFormVersion((version) => version + 1);
              setForm({
                ...EMPTY_FORM,
                provider: providers[0],
                tools: recommendedTools(providers[0]),
              });
            }}
            className="rounded-card bg-accent px-3 py-1 text-sm font-semibold text-bg"
          >
            添加模板
          </button>
          <button
            type="button"
            data-testid="templates-close"
            onClick={phoneEditing ? () => setForm(null) : onClose}
            className="rounded-card border border-line px-3 py-1 text-sm text-muted hover:text-fg"
          >
            关闭
          </button>
        </div>
      </header>

      <ConfigurationPageLoadStatus status={connectionStatus} result={list} />
      {error && (
        <p
          data-testid="templates-error"
          className="border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm text-danger"
        >
          {error}
        </p>
      )}

      {form && (
        <div className="min-h-0 flex-3 overflow-y-auto border-b border-line px-4 py-3">
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <label className="text-xs text-muted">
              模板名{renameAllowed ? '（未被会话使用时可改名）' : '（创建后不可改）'}
              <input
                data-testid="template-form-name"
                readOnly={form.originalName !== null && !renameAllowed}
                data-readonly={form.originalName !== null && !renameAllowed ? 'true' : 'false'}
                value={form.name}
                onChange={(event) => setForm({ ...form, name: event.target.value })}
                className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg read-only:opacity-60"
              />
            </label>
            <label className="text-xs text-muted">
              执行方式
              <select
                data-testid="template-form-provider"
                value={form.provider}
                onChange={(event) => {
                  const provider = event.target.value;
                  setForm({
                    ...form,
                    provider,
                    model: '',
                    thinkingEffort: '',
                    tools: form.originalName === null && !toolsEdited && provider !== form.provider
                      ? recommendedTools(provider)
                      : form.tools,
                  });
                  if (!isLocal(provider)) void ensureExternalCatalog(provider);
                }}
                className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
              >
                {providers.map((name) => (
                  <option key={name} value={name}>
                    {targetName(name)}
                  </option>
                ))}
              </select>
            </label>
            <label className="text-xs text-muted">
              {isLocal(form.provider) ? `模型（留空使用 ${runtime} 默认值）` : providerIsExternal
                ? catalog.length > 0
                  ? `模型（${runtime} 目录）`
                  : '模型（目录不可用：自由文本）'
                : '模型（可从目录选，也可手输）'}
              {providerIsExternal && !isLocal(form.provider) && catalog.length > 0 ? (
                <select
                  data-testid="template-form-model"
                  value={form.model}
                  onChange={(event) => onPickCatalogModel(event.target.value)}
                  className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                >
                  <option value="">（选择模型）</option>
                  {form.model && !catalog.some(entry => entry.id === form.model) && (
                    <option value={form.model}>{form.model}</option>
                  )}
                  {catalog.map((entry) => (
                    <option key={entry.id} value={entry.id}>
                      {entry.display_name ?? entry.id}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  data-testid="template-form-model"
                  data-free-text={providerIsExternal ? 'true' : 'false'}
                  placeholder={isLocal(form.provider) ? `使用 ${runtime} 默认模型` : undefined}
                  list="template-model-options"
                  value={form.model}
                  onChange={(event) =>
                    agy ? onPickCatalogModel(event.target.value) : setForm({ ...form, model: event.target.value })
                  }
                  className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                />
              )}
              <datalist id="template-model-options">
                {catalog.map((entry) => (
                  <option key={entry.id} value={entry.id}>
                    {entry.display_name ?? entry.id}
                  </option>
                ))}
              </datalist>
            </label>
            {!providerIsExternal && (
              <label className="text-xs text-muted">
                从目录选模型（回填窗口与模态）
                <select
                  data-testid="template-form-catalog-model"
                  value=""
                  onChange={(event) => onPickCatalogModel(event.target.value)}
                  className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                >
                  <option value="">（目录 {catalog.length} 条）</option>
                  {catalog.map((entry) => (
                    <option key={entry.id} value={entry.id}>
                      {entry.display_name ?? entry.id}
                    </option>
                  ))}
                </select>
              </label>
            )}
            <label className="text-xs text-muted">
              推理强度
              <select
                data-testid="template-form-thinking"
                value={form.thinkingEffort}
                onChange={(event) =>
                  setForm({ ...form, thinkingEffort: event.target.value })
                }
                className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
              >
                <option value="">{agy ? 'CLI 默认' : '关闭'}</option>
                {form.thinkingEffort && !effortOptions.includes(form.thinkingEffort) && (
                  <option value={form.thinkingEffort}>{form.thinkingEffort}</option>
                )}
                {effortOptions.map((effort) => (
                  <option key={effort} value={effort}>
                    {effort}
                  </option>
                ))}
              </select>
            </label>
            {providerIsExternal && !isLocal(form.provider) && catalog.length === 0 && (
              <p
                data-testid="template-codex-model-fallback"
                className="col-span-full text-xs text-muted"
              >
                {probingProvider === form.provider
                  ? `正在探测 ${runtime} 模型目录…`
                  : `无法获取 ${runtime} 模型目录（探测与缓存都失败）：请手填模型名，保存仍可用。`}
              </p>
            )}
            {providerIsExternal && catalog.length > 0 && (
              <p className="col-span-full text-xs text-muted">
                {runtime} 的输入模态、上下文窗口与压缩参数由运行时管理。
              </p>
            )}
            {!providerIsExternal && (
              <label className="text-xs text-muted">
                上下文窗口覆盖（留空 = 用目录窗口）
                <input
                  data-testid="template-form-max-context"
                  value={form.maxContextTokens}
                  onChange={(event) =>
                    setForm({ ...form, maxContextTokens: event.target.value })
                  }
                  className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                />
              </label>
            )}
            <label className="col-span-full text-xs text-muted">
              系统提示词
              <textarea
                data-testid="template-form-system-prompt"
                value={form.systemPrompt}
                onChange={(event) =>
                  setForm({ ...form, systemPrompt: event.target.value })
                }
                rows={2}
                className="mt-1 w-full rounded-card border border-line bg-surface px-2 py-1 text-sm text-fg"
              />
            </label>
            <div className="col-span-full space-y-2 rounded-card border border-line p-2 text-xs">
              <button type="button" className="rounded-card border border-line px-2 py-1"
                onClick={() => setShowComposition(!showComposition)}>场景组合</button>
              {showComposition && <CompositionEditor client={client} value={composition} onChange={setComposition} />}
              <PromptPreview client={client} draft={{ promptComposition: composition, systemPrompt: form.systemPrompt, tools: form.tools }} />
            </div>
            <div className="col-span-full text-xs text-muted">
              头像（上传图优先，否则按模板名生成身份图案）
              <div className="mt-1 flex items-center gap-2">
                <div data-testid="template-avatar-preview" className="shrink-0">
                  <Avatar
                    dataUrl={previewDataUrl}
                    source={previewDataUrl !== null ? 'upload' : 'identicon'}
                    seed={form.originalName ?? form.name}
                    size={avatarSizes.member}
                    label="模板头像"
                  />
                </div>
                <button
                  type="button"
                  data-testid="template-avatar-pick"
                  disabled={busy}
                  onClick={() => avatarFileRef.current?.click()}
                  className="min-h-6 rounded-card border border-line px-2 py-1 text-muted hover:text-fg disabled:opacity-40"
                >
                  选择图片
                </button>
                <button
                  type="button"
                  data-testid="template-avatar-clear"
                  disabled={busy}
                  onClick={() => setAvatarDraft(null)}
                  className="min-h-6 rounded-card border border-line px-2 py-1 text-muted hover:text-fg disabled:opacity-40"
                >
                  清除头像
                </button>
                <input
                  ref={avatarFileRef}
                  type="file"
                  accept="image/*"
                  data-testid="template-avatar-upload"
                  className="hidden"
                  onChange={(event) => {
                    const file = event.target.files?.[0];
                    event.target.value = '';
                    void onPickAvatar(file);
                  }}
                />
              </div>
            </div>
            {!providerIsExternal && (
              <div className="text-xs text-muted">
                输入模态
                <div data-testid="template-form-modalities" className="mt-1 flex gap-3">
                  {allowedModalities.map((modality) => (
                    <label key={modality} className="flex items-center gap-1 text-sm text-fg">
                      <input
                        type="checkbox"
                        data-testid={`template-modality-${modality}`}
                        checked={form.inputModalities.includes(modality)}
                        onChange={() =>
                          setForm({
                            ...form,
                            inputModalities: toggle(form.inputModalities, modality),
                          })
                        }
                      />
                      {modality}
                    </label>
                  ))}
                </div>
              </div>
            )}
            {!providerIsExternal && (
              <div className="text-xs text-muted">
                压缩阈值 / 等待阈值（1..100，留空 = 沿用既有值）
                <div className="mt-1 flex gap-2">
                  <input
                    data-testid="template-form-compaction"
                    value={form.compactionThresholdPercent}
                    onChange={(event) =>
                      setForm({ ...form, compactionThresholdPercent: event.target.value })
                    }
                    className="h-8 w-20 rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                  <input
                    data-testid="template-form-compaction-wait"
                    value={form.compactionWaitThresholdPercent}
                    onChange={(event) =>
                      setForm({
                        ...form,
                        compactionWaitThresholdPercent: event.target.value,
                      })
                    }
                    className="h-8 w-20 rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  />
                </div>
              </div>
            )}
            {!providerIsExternal && <fieldset className="min-w-0 space-y-2 rounded-card border border-line p-3 sm:col-span-2">
              <legend className="px-1 text-sm font-semibold text-fg">上下文整理</legend>
              <MemoryStyleEditor key={formVersion} client={client} styles={styles} form={form}
                change={patch => setForm(old => old && { ...old, ...patch })}
                refresh={load} disabled={busy || !list.current} onEditing={setEditingStyle} />
              <label className="block text-xs text-muted">整理模板
                <select aria-label="整理模板" className="mt-1 block h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                  value={form.compactionTemplate ?? ''}
                  onChange={e => setForm({ ...form, compactionTemplate: e.target.value })}>
                  <option value="">沿用当前模型</option>
                  {templates.filter(t => t.name !== form.name.trim() && t.provider && !isLocal(t.provider) &&
                    !isExternalProvider({ kind: providerKinds[t.provider] })).map(t =>
                    <option key={t.name} value={t.name}>{t.name} · {t.provider} / {t.model}</option>)}
                </select>
              </label>
              <p className="text-xs text-muted">只借用模型和静态系统提示，不继承工具或其他成员的对话。留空沿用内置要求。</p>
              <CompactionPreview result={review} />
            </fieldset>}
            <TemplateToolLibrary
              key={formVersion}
              groups={toolGroups}
              selected={form.tools}
              codex={providerIsExternal}
              runtime={runtime}
              onChange={(tools) => {
                setToolsEdited(true);
                setForm({ ...form, tools });
              }}
            />
            {form.tools.includes('generate_image') && imageConfig && <ImageModelPicker
              providers={imageConfig.providers} defaultTarget={imageConfig.image_generation_default}
              value={form.imageGenerationModel ?? null}
              onChange={imageGenerationModel => setForm({ ...form, imageGenerationModel })} />}
          </div>
          <div className="mt-2 flex justify-end gap-2">
            <button
              type="button"
              data-testid="template-form-cancel"
              onClick={() => {
                setForm(null);
                setAvatarDraft(undefined);
              }}
              className="rounded-card border border-line px-3 py-1 text-sm text-muted hover:text-fg"
            >
              取消
            </button>
            <button
              type="button"
              data-testid="template-form-save"
              disabled={busy || editingStyle || !list.current || Boolean(!providerIsExternal && (form.compactionTemplate || form.compactionStyle) && !review.preview)}
              onClick={() => void save()}
              className="rounded-card bg-accent px-3 py-1 text-sm font-semibold text-bg disabled:opacity-40"
            >
              保存
            </button>
          </div>
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
        <ul className="space-y-2">
          {templates.map((template) => (
            <li
              key={template.name}
              data-testid="template-row"
              data-name={template.name}
              className="rounded-card border border-line bg-surface px-3 py-2"
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2">
                  <Avatar
                    dataUrl={
                      typeof template.avatar_path === 'string'
                        ? avatarDataUrls?.[template.avatar_path] ?? null
                        : null
                    }
                    source={
                      typeof template.avatar_path === 'string' &&
                      (avatarDataUrls?.[template.avatar_path] ?? null) !== null
                        ? 'upload'
                        : 'identicon'
                    }
                    seed={template.name}
                    size={avatarSizes.bubble}
                    label={`${template.name} 的头像`}
                  />
                  <div className="min-w-0">
                    <p className="truncate text-sm font-semibold text-fg">
                      {template.name}
                      {template.name === 'general' && (
                        <span className="ml-2 text-xs text-muted">（默认，不可删）</span>
                      )}
                    </p>
                    <p className="truncate text-xs text-muted">
                      {targetName(template.provider ?? '')} · {template.model || '默认模型'} · 推理{' '}
                      {template.thinking_effort || '关闭'} · 模态{' '}
                      {(template.input_modalities ?? ['text']).join('+')}
                    </p>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <button
                    type="button"
                    data-testid="template-edit"
                    onClick={() => {
                      setError(null);
                      setAvatarDraft(undefined);
                      setFormVersion((version) => version + 1);
                      setForm(formFromTemplate(template));
                      setDeriveSource(undefined);
                      setToolsEdited(true);
                      setComposition(template.promptComposition);
                      setShowComposition(false);
                    }}
                    className="rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg"
                  >
                    编辑
                  </button>
                  <button type="button" className="rounded-card border border-line px-2 py-1 text-xs"
                    onClick={() => {
                      setError(null);
                      setAvatarDraft(undefined);
                      setToolsEdited(true);
                      setFormVersion((version) => version + 1);
                      setForm({ ...formFromTemplate(template), originalName: null, name: '' });
                      setDeriveSource(template.name);
                      setComposition(template.promptComposition);
                      setShowComposition(false);
                    }}>派生</button>
                  <button
                    type="button"
                    data-testid="template-delete"
                    disabled={!list.current}
                    onClick={() => void remove(template.name)}
                    className="rounded-card border border-danger/40 px-2 py-1 text-xs text-danger"
                  >
                    删除
                  </button>
                </div>
              </div>
              {deleteErrors[template.name] && (
                <p data-testid="template-delete-error" className="mt-1 text-xs text-danger">
                  {deleteErrors[template.name]}
                </p>
              )}
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
