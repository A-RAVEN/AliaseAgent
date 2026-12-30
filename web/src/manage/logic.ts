// 管理屏纯逻辑（change `web-management-ui`）：不碰 DOM，vitest 直接覆盖。
//
// 分层理由见 design D14：布局/交互走 puppeteer（真实布局引擎），凡是"能纯函数判定"
// 的规则（错误解析、表单校验、目录首项选择、红线钳制）都放这里，让它们能被便宜的
// 单测锁住。

/** 一次模板切换失败的可显示信息（阶段 + 候选名 + 原因，design D4）。 */
export interface AgentSwitchFailure {
  /** 阶段机器名（preflight / retire / persist / create / busy / deleting）。 */
  stage: string;
  /** 阶段中文名（核心给的 label，如「会话正在删除」）。 */
  stageLabel: string;
  /** 候选模板名。 */
  candidate: string;
  /** 失败原因正文。 */
  detail: string;
  /** 原始错误消息（无法解析时原文保留在这里，不丢内容）。 */
  raw: string;
}

/**
 * 解析核心的模板切换失败消息。
 *
 * 核心格式（`session.switchTemplate` handler）：
 *   `模板切换失败（阶段：<机器名> / <中文名>，候选 "<名字>"）：<原因>`
 *
 * 解析不了时**不假装成功**：返回 stage='unknown' + 原文作 detail。
 */
export function parseAgentSwitchError(message: string): AgentSwitchFailure {
  const raw = typeof message === 'string' ? message : String(message ?? '');
  const match = /阶段：([A-Za-z]+)\s*\/\s*([^，,]+)[，,]\s*候选\s*"([^"]*)"）[：:]([\s\S]*)$/.exec(raw);
  if (!match) {
    return { stage: 'unknown', stageLabel: '', candidate: '', detail: raw, raw };
  }
  const [, stage, stageLabel, candidate, detail] = match;
  const trimmedDetail = detail.trim();
  return {
    stage,
    stageLabel: stageLabel.trim(),
    candidate,
    detail: trimmedDetail.length > 0 ? trimmedDetail : raw,
    raw,
  };
}

/** 把一次切换失败格式化成界面那一句（必须含阶段与候选名）。 */
export function formatSwitchFailure(failure: AgentSwitchFailure): string {
  const stage = failure.stageLabel || failure.stage;
  const candidate = failure.candidate || '(未知候选)';
  return `切换失败（阶段：${stage}，候选 "${candidate}"）：${failure.detail}`;
}

// ---------------------------------------------------------------------------
// provider 页（change `web-management-ui` 3.3 / design D8）
// ---------------------------------------------------------------------------

export interface ProviderSummary {
  baseUrl: string;
  hasApiKey: boolean;
  /** 缺席/空 = HTTP provider；`codex` = 外部 Codex harness（change 任务 9.1）。 */
  kind?: string;
  command?: string | null;
  startupTimeoutMs?: number;
  shutdownTimeoutMs?: number;
}

export interface ProviderDraft {
  /** null = 新增；非空 = 编辑（与 name 不同时即改名）。 */
  originalName: string | null;
  name: string;
  baseUrl: string;
  /** 空串 = 沿用原密钥（不提交 api_key 字段）。 */
  apiKey: string;
  /** `http`（缺省）/ `codex`。 */
  kind?: 'http' | 'codex' | 'antigravity';
  /** Codex provider 的可选命令；空串 = 自动发现链。 */
  command?: string;
  /** Codex provider 的超时（界面是文本框；空串 = 用核心缺省）。 */
  startupTimeoutMs?: string;
  shutdownTimeoutMs?: string;
}

/** 该 provider 是不是外部 Codex harness。 */
export function isCodexProvider(provider: { kind?: string | null } | null | undefined): boolean {
  return provider?.kind === 'codex';
}

export function isExternalProvider(provider: { kind?: string | null } | null | undefined): boolean {
  return isCodexProvider(provider) || provider?.kind === 'antigravity';
}

