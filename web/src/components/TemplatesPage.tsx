import { capabilities, ModelSearch } from './ModelSearch';
import { CodexAccount } from './CodexAccount';
import { usePhoneEditor, usePhonePages } from '../layout/phoneNavigation';
import { focusEditor, type EditorRequest } from '../workspaceEditor';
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

import { permissionSummary } from './memberChoice';
import { uploadAvatarFile } from '../avatars/upload';
import {
  defaultEffortForCatalogEntry,
  effortOptionsForCatalogEntry,
  isExternalProvider,
  templateSavePayload, audioChoices, videoChoices, crossChoices, ordinaryTools,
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
  TemplatePeerNotesDraft,
  TemplateSummary,
  TemplateToolGroup,
} from '../protocol';
import { MemoryStyleEditor } from './MemoryStyleEditor';
import { CompactionPreview, useCompactionPreview } from './CompactionPreview';
import { Avatar } from './Avatar';
import { CompositionEditor, PromptLibrary, PromptPreview } from './PromptLibrary';
import { TemplateToolLibrary } from './TemplateToolLibrary';
import { ImageModelPicker } from './ImageModelPicker';
import { VideoModelPicker, emptyVideoGenerationConfig } from './VideoModelPicker';
import { ConfigurationPageLoadStatus, useConfigurationPageLoad } from './ConfigurationPageLoad';

export interface TemplatesPageProps {
  editorRequest?: EditorRequest;
  remote?: boolean;
  client: CoreClient;
  connectionStatus?: ConnectionStatus;
  onClose: () => void;
  onChanged: () => void;
  onCreated?: (name: string) => void;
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
    videoGenerationModel: template.video_generation_model ?? null,
    originalName: template.name,
    name: template.name,
    provider: template.provider ?? '',
    model: template.model ?? '',
    thinkingEffort: template.thinking_effort ?? '',
    systemPrompt: template.system_prompt ?? '',
    peerNotes: template.peer_notes ?? '',
    tools: [...(template.tools ?? [])],
    toolOverrides: template.toolOverrides,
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
  peerNotes: '',
  tools: [],
  maxContextTokens: '',
  inputModalities: ['text'],
  compactionThresholdPercent: '',
  compactionWaitThresholdPercent: '',
};