/** 一条 provider 的列表摘要（Codex 不显示网关/密钥，改显示命令与超时）。 */
export function providerSummaryText(provider: {
  baseUrl?: string;
  hasApiKey?: boolean;
  kind?: string | null;
  command?: string | null;
  startupTimeoutMs?: number;
  shutdownTimeoutMs?: number;
  models?: unknown[];
  discoveredAt?: string | null;
}): string {
  const models = provider.models?.length ?? 0;
  const suffix =
    `${models} 条` +
    (provider.discoveredAt ? ` · 探测于 ${provider.discoveredAt}` : '');
  if (isExternalProvider(provider)) {
    return (
      `${provider.kind === 'antigravity' ? 'Antigravity' : 'Codex'} · 命令 ${provider.command?.trim() || '自动发现'} · ` +
      `启动超时 ${provider.startupTimeoutMs ?? 60000}ms · ` +
      `关闭超时 ${provider.shutdownTimeoutMs ?? 5000}ms · 目录 ${suffix}`
    );
  }
  return (
    `${provider.baseUrl ?? ''} · 密钥 ${
      provider.hasApiKey ? '已配置（不回显）' : '未配置'
    } · 目录 ${suffix}`
  );
}

/** `config.save` 的 providers 表（整份提交，缺省 = 删除）。 */
export type ProviderSaveTable = Record<
  string,
  {
    base_url?: string;
    api_key?: string;
    rename_from?: string;
    kind?: string;
    command?: string;
    startup_timeout_ms?: number;
    shutdown_timeout_ms?: number;
  }
>;

function externalDraftEntry(
  draft: ProviderDraft,
): { kind: string; command?: string; startup_timeout_ms?: number; shutdown_timeout_ms?: number } {
  const entry: {
    kind: string;
    command?: string;
    startup_timeout_ms?: number;
    shutdown_timeout_ms?: number;
  } = { kind: draft.kind ?? 'http' };
  const command = (draft.command ?? '').trim();
  if (command.length > 0) entry.command = command;
  const startup = (draft.startupTimeoutMs ?? '').trim();
  if (startup.length > 0) {
    const value = Number(startup);
    if (!Number.isInteger(value) || value <= 0) {
      throw new Error(`启动超时必须是正整数毫秒（当前「${startup}」）`);
    }
    entry.startup_timeout_ms = value;
  }
  const shutdown = (draft.shutdownTimeoutMs ?? '').trim();
  if (shutdown.length > 0) {
    const value = Number(shutdown);
    if (!Number.isInteger(value) || value <= 0) {
      throw new Error(`关闭超时必须是正整数毫秒（当前「${shutdown}」）`);
    }
    entry.shutdown_timeout_ms = value;
  }
  return entry;
}

/**
 * 一次 provider 保存的整表 payload。
 *
 * 语义（与核心 `config.save` 对齐）：整表 = 期望的完整 provider 表；密钥留空 ⇒ 不带
 * `api_key`（核心沿用原密钥）；改名 ⇒ 旧键不提交、新键带 `rename_from`（核心在同一
 * 保存动作里级联改写引用模板）。Codex provider 不写 `base_url` / `api_key`，写
 * `kind` / `command` / 两个超时。
 */
export function providerSavePayload(options: {
  existing: Record<string, ProviderSummary>;
  draft: ProviderDraft;
}): ProviderSaveTable {
  const { existing, draft } = options;
  const name = draft.name.trim();
  const renaming =
    draft.originalName !== null && draft.originalName.trim().length > 0 && draft.originalName !== name;
  const table: ProviderSaveTable = {};
  for (const [existingName, summary] of Object.entries(existing)) {
    if (existingName === name) continue;
    if (renaming && existingName === draft.originalName) continue;
    if (isExternalProvider(summary)) {
      table[existingName] = {
        kind: summary.kind ?? undefined,
        ...(summary.command ? { command: summary.command } : {}),
        ...(summary.startupTimeoutMs
          ? { startup_timeout_ms: summary.startupTimeoutMs }
          : {}),
        ...(summary.shutdownTimeoutMs
          ? { shutdown_timeout_ms: summary.shutdownTimeoutMs }
          : {}),
      };
    } else {
      table[existingName] = { base_url: summary.baseUrl };
    }
  }
  const entry: ProviderSaveTable[string] =
    isExternalProvider(draft)
      ? externalDraftEntry(draft)
      : { base_url: draft.baseUrl.trim() };
  const typedKey = draft.apiKey.trim();
  if (!isExternalProvider(draft) && typedKey.length > 0) entry.api_key = typedKey;
  if (renaming) entry.rename_from = draft.originalName as string;
  table[name] = entry;
  return table;
}

/** 删除一个 provider 的整表 payload（其余 provider 原样保留）。 */
export function providerDeletePayload(
  existing: Record<string, ProviderSummary>,
  name: string,
): ProviderSaveTable {
  const table: ProviderSaveTable = {};
  for (const [existingName, summary] of Object.entries(existing)) {
    if (existingName === name) continue;
    if (isExternalProvider(summary)) {
      table[existingName] = {
        kind: summary.kind ?? undefined,
        ...(summary.command ? { command: summary.command } : {}),
        ...(summary.startupTimeoutMs
          ? { startup_timeout_ms: summary.startupTimeoutMs }
          : {}),
        ...(summary.shutdownTimeoutMs
          ? { shutdown_timeout_ms: summary.shutdownTimeoutMs }
          : {}),
      };
    } else {
      table[existingName] = { base_url: summary.baseUrl };
    }
  }
  return table;
}

// ---------------------------------------------------------------------------
// 模板页（change `web-management-ui` 3.4 / design D9）
// ---------------------------------------------------------------------------

export function memoryStylePayload(form: TemplateFormState) {
  if (form.compactionStyle) return { compactionStyle: form.compactionStyle };
  const data: Record<string, string> = {};
  if (form.compactionStyle !== undefined) data.compactionStyle = '';
  for (const key of ['compactionInstructions', 'compactionL1Instructions', 'compactionL2Instructions'] as const) {
    if (form[key] !== undefined) data[key] = form[key].trim();
  }
  return data;
}

export const crossChoices = { group_create_child:'建子群', group_external_send:'跨群发言与委托', group_external_read:'读取外群消息', group_external_decide:'处理委托' };
export const audioChoices = {"audio_edit": "剪辑混音", "audio_preview": "查看混音", "audio_export": "另存混音","music_notes": "旋律与和声", "music_parts": "声部与乐器", "music_midi": "导出 MIDI 草稿","music_overview": "音乐概览", "read_music_section": "精读乐句", "compare_music": "比较音乐",audio_overview:'音频概览',read_audio_section:'音频精读',read_audio:'原生音频回听'};
export const videoChoices = { video_overview:'视频概览', read_video_frames:'连续帧精读', read_video:'原生视频回看' };
export function ordinaryTools(names:string[]) { return names.filter(n => !Object.hasOwn(audioChoices,n) && !Object.hasOwn(videoChoices,n) && !Object.hasOwn(crossChoices,n)); }
export interface TemplateFormState {
  toolOverrides?: Record<string, boolean|null>;
  imageGenerationModel?: import('../protocol').ImageGenerationTarget | null;
  videoGenerationModel?: import('../protocol').VideoGenerationTarget | null;
  originalName: string | null;
  name: string;
  provider: string;
  model: string;
  thinkingEffort: string;
  systemPrompt: string;
  /** 同伴协作备注（仅同群其他成员可见）；新建与派生默认空串。 */
  peerNotes: string;
  tools: string[];
  maxContextTokens: string;
  inputModalities: string[];
  compactionStyle?: string;
  compactionTemplate?: string;
  compactionInstructions?: string;
  compactionL1Instructions?: string;
  compactionL2Instructions?: string;
  compactionThresholdPercent: string;
  compactionWaitThresholdPercent: string;
}

/** 解析一个百分比输入框：空串 = 不提交；非 1..100 整数 = 抛错（不当成"没填"）。 */
function parsePercentField(raw: string, label: string): number | undefined {
  const text = raw.trim();
  if (text.length === 0) return undefined;
  const value = Number(text);
  if (!Number.isInteger(value) || value < 1 || value > 100) {
    throw new Error(`${label}必须是 1 到 100 的整数（当前「${text}」）`);
  }
  return value;
}

/**
 * 模板页 → `template.save` 参数。
 *
 * 为什么在这里挡 NaN：`JSON.stringify(NaN)` 会变成 `null`，核心看到 null 会当成"没
 * 填"，于是用户输错一个阈值就被静默忽略 —— 那正是"静默降级"。
 */