export function TemplatesPage({
  editorRequest,
  remote,
  client,
  connectionStatus = 'open',
  onClose,
  onChanged, onCreated,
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
  const [videoPolicy,setVideoPolicy] = useState(false);
  const [templates, setTemplates] = useState<TemplateSummary[]>([]);
  const [toolGroups, setToolGroups] = useState<TemplateToolGroup[]>([]);
  const [targets, setTargets] = useState<TemplateListResult['executionTargets']>();
  const [localAntigravity, setLocalAntigravity] = useState<string>();
  const [accountRevision, refreshAccount] = useState(0);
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
  const editor = useRef<HTMLDivElement>(null);
  const [modelQuery, setModelQuery] = useState<string>();
  const [manual, setManual] = useState({window:false, input:false});
  const [conflict,setConflict] = useState<string>();
  const cliSelection = useRef<string | null>(null);
  const handledSelection = useRef<EditorRequest | null>(null);
  const pristine = useRef('');
  const [avatarDraft, setAvatarDraft] = useState<string | null | undefined>(undefined);
  const fingerprint = JSON.stringify([form, composition, avatarDraft]);
  const dirty = useRef(false);
  // 场景素材库自身的未保存草稿/进行中状态（由子组件上报），用于拒绝被外部导航卸载。
  const libraryState = useRef({ dirty: false, pending: false });
  const libraryStateChanged = useCallback((state: { dirty: boolean; pending: boolean }) => {
    libraryState.current = state;
  }, []);
  // Only the exact result computed by the CLI action is disposable. A later
  // keystroke must never become the baseline for closing a draft.
  const selectionState=JSON.stringify([form,composition,avatarDraft,modelQuery,conflict,editingStyle]);
  const formStart = useRef(false);
  // 草稿按钮的只读回填：不自动保存，只填进输入框供人工审定。
  const [peerNotesBusy, setPeerNotesBusy] = useState(false);
  const [peerNotesHint, setPeerNotesHint] = useState<string | null>(null);
  // 草稿请求绑定「当前表单实例 + 请求序号 + 备注编辑版本」：过期的成功、失败与 finally
  // 一律丢弃，不能改动新表单的内容、提示或忙碌状态。
  const peerNotesForm = useRef(0);
  const peerNotesRequest = useRef(0);
  const peerNotesEdit = useRef(0);
  /** 换了一份表单或退出编辑：作废在途草稿请求，清掉提示与忙碌态。 */
  const resetPeerNotes = () => {
    peerNotesForm.current += 1;
    peerNotesRequest.current += 1;
    peerNotesEdit.current += 1;
    setPeerNotesBusy(false);
    setPeerNotesHint(null);
  };
  const discard = () => !dirty.current || window.confirm('放弃当前模板未保存的修改？取消可继续编辑。');
  const cancel = () => {
    if (!discard()) return;
    dirty.current = false;
    formStart.current = false;
    setForm(null);
    setAvatarDraft(undefined);
    resetPeerNotes();
    if (onCreated) { if (navigation?.top === 'template-editor') navigation.back('template-editor'); onClose(); }
  };
  const leaveFromHistory = () => {
    if (!formStart.current) return;
    if (!discard()) {
      // Wait for the popstate handler to finish removing the old entry.
      queueMicrotask(() => navigation?.open({name:'template-editor', leave:leaveFromHistory}));
      return;
    }
    dirty.current = false;
    setForm(null);
    resetPeerNotes();
    if (onCreated) onClose();
  };
  usePhoneEditor('template-editor', form, next => {
    if (next) { resetPeerNotes(); setForm(next); }
    else leaveFromHistory();
  }, null);
  const [toolsEdited, setToolsEdited] = useState(false);
  const [formVersion, setFormVersion] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [deleteErrors, setDeleteErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  // 头像三态草稿：undefined = 没碰（保存时不带该字段）、null = 清除、字符串 = 设为该路径。
  const avatarFileRef = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    if (!error || !editor.current) return;
    const field = /窗口|context/i.test(error) ? 'max-context'
      : /同伴|peer\s*notes/i.test(error) ? 'peer-notes'
      : /模型|model/i.test(error) ? 'model'
      : /provider|服务/i.test(error) ? 'provider'
      : /推理|effort/i.test(error) ? 'thinking' : 'name';
    const node = editor.current.querySelector<HTMLElement>('[data-testid="template-form-' + field + '"]');
    node?.focus();
    node?.scrollIntoView?.({block:'center'});
  }, [error]);
  useEffect(() => {
    if (form && !formStart.current) {
      cliSelection.current=null;
      pristine.current = fingerprint;
      const caps = capabilities(catalogs[form.provider]?.find(e=>e.id===form.model),allowedModalities);
      setManual({window: !!form.maxContextTokens && caps.window !== form.maxContextTokens,
        input: !!form.originalName && form.inputModalities.join()!==caps.inputs.join()});
      setConflict(undefined);
      setModelQuery(undefined);
    }
    formStart.current = !!form;
    dirty.current = !!form && (fingerprint !== pristine.current || modelQuery !== undefined || editingStyle);
  }, [fingerprint, form, modelQuery, editingStyle]);
  useEffect(() => {
    const protect = (event: Event) => {
      if (dirty.current && !window.confirm('放弃当前模板未保存的修改？取消可继续编辑。')) event.preventDefault();
    };
    window.addEventListener('aliasagent:leave-template',protect);
    return () => window.removeEventListener('aliasagent:leave-template',protect);
  }, []);

  const read = useCallback(async () => {
    const [list, config] = await Promise.all([
      client.request<TemplateListResult>('template.list', { includeLocalCodex: true, includeLocalAntigravity: true }),
      client.request<ConfigGetResult>('config.get'),
    ]);
    return () => {
      setVideoPolicy(list.toolPolicyVersion === 1);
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
  function editTemplate(template: TemplateSummary) {
    setError(null);
    setAvatarDraft(undefined);
    resetPeerNotes();
    setFormVersion(version => version + 1);
    setForm(formFromTemplate(template));
    setDeriveSource(undefined);
    setToolsEdited(true);
    setComposition(template.promptComposition);
    setShowComposition(false);
  }
  useEffect(() => {
    const destination = editorRequest?.editor;
    // 纯 CLI `workspace.show { target: "promptLibrary" }`：直接打开场景素材库（无必填 id）。
    if (editorRequest && destination?.target === 'promptLibrary' && !busy && !dirty.current) {
      setForm(null);
      openLibrary();
      editorRequest.done();
      return;
    }
    if (editorRequest && destination?.target === 'commandSettings' && !remote && !busy && !dirty.current) {
      setForm(null);
      setShowLibrary(false);
      editorRequest.done();
      void load();
      return;
    }
    if (!editorRequest || destination?.target !== 'templateEditor' || !list.current) return;
    if (handledSelection.current===editorRequest) return;
    if (destination.action === 'create') {
      // 素材库有未保存内容或进行中操作：绝不关闭或卸载。
      if (showLibrary && (libraryState.current.dirty || libraryState.current.pending)) {
        editorRequest.done();
        return;
      }
      // 纯 CLI 新建模板：指定了不可用的 provider 就绝不静默回退，直接放弃打开。
      const desired = destination.provider ?? providers[0];
      if (!desired || !providers.includes(desired)) { editorRequest.done(); return; }
      // 已在非派生的新建表单且 provider 匹配（或未指定）：只聚焦，无论是否脏都不覆盖草稿。
      if (form && form.originalName === null && !deriveSource &&
          (!destination.provider || form.provider === desired)) {
        handledSelection.current = editorRequest;
        focusEditor(destination);
        editorRequest.done();
        return;
      }
      if (!dirty.current && !busy) {
        if (showLibrary) setShowLibrary(false);
        formStart.current = false;
        setError(null);
        setAvatarDraft(undefined);
        resetPeerNotes();
        setToolsEdited(false);
        setDeriveSource(undefined);
        setComposition(undefined);
        setShowComposition(false);
        setFormVersion(version => version + 1);
        setForm({ ...EMPTY_FORM, provider: desired, tools: recommendedTools(desired) });
        // 下一渲染周期在新表单上完成 focusEditor 与 done。
        return;
      }
      editorRequest.done();
      return;
    }
    if (destination.action==='close') {
      const selection=cliSelection.current;
      if (!busy && !editingStyle && form?.originalName===destination.id &&
          ((fingerprint===pristine.current && modelQuery===undefined) || selection===selectionState)) {
        dirty.current=false;formStart.current=false;
        setForm(null);setAvatarDraft(undefined);setModelQuery(undefined);setConflict(undefined);
        cliSelection.current=null;
      }
    } else if (form?.originalName === destination.id) {
      if (destination.modelId && !busy && !dirty.current && !editingStyle &&
          catalog.some(m=>m.id===destination.modelId)) {
        handledSelection.current=editorRequest;
        const result=onPickCatalogModel(destination.modelId);
        cliSelection.current=result ?? null;
      }
      focusEditor({...destination,focus:destination.modelId?'model':destination.focus});
    } else if (!dirty.current && !busy && !showLibrary) {
      const row = templates.find(item => item.name === destination.id);
      if (row) {
        formStart.current = false;
        editTemplate(row);
        return;
      }
    }
    editorRequest.done();
  }, [editorRequest, list.current, templates, form, busy, showLibrary, providers, targets, defaultTools, deriveSource]);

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
    : thinkingEfforts.filter(level => !selectedEntry?.supported_reasoning_levels ||
        selectedEntry.supported_reasoning_levels.some(e => e.effort === level));
  const autoEffort = selectedEntry?.supported_reasoning_levels && effortOptions.length
    ? '自动 · ' + effortOptions[Math.floor((effortOptions.length - 1) / 2)] : '自动';
  const probeRevision = useRef(0);

  /** Codex provider 的模型目录为空：先探测一次（loading 可见；失败退回自由文本）。 */
  const ensureExternalCatalog = useCallback(
    async (providerName: string) => {
      if (!providerName) return;
      if (isExternalProvider({ kind: providerKinds[providerName] }) !== true) return;
      if ((catalogs[providerName] ?? []).length > 0) return;
      const version = ++probeRevision.current;
      setProbingProvider(providerName);
      try {
        await client.request('provider.probe', { providerName });
        if (version === probeRevision.current) await load();
      } catch {
        // 失败不阻塞保存：界面会退回模型自由文本 + 可见提示。
      } finally {
        if (version === probeRevision.current) setProbingProvider(current => current === providerName ? null : current);
      }
    },
    [catalogs, client, load, providerKinds],
  );

  const selectedProvider = form?.provider;
  useEffect(() => {
    if (!selectedProvider || isLocal(selectedProvider)) return;
    void ensureExternalCatalog(selectedProvider);
    return () => { probeRevision.current++; };
  }, [selectedProvider]);
  useEffect(() => {
    if (connectionStatus !== 'open' || !selectedProvider || (selectedProvider !== localCodex && selectedProvider !== localAntigravity)) return;
    let active = true;
    client.request<{ entries: CatalogEntry[] }>('provider.probe', { providerName: selectedProvider })
      .then(result => {
        if (active && result.entries?.length) setCatalogs(previous => ({ ...previous, [selectedProvider]: result.entries }));
      })
      .catch(() => {}); // The CLI default and manual model ID are available offline.
    return () => { active = false; };
  }, [client, connectionStatus, selectedProvider, localCodex, localAntigravity, accountRevision]);

  const onPickCatalogModel = (modelId: string, confirmed = false) => {
    if (!form) return;
    const entry = catalog.find((item) => item.id === modelId);
    const next: TemplateFormState = { ...form, model: modelId };
    if (entry) {
      if (providerIsExternal) {
        // Codex：档位来自该模型的 supportedReasoningEfforts；缺省预选默认档。
        next.thinkingEffort = defaultEffortForCatalogEntry(entry, agy ? [] : thinkingEfforts);
      } else {
        const caps = capabilities(entry, allowedModalities);
        next.maxContextTokens = caps.window || (manual.window ? form.maxContextTokens : '');
        next.inputModalities = caps.known ? caps.inputs : manual.input ? form.inputModalities : ['text'];
      }
    } else if (!providerIsExternal && modelId !== form.model) {
      if (!manual.window) next.maxContextTokens='';
      if (!manual.input) next.inputModalities=['text'];
    }
    if (!confirmed && !providerIsExternal && ((manual.window && next.maxContextTokens !== form.maxContextTokens) ||
        (manual.input && next.inputModalities.slice().sort().join() !== form.inputModalities.slice().sort().join()))) {
      setConflict(modelId);
      setModelQuery(modelId);
      return JSON.stringify([form,composition,avatarDraft,modelId,modelId,editingStyle]);
    }
    setConflict(undefined);
    const caps=capabilities(entry, allowedModalities);
    setManual({window:manual.window && !caps.window,input:manual.input && !caps.known});
    setModelQuery(undefined);
    setForm(next);
    return JSON.stringify([next,composition,avatarDraft,undefined,undefined,editingStyle]);
  };

  const toggle = (list: string[], value: string): string[] =>
    list.includes(value) ? list.filter((item) => item !== value) : [...list, value];

  const recommendedTools = (provider: string) =>
    [...new Set(targets?.find((target) => target.provider === provider)?.recommendedTools ?? defaultTools)];

  const launched = useRef(false);
  useEffect(() => {
    if (onCreated && providers.length && !launched.current) {
      launched.current = true;
      setForm({...EMPTY_FORM,provider:providers[0],tools:recommendedTools(providers[0])});

    }
  }, [onCreated,providers]);
  const save = async () => {
    if (!form) return;
    setError(null);
    setBusy(true);
    try {
      if (!form.name.trim()) throw new Error('请输入模板名');
      if (form.thinkingEffort && selectedEntry?.supported_reasoning_levels && !effortOptions.includes(form.thinkingEffort)) {
        throw new Error('当前模型不支持已选推理档位，请重新选择。');
      }
      const payload = templateSavePayload(videoPolicy ? {...form,toolOverrides: form.toolOverrides ?? {}} : form);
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
      dirty.current = false;
      formStart.current = false;
      setForm(null);
      setAvatarDraft(undefined);
      resetPeerNotes();
      onChanged();
      if (onCreated) {
        if (navigation?.top === 'template-editor') navigation.back('template-editor');
        onCreated(form.name.trim());
      }
      else await load();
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
    if (name === 'general' || !window.confirm('删除模板「' + name + '」？删除后无法撤销。')) return;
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

  /**
   * 只读生成同伴协作备注草稿：回填输入框并标为未保存改动，绝不自动保存。
   *
   * 零样本时保留用户已填内容，只显示核心返回的中性提示。响应只对发起时
   * 的同一份表单与同一份备注草稿生效：期间换了表单（切换/取消重开/派生）
   * 或用户手改了备注，就整个丢弃（含提示与忙碌态）。
   */
  const generatePeerNotes = async () => {
    if (!form || peerNotesBusy) return;
    const templateName = form.originalName ?? form.name.trim();
    if (!templateName) {
      setPeerNotesHint('先填写模板名并保存，积累群协作记录后才能生成草稿。');
      return;
    }
    const request = ++peerNotesRequest.current;
    const formAt = peerNotesForm.current;
    const editAt = peerNotesEdit.current;
    const current = () => request === peerNotesRequest.current &&
      formAt === peerNotesForm.current && editAt === peerNotesEdit.current;
    setPeerNotesBusy(true);
    setPeerNotesHint(null);
    try {
      const result = await client.request<TemplatePeerNotesDraft>('template.peerNotes.draft', { templateName });
      if (!current()) return;
      const draft = (result.draft ?? '').trim();
      const note = (result.note ?? '').trim();
      if (draft) {
        // 回填算一次备注编辑：后续任何旧响应都不能再覆盖它。
        peerNotesEdit.current += 1;
        setForm(value => (value ? { ...value, peerNotes: draft } : value));
        setPeerNotesHint(note || '草稿已填入备注框，请审定后手动保存；不会自动保存。');
      } else {
        setPeerNotesHint(note || '暂无该模板的群协作历史记录，请先积累几轮真实协作后再生成草稿，或直接手动填写。');
      }
    } catch (draftError: unknown) {
      if (!current()) return;
      setPeerNotesHint(`生成草稿失败：${errorText(draftError)}`);
    } finally {
      if (request === peerNotesRequest.current) setPeerNotesBusy(false);
    }
  };

  if (showLibrary) return <PromptLibrary client={client} onClose={closeLibrary} onStateChange={libraryStateChanged} />;

  return (
    <section
      data-testid="templates-page"
      data-workspace-editor={form ? 'templateEditor' : undefined}
      data-workspace-id={form?.originalName ?? undefined}
      data-workspace-derive={deriveSource ? 'true' : undefined}
      data-workspace-nested={onCreated ? 'true' : undefined}
      data-model={form?.model} data-image={form?.inputModalities.includes('image')} data-confirm={!!conflict}
      data-dirty={!!form && formStart.current && (fingerprint !== pristine.current || modelQuery !== undefined || editingStyle)}
      data-pending={busy}
      className="flex h-full flex-col bg-bg text-fg"
      aria-label="Agent 模板管理"
    >
      <header className="flex items-center justify-between border-b border-line px-4 py-3">
        <div>
          <h2 className="text-xl font-semibold">{form ? form.originalName ? '编辑模板' : '新增模板' : 'Agent 模板'}</h2>
          <p data-testid="template-effective-note" className="text-xs text-muted">
            {effectiveNote}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {!form && !onCreated && <><button type="button" className="rounded-card border border-line px-3 py-1 text-sm"
            onClick={openLibrary}>场景素材库</button>
          <button
            type="button"
            data-testid="template-add"
            disabled={providers.length === 0}
            onClick={() => {
              setError(null);
              setAvatarDraft(undefined);
              resetPeerNotes();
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
          </button></>}
          <button
            type="button"
            data-testid="templates-close"
            onClick={form ? cancel : onClose}
            className="rounded-card border border-line px-3 py-1 text-sm text-muted hover:text-fg"
          >
            关闭
          </button>
        </div>
      </header>
      {!remote && !form && !onCreated && imageConfig?.command &&
        <CommandSettings client={client} value={imageConfig.command.grace_ms}
          onSave={grace_ms => setImageConfig(old => old && {...old, command: {grace_ms}})} />}

      <ConfigurationPageLoadStatus status={connectionStatus} result={list} />
      {error && (
        <p
          data-testid="templates-error"
          className="border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm text-danger"
        >
          {error}
        </p>
      )}

      {form && <>
        <div ref={editor} data-testid="template-fields" className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-3">
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <label className="text-xs text-muted">
              模板名{renameAllowed ? '（未被会话使用时可改名）' : '（创建后不可改）'}
              <input
                data-testid="template-form-name"
                data-workspace-field="name"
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
                  probeRevision.current++;
                  setProbingProvider(null);
                  setModelQuery(undefined);
                  setManual({window:false,input:false});
                  setConflict(undefined);
                  setForm({
                    ...form,
                    provider,
                    inputModalities:['text'], maxContextTokens:'',
                    model: '',
                    thinkingEffort: '',
                    tools: form.originalName === null && !toolsEdited && provider !== form.provider
                      ? recommendedTools(provider)
                      : form.tools,
                  });

                }}
                className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
              >
                {providers.map((name) => (
                  <option key={name} value={name}>
                    {targetName(name)}
                  </option>
                ))}
              </select>
              {!providers.some((name) => isExternalProvider({ kind: providerKinds[name] })) && (
                <p
                  data-testid="template-external-provider-hint"
                  className="mt-1 text-xs text-muted"
                >
                  如需使用 Codex 或 Antigravity，可先在「Provider 配置」中添加对应服务。
                </p>
              )}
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
                  data-workspace-field="model"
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
                <ModelSearch key={form.provider} value={form.model} query={modelQuery}
                  catalog={catalog} external={providerIsExternal} pick={onPickCatalogModel}
                  setQuery={value=>{setConflict(undefined);setModelQuery(value)}}
                  localDefault={isLocal(form.provider) ? '使用 '+runtime+' 默认模型' : undefined}/>
              )}
            </label>
            {modelQuery !== undefined && <div className="flex flex-wrap items-center gap-2 text-xs">
              {conflict !== undefined && <p role="alert">目录中的窗口或看图能力与手动设置不同。使用目录值会替换冲突的设置。</p>}
              <button type="button" disabled={!modelQuery.trim() && !isLocal(form.provider)} className="rounded-card bg-accent px-3 py-2 text-bg"
                onClick={() => onPickCatalogModel(modelQuery.trim(), conflict === modelQuery.trim())}>
                {conflict !== undefined ? '改用目录设置' : catalog.some(e => e.id === modelQuery.trim()) ? '使用目录模型' : '确认模型 ID'}
              </button>
              <button type="button" onClick={() => {setConflict(undefined);setModelQuery(undefined)}}>取消选择</button>
            </div>}
            {!providerIsExternal && <p className="text-xs text-muted">
              {capabilities(catalog.find(m=>m.id===form.model),allowedModalities).known
                ? form.inputModalities.includes('image') ? '已启用看图' : '未启用看图'
                : '目录未说明输入能力，请按实际能力设置'}
              {form.maxContextTokens && ' · 窗口 '+form.maxContextTokens}
            </p>}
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
                <option value="">{providerIsExternal ? '运行时默认' : autoEffort}</option>
                {form.thinkingEffort && !effortOptions.includes(form.thinkingEffort) && (
                  <option value={form.thinkingEffort}>{form.thinkingEffort} · 请核对</option>
                )}
                {effortOptions.map((effort) => (
                  <option key={effort} value={effort}>
                    {effort}
                  </option>
                ))}
              </select>
            </label>
            {!remote && form.provider === localCodex && <TemplateAccount key={formVersion}
              client={client} onChanged={() => refreshAccount(n => n + 1)} />}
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
            <label className="col-span-full text-xs text-muted">
              系统提示词
              <textarea
                data-testid="template-form-system-prompt"
                data-workspace-field="systemPrompt"
                value={form.systemPrompt}
                onChange={(event) =>
                  setForm({ ...form, systemPrompt: event.target.value })
                }
                rows={2}
                className="mt-1 w-full rounded-card border border-line bg-surface px-2 py-1 text-sm text-fg"
              />
            </label>
            <div className="col-span-full text-xs text-muted">
            <label className="block">
              同伴协作备注（仅同群其他成员可见）
              <textarea
                data-testid="template-form-peer-notes"
                value={form.peerNotes}
                onChange={(event) => {
                  peerNotesEdit.current += 1;
                  setForm({ ...form, peerNotes: event.target.value });
                }}
                rows={2}
                placeholder="可选。描述这个模板在多人群协作中的行为特点与配合建议；本成员自身看不到，只有同群其他成员可见。"
                className="mt-1 w-full rounded-card border border-line bg-surface px-2 py-1 text-sm text-fg"
              />
            </label>
            <div className="mt-1 flex flex-wrap items-center gap-2">
              <button
                type="button"
                data-testid="template-peer-notes-draft"
                disabled={busy || peerNotesBusy || !form.originalName}
                title={form.originalName ? undefined : '先保存模板并积累群协作记录后才能生成草稿'}
                onClick={() => void generatePeerNotes()}
                className="min-h-6 rounded-card border border-line px-2 py-1 text-muted hover:text-fg disabled:opacity-40"
              >
                {peerNotesBusy ? '正在生成草稿…' : '基于协作记录生成草稿'}
              </button>
              <span className="text-xs text-muted">草稿只填入本框供你修改，不会自动保存；新建与派生模板默认留空。</span>
            </div>
            {peerNotesHint && (
              <p data-testid="template-peer-notes-hint" role="status" className="mt-1 text-xs text-muted">
                {peerNotesHint}
              </p>
            )}
          </div>
          <div className="col-span-full text-xs text-muted">工具权限 · {permissionSummary(form.tools)} · {form.tools.length} 项</div>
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
            <details className="col-span-full space-y-3" open={!!error || !!(!providerIsExternal && form.model && !selectedEntry?.context_window && !form.maxContextTokens)
              || form.tools.some(name => !toolGroups.some(group => group.tools.some(tool => tool.name === name)))}>
              <summary className="cursor-pointer text-sm font-medium">高级设置 · 工具、头像、场景与运行参数</summary>
            {!providerIsExternal && (
              <label className="text-xs text-muted">
                上下文窗口（目录未提供时使用手填值）
                <input
                  data-testid="template-form-max-context"
                  data-workspace-field="maxContextTokens"
                  value={form.maxContextTokens}
                  onChange={event => { setManual({...manual,window:!!event.target.value}); setForm({ ...form, maxContextTokens: event.target.value }); }}
                  className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"
                />
              </label>
            )}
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
                        onChange={() => {
                          setManual({...manual,input:true});
                          setForm({...form, inputModalities: toggle(form.inputModalities, modality)});
                        }}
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
            {videoPolicy && (['视频理解','音频阅读','跨群协作'] as const).map(section=><fieldset key={section} className="space-y-2 text-sm">
              <legend className="font-medium">{section}</legend>
              {Object.entries(section==='视频理解'?videoChoices:section==='音频阅读'?audioChoices:crossChoices).map(([key,label]) => {
                const saved = templates.find(t=>t.name===form.originalName)?.toolStates?.[key];
                return <label key={key} className="flex flex-wrap items-center gap-2">
                  {label}
                  <select aria-label={label} className="rounded-card border border-line bg-surface p-1"
                    value={String(form.toolOverrides?.[key] ?? 'default')}
                    onChange={e=>setForm({...form,toolOverrides:{...form.toolOverrides,[key]:e.target.value==='default'?null:e.target.value==='true'}})}>
                    <option value="default">跟随默认</option><option value="true">开启</option><option value="false">关闭</option>
                  </select>
                  {saved && <span className="text-xs text-muted">上次保存时{saved.enabled?'已启用':saved.reason}</span>}
                </label>;
              })}
            </fieldset>)}
            <TemplateToolLibrary
              key={formVersion}
              groups={videoPolicy ? toolGroups.map(g=>({...g,tools:g.tools.filter(t=>!Object.hasOwn(audioChoices,t.name)&&!Object.hasOwn(videoChoices,t.name)&&!Object.hasOwn(crossChoices,t.name))})).filter(g=>g.tools.length) : toolGroups}
              selected={videoPolicy ? ordinaryTools(form.tools) : form.tools}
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
            {imageConfig?.video_generation && <VideoModelPicker
              config={imageConfig.video_generation ?? emptyVideoGenerationConfig}
              defaultTarget={imageConfig.video_generation_default}
              value={form.videoGenerationModel ?? null}
              onChange={videoGenerationModel => setForm({ ...form, videoGenerationModel })} />}
            </details>
          </div>
        </div>
        <footer className="flex shrink-0 justify-end gap-2 border-t border-line bg-bg px-4 py-2">
            <button
              type="button"
              data-testid="template-form-cancel"
              data-workspace-cancel
              onClick={cancel} disabled={busy}
              className="rounded-card border border-line px-3 py-1 text-sm text-muted hover:text-fg"
            >
              取消
            </button>
            <button
              type="button"
              data-testid="template-form-save"
              data-workspace-save
              disabled={modelQuery !== undefined || busy || editingStyle || !list.current || Boolean(!providerIsExternal && (form.compactionTemplate || form.compactionStyle) && !review.preview)}
              onClick={() => void save()}
              className="rounded-card bg-accent px-3 py-1 text-sm font-semibold text-bg disabled:opacity-40"
            >
              保存
            </button>
        </footer>
      </>}

      {!form && !onCreated && <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
        {list.current && providers.length === 0 && (
          <p
            data-testid="templates-no-providers-hint"
            className="mb-2 rounded-card border border-line bg-surface px-3 py-2 text-xs text-muted"
          >
            暂无可用服务，请先在「Provider 配置」中添加模型服务或外部执行器。
          </p>
        )}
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
                      {template.thinking_effort || (isExternalProvider({kind:providerKinds[template.provider ?? '']}) ? '运行时默认' : '自动')} · 模态{' '}
                      {(template.input_modalities ?? ['text']).join('+')}
                    </p>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <button
                    type="button"
                    data-testid="template-edit"
                    onClick={() => editTemplate(template)}
                    className="rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg"
                  >
                    编辑
                  </button>
                  <button type="button" className="rounded-card border border-line px-2 py-1 text-xs"
                    onClick={() => {
                      setError(null);
                      setAvatarDraft(undefined);
                      resetPeerNotes();
                      setToolsEdited(true);
                      setFormVersion((version) => version + 1);
                      // 派生不继承源模板的 `peer_notes`：显式置空，避免误将源评价套到新模板上。
                      setForm({ ...formFromTemplate(template), originalName: null, name: '', peerNotes: '' });
                      setDeriveSource(template.name);
                      setComposition(template.promptComposition);
                      setShowComposition(false);
                    }}>派生</button>
                  {template.name !== 'general' && <button
                    type="button"
                    data-testid="template-delete"
                    disabled={!list.current}
                    onClick={() => void remove(template.name)}
                    className="rounded-card border border-danger/40 px-2 py-1 text-xs text-danger"
                  >
                    删除
                  </button>}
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
      </div>}
    </section>
  );
}

export function CommandSettings({client, value, onSave}: {
  client: CoreClient; value: number; onSave: (ms: number) => void;
}) {
  const [custom, setCustom] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const options = [1000, 3000, 5000, 10000, 30000];
  async function save(ms: number) {
    if (pending) return;
    setPending(true);
    setError('');
    try {
      const result = await client.request<{graceMs:number}>('command.setGrace', {graceMs: ms});
      onSave(result.graceMs);
      setCustom(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : '未能保存等待时间');
    } finally { setPending(false); }
  }
  return <section data-workspace-editor="commandSettings" data-grace-ms={value} data-pending={pending}
    data-dirty={custom} className="flex flex-wrap items-center gap-3 border-b border-line px-4 py-3 text-sm"
    aria-label="全局命令设置">
    <div className="flex-1">
      <strong>命令转后台</strong>
      <p className="text-xs text-muted">所有模板通用。超过等待时间后命令继续运行，结束时通知成员。</p>
    </div>
    <select aria-label="同步等待时间" disabled={pending} value={custom ? 'custom' : value}
      className="rounded-card border border-line bg-bg px-2 py-1"
      onChange={e => e.target.value === 'custom' ? setCustom(true) : void save(Number(e.target.value))}>
      {!options.includes(value) && <option value={value}>{value} 毫秒</option>}
      {options.map(ms => <option key={ms} value={ms}>{ms / 1000} 秒{ms === 5000 ? '（默认）' : ''}</option>)}
      <option value="custom">自定义…</option>
    </select>
    {custom && <form onSubmit={e => {
      e.preventDefault();
      void save(Number(new FormData(e.currentTarget).get('ms')));
    }}>
      <label>1–600000 毫秒 <input name="ms" required min="1" max="600000" type="number" defaultValue={value}
        className="w-24 rounded-card border border-line bg-bg px-2" /></label>
      <button disabled={pending} className="ml-2 text-accent">保存</button>
      <button type="button" disabled={pending} className="ml-2" onClick={() => setCustom(false)}>取消</button>
    </form>}
    {error && <span role="alert" className="text-danger">{error}</span>}
  </section>;
}

// Keep the draft mounted. Global workspace navigation refuses dirty editors.
function TemplateAccount({ client, onChanged }: { client: CoreClient; onChanged: () => void }) {
  const [manage, setManage] = useState(false);
  return <div className="col-span-full">
    {manage && <button type="button" className="px-4 text-sm text-accent" onClick={() => setManage(false)}>返回模板</button>}
    <CodexAccount key={String(manage)} client={client} mode={manage ? 'manage' : 'inline'}
      onManage={() => setManage(true)} onChanged={onChanged} />
  </div>;
}