export function templateSavePayload(form: TemplateFormState): Record<string, unknown> {  const payload: Record<string, unknown> = {
    name: form.name.trim(),
    provider: form.provider,
    model: form.model.trim(),
    thinkingEffort: form.thinkingEffort,
    systemPrompt: form.systemPrompt,
    // 四态：空串 = 清除 `peer_notes`，非空 = 写入（trim 后由核心校验 1000 字符与控制字符）。
    peerNotes: form.peerNotes.trim(),
    tools: [...new Set(form.toolOverrides ? ordinaryTools(form.tools) : form.tools)],
    ...(form.toolOverrides && {toolOverrides: form.toolOverrides}),
    maxContextTokens: form.maxContextTokens.trim(),
    inputModalities: form.inputModalities,
  };
  if (form.originalName !== null) payload.originalName = form.originalName;
  if (form.imageGenerationModel !== undefined) payload.imageGenerationModel = form.imageGenerationModel;
  if (form.videoGenerationModel !== undefined) payload.videoGenerationModel = form.videoGenerationModel;
  if (form.compactionTemplate !== undefined) payload.compactionTemplate = form.compactionTemplate.trim();
  Object.assign(payload, memoryStylePayload(form));
  const threshold = parsePercentField(form.compactionThresholdPercent, '压缩阈值');
  if (threshold !== undefined) payload.compactionThresholdPercent = threshold;
  const wait = parsePercentField(form.compactionWaitThresholdPercent, '等待阈值');
  if (wait !== undefined) payload.compactionWaitThresholdPercent = wait;
  return payload;
}

// ---------------------------------------------------------------------------
// 模板编辑器：provider 驱动的模型与档位（change 任务 9.2）
// ---------------------------------------------------------------------------

/** Codex provider 下这些控件隐藏（字段本产品不消费）；`tools` 与内置同语义，保留。 */
export const CODEX_HIDDEN_TEMPLATE_FIELDS = [
  'inputModalities',
  'maxContextTokens',
  'compactionThresholdPercent',
  'compactionWaitThresholdPercent',
] as const;

/** 某目录模型的档位选项（去重、保序）；缺失时回退到本产品既有档位集合。 */
export function effortOptionsForCatalogEntry(
  entry: { supported_reasoning_levels?: { effort?: string }[] } | undefined,
  fallback: string[],
): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const level of entry?.supported_reasoning_levels ?? []) {
    const effort = level?.effort;
    if (typeof effort === 'string' && effort.length > 0 && !seen.has(effort)) {
      seen.add(effort);
      out.push(effort);
    }
  }
  return out.length > 0 ? out : [...fallback];
}

/** 某目录模型的默认档位；目录没给就用档位列表第一项；都没有 = 空串（关闭）。 */
export function defaultEffortForCatalogEntry(
  entry: { default_reasoning_effort?: string; supported_reasoning_levels?: { effort?: string }[] } | undefined,
  fallback: string[],
): string {
  const preferred = entry?.default_reasoning_effort;
  if (typeof preferred === 'string' && preferred.length > 0) return preferred;
  return effortOptionsForCatalogEntry(entry, fallback)[0] ?? '';
}

// ---------------------------------------------------------------------------
// 首启向导（change `web-management-ui` 3.5 / design D11）
// ---------------------------------------------------------------------------

/**
 * catalog 首项模型（**不硬编码任何模型名**：模型名只能来自这次探测的目录）。
 *
 * 目录为空、或条目里没有非空字符串 `id` ⇒ null（向导据此拒绝进入下一步，
 * 而不是拿一个写死的模型名兜底）。
 */
export function pickDefaultModel(entries: { id?: unknown }[]): string | null {
  for (const entry of entries) {
    const id = entry?.id;
    if (typeof id === 'string' && id.length > 0) return id;
  }
  return null;
}

/** 向导 Start 的 provider payload：把 probeFetch 的目录一起写盘（不在 Start 时再探测）。 */
export function wizardProviderPayload(options: {
  name: string;
  baseUrl: string;
  apiKey: string;
  models: unknown[];
}): { providers: Record<string, { base_url: string; api_key: string; models: unknown[] }> } {
  return {
    providers: {
      [options.name.trim()]: {
        base_url: options.baseUrl.trim(),
        api_key: options.apiKey.trim(),
        models: options.models,
      },
    },
  };
}

/** 向导 Start 建 general 的 `template.save` 参数（工具清单来自核心 `defaultTools`）。 */
export function wizardTemplatePayload(options: {
  providerName: string;
  model: string;
  includeImage: boolean;
  defaultTools: string[];
}): Record<string, unknown> {
  return {
    name: 'general',
    provider: options.providerName,
    model: options.model,
    thinkingEffort: '',
    systemPrompt: '',
    tools: ordinaryTools(options.defaultTools),
    ...(options.defaultTools.some(n=>Object.hasOwn(videoChoices,n))&&{toolOverrides:{}}),
    // 留空 = 窗口取网关目录值。
    maxContextTokens: '',
    inputModalities: options.includeImage ? ['text', 'image'] : ['text'],
  };
}
