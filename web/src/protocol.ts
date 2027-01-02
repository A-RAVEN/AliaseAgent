import { inspectVideo } from './components/Video';
import { inspectPreview, showPreview } from './workspace/reference';
// 无头核心的线上契约，与 Rust 核心的 RPC 和事件格式保持一致。
//
// 只覆盖 web 客户端用到的字段；未知字段一律按 unknown 处理（不假装知道）。
//
// change `web-chat-screen` 任务 6.1 增：**断开自动重连（指数退避）+ 心跳
// （周期 core.ping，超时判死）**。四个参数取 `tokens.ts` 的可配常量，不在本文件
// 里写数字（design D12）；重连成功由 `onReconnected` 通知 App 重拉当前页。
import { layoutConfig, type LayoutConfig } from './tokens';
import { flushSync } from 'react-dom';
import { parseVideoDraft, applyVideoDraft, isEditor, type EditorTarget } from './workspaceEditor';
import { isPhoneViewport, PHONE_QUERY } from './layout/phone';
import type { DisplayPart } from './chat/model';

export interface JsonRpcError {
  code: number;
  message: string;
  data?: unknown;
}

export interface JsonRpcResponse<T = unknown> {
  jsonrpc: '2.0';
  id: number | string | null;
  result?: T;
  error?: JsonRpcError;
}

export interface Session {
  id: string;
  title: string;
  agentType: string;
  parentSessionId: string | null;
  parentGroupId?: string | null;
  ownerKind?: 'internal' | 'external' | 'none';
  /** 零内部成员的 1 对 1 应用外 Agent 直聊房。 */
  directExternal?: boolean;
  /** 直聊房唯一绑定的应用外调用者。 */
  directParticipant?: ExternalParticipant | null;
  externalParticipants?: ExternalParticipant[];
  delegations?: GroupDelegation[];
  createdAt: number;
  updatedAt: number;
  /** single / group（change gent-group-chat）：客户端据此分流。 */
  kind: 'single' | 'group';
  /** 会话级覆盖层（没有覆盖时是 null）。 */
  overrides: InstanceOverrides | null;
  /**
   * 组的自发反应开关（change `group-reactive-mode` D1 / D9）。
   *
   * 组的**持久属性**（`sessions.reactions_enabled`，不是 config.json 键）：新建组默认
   * true，v9→v10 迁移把既有组回填 false。单会话也写该字段，但客户端只对组使用。
   */
  reactionsEnabled: boolean;
  /**
   * 组的**反应轮数上限**（change `group-reactive-mode` R.4 / D13）。
   *
   * `sessions.max_reaction_rounds`（不是 config.json 键）；`null` = 用产品默认
   * （`kDefaultMaxReactionRounds`），界面以默认值占位显示。单会话也写该字段。
   */
  maxRounds: number | null;
  /**
   * 组的**并行反应开关**（change `group-parallel-reactions` D1 / D7）。
   *
   * `sessions.parallel_enabled`（不是 config.json 键）：新建组默认 `true`，
   * v12→v13 迁移把既有组回填 `false`。单会话也写该字段，但客户端只对组使用。
   */
  parallelEnabled: boolean;
  /** 统筹群显式开关：是否允许该群成员拉起隔离 Git Worktree 子群（默认 `false`）。 */
  workspaceIsolationEnabled?: boolean;
  /**
   * 会话级隔离工作区摘要（`session.list` 对隔离子群下发；普通群缺席或 `null`）。
   *
   * 配对移动端由核心剥离 `sourceRoot` / `workspacePath` 本机绝对路径，客户端只读取
   * `mode` / `state` / `branch` 等脱敏字段，不假定本机路径存在。
   */
  workspaceIsolation?: GroupWorkspaceIsolation | null;
  /**
   * 工作路径**设置值**（change `custom-workspace` D6 / D8）。
   *
   * `null` = 未设置 ⇒ 用缺省 `ConfigService.homeDir`，界面显示「缺省（应用主目录）」。
   * **必填**（不是可选）：核心每次序列化都写该键，`null` 也是契约的一部分；
   * 声明成可选会掩盖夹具遗漏。单聊与组共用该字段（组的就是组的共享工作区）。
   */
  workspace: string | null;
  /** 旧群缺主时仅可修复，不能发送。 */
  ownerRequired?: boolean;
  ownerMemberId: string | null;
  /** 侧栏轻量状态字段（可选，向后兼容旧核心）。 */
  busy?: boolean;
  runningCount?: number;
  latestPublicSeq?: number;
  needsAttention?: boolean;
  attentionKey?: string | null;
  /**
   * 软归档状态（change `add-isolated-caller-group-lifecycle` D4 / D5）。
   *
   * `null` 或缺席 = 未归档。归档不删任何消息/工作/摘要，只把会话从活跃列表与配额里移出。
   */
  archivedAt?: number | null;
  /** 谁归档的：`user` = 本机管理，`caller` = 应用外调用者（自建群）。 */
  archivedByKind?: 'user' | 'caller' | null;
  /** 归档者 id（应用外调用者时是 callerId；仅限本机桌面/CLI，配对端不返回）。 */
  archivedById?: string | null;
  /** 由应用外调用者自建时的归属（桌面端有；配对端剥去该 callerId）。 */
  createdByCallerId?: string | null;
  /** 创建者可读展示名（“由 XXX（应用外）创建”），配对端也保留。 */
  createdByCallerName?: string | null;
}

/**
 * 管理屏只依赖这个最小请求接口（change `web-management-ui` design D14）。
 *
 * `RpcClient` 满足它；puppeteer harness / vitest 注入假实现，于是管理屏的交互测试
 * 不需要起核心进程。
 */
export interface CoreClient {
  onCodexAccountChanged?(handler: () => void): () => void;
  onStatus?(handler:(s:ConnectionStatus)=>void):()=>void;
  onReading?(handler: (groupId:string) => void): () => void;
  onEvent?(handler: (event: AgentEvent) => void): () => void;
  onCallerPresence?(handler: (event: CallerPresenceEvent) => void): () => void;
  onPairedAction?(handler: (action: string, id?: string) => void): () => void;
  request<T = unknown>(
    method: string,
    params?: Record<string, unknown>,
    options?: { timeoutMs?: number },
  ): Promise<T>;
  generatedImageUrl?(params: URLSearchParams): URL | null;
}

/** `session.create` / `session.rename` 的结果形状（与核心 handler 一致）。 */
export interface SessionResult {
  session: Session;
}

// ---------------------------------------------------------------------------
// 配置 / 模板 / 头像（change `chat-bubbles-avatars` 任务 3.3 / design D2）
// ---------------------------------------------------------------------------

/**
 * `config.get` 返回的用户资料块（顶层 `profile`）。
 *
 * `identitySeed` 是核心按 `userId ?? kDefaultUserSeed` 算出的**实际生效种子** ——
 * web 端不必复制 `kDefaultUserSeed`，也不会两处漂移；它是读取期派生值，不写回配置。
 */
export interface Profile {
  avatarPath: string | null;
  userId: string | null;
  identitySeed: string;
}

/** 模板目录里的一个模型条目（`provider.models`，只取界面用到的字段）。 */
export interface CatalogEntry {
  kind?:string;
  id?: string;
  display_name?: string;
  context_window?: number | null;
  modalities?: { input?: string[] };
  /** 外部模型目录：支持的推理档位（`[{effort}]`）。 */
  supported_reasoning_levels?: { effort?: string }[];
  /** 外部模型目录：默认档位（`default_reasoning_effort`，没有则缺省）。 */
  default_reasoning_effort?: string;
}

/** 浏览器截图配置块（change `browser-headless-panel`；`config.get` 的顶层 `browser`）。 */
export interface BrowserScreenshotConfig {
  quality: number;
  maxWidth: number;
  intervalMs: number;
}

/** `config.get` 的返回形状（api_key 已脱敏，只给 hasApiKey）。 */
export interface ImageGenerationTarget {
  provider_id: string;
  model: string;
  source: 'catalog' | 'manual';
}

/** 视频生成目标：source=default 是网关默认路由（model 为空，不冒充固定模型）。 */
export interface VideoGenerationTarget {
  cancel?: {ok:boolean;reason?:string};
  provider_id: string;
  model: string;
  source: 'catalog' | 'manual' | 'default';
}

export interface VideoGenerationCandidate extends VideoGenerationTarget {
  provider: string;
  label: string;
  default_route: boolean;
  available: boolean;
  reason: string | null;
}

export interface VideoGenerationConfig {
  candidates: VideoGenerationCandidate[];
  manual?: {provider_id:string;provider:string}[];
  default: { target: VideoGenerationTarget | null; available: boolean; reason: string | null };
}

export type VideoGenerationJobStatus =
  | 'submitting' | 'unknown' | 'accepted' | 'cancel_requested' | 'cancelled'
  | 'failed' | 'retrieving' | 'retrieval_failed' | 'ready';

export interface VideoGenerationJobEvent {
  rev: number;
  kind: string;
  data: Record<string, unknown> | null;
  at: number;
}

/** 视频生成作业（与核心 videoGeneration.list/get/cancel/resume 的返回一致）。 */
export interface VideoGenerationJob {
  id: string;
  groupId: string;
  member: string;
  clientSendId: string;
  callId: string;
  runId: string;
  target: VideoGenerationTarget;
  fingerprint: string;
  prompt: string;
  image: string | null;
  /** 远端任务 ID（video_ 前缀）；尚未关联时为 null。 */
  remote: string | null;
  watchStopped?: boolean;
  /** Original public attachment, null when private, absent when unknown. */
  publishedSeq?: number | null;
  status: VideoGenerationJobStatus;
  version: number;
  polls: number;
  nextPollAt: number | null;
  error: string | null;
  /** 本地视频附件 ID（ready 后才有）；属于成员私有成品。 */
  video: string | null;
  notified: boolean;
  createdAt: number;
  updatedAt: number;
  /** 后端给出的可读状态说明（含“结果未知，可能已计费”等）。 */
  message: string;
  terminal: boolean;
  events: VideoGenerationJobEvent[];
}

export interface VideoGenerationJobResponse {
  job: VideoGenerationJob;
  message?: string;
  resumed?: { query: boolean; retrieve: boolean };
}

export interface ConfigGetResult {
  command?: { grace_ms: number };
  video_analysis_default?: {provider_id:string;model:string} | null;
  image_generation_default?: ImageGenerationTarget | null;
  /** 全局默认视频生成目标；只含稳定 provider_id、完整模型 ID 与来源。 */
  video_generation_default?: VideoGenerationTarget | null;
  /** 视频生成目录：去重后的固定候选与网关默认路由、可用性与禁用原因。 */
  video_generation?: VideoGenerationConfig;
  missing: boolean;
  configPath?: string;
  providers: Record<
    string,
    {
      baseUrl?: string;
      hasApiKey?: boolean;
      /** HTTP provider 缺席/空 = HTTP；`codex` 或 `antigravity` = 外部 Codex harness。 */
      kind?: string;
      command?: string | null;
      startupTimeoutMs?: number;
      shutdownTimeoutMs?: number;
      models?: CatalogEntry[];
      provider_id?: string;
      image_models?: string[];
      image_discovery_status?: 'unknown' | 'ready' | 'error';
      image_discovered_at?: string | null;
      /** 专用视频生成目录（显式声明的完整模型 ID）。 */
      video_models?: string[];
      /** 服务显式声明已配置视频生成（默认路由的单独依据）。 */
      video_generation?: boolean;
      discoveredAt?: string | null;
    }
  >;
  agentTypes: Record<string, Record<string, unknown>>;
  tools: string[];
  profile: Profile;
  /** 浏览器按需截图的生效配置（change `browser-headless-panel`）：浮窗据此定轮询间隔。
   * 老核心没有这个块 ⇒ undefined（浮窗用兜底间隔，不假装读到了配置）。 */
  browser?: {
    screenshot?: BrowserScreenshotConfig;
  };
}

/**
 * `template.list` 返回的模板摘要（= `AgentTypeConfig.toJson()` + name）。
 *
 * 头像键是配置键 `avatar_path`（snake）；`template.save` 的**参数**名是 `avatarPath`。
 */
export interface PromptRef {
  id: string;
  revision: number;
}

export interface PromptComposition {
  sceneId: string;
  role?: PromptRef;
  fragments: PromptRef[];
}

/**
 * 单一事实源五层组装后的单层元数据（change `add-layered-prompts-and-card-assembly` D1）。
 *
 * `L0` 全局规则文件、`L1` 工作区项目文件、`L2` 群共享数据库片段、`L3` 模板/成员快照与
 * 公告、`L4` 运行时协议。`text` 只在 `prompt.layers.inspect` / `prompt.preview` 中存在；
 * `group.view` 的摘要不带它，`path` 在摘要与配对设备下只给文件名。
 */
export interface PromptLayerEntry {
  layer: 'L0' | 'L1' | 'L2' | 'L3' | 'L4';
  source: string;
  status: 'loaded' | 'truncated' | 'skipped';
  reason?: string;
  path?: string;
  sha256: string;
  tokens: number;
  chars: number;
  text?: string;
  sceneId?: string;
  id?: string;
  revision?: number;
  name?: string;
}

/** 群级共享片段引用（`group.create` / `group.update` 入参；读回时带当前 `name`）。 */
export interface SharedFragmentRef {
  sceneId: string;
  id: string;
  revision: number;
  name?: string;
}

/**
 * 群级隔离工作区摘要（change `add-group-workspace-isolation` G1a）：`group.list` /
 * `group.view` / 建群结果里的可选字段。普通共享目录群不返回该字段。
 *
 * 配对移动端由核心剥离 `sourceRoot` / `workspacePath` 本机绝对路径，客户端不假定其存在。
 */
export interface GroupWorkspaceIsolation {
  mode: 'git_worktree' | 'isolated_dir' | string;
  state: 'active' | 'reclaimed';
  branch?: string | null;
  baseRef?: string | null;
  sourceRoot?: string | null;
  workspacePath?: string | null;
  createdAt?: number;
  reclaimedAt?: number | null;
}

/** `group.workspace.status` 的只读结果：隔离元数据 + 实时 Git 只读状态。 */
export interface GroupWorkspaceStatus {
  groupId: string;
  mode: string;
  state: 'active' | 'reclaimed';
  sourceRoot?: string | null;
  workspacePath?: string | null;
  branch?: string | null;
  baseRef?: string | null;
  createdAt: number;
  reclaimedAt?: number | null;
  exists: boolean;
  currentBranch?: string | null;
  ahead: number;
  behind: number;
  dirty: boolean;
  dirtyCount: number;
  dirtyFiles: string[];
  diffStat: string;
  branchDiffStat: string;
}

/** `group.workspace.reclaim` 的结果（仅本机桌面端可用；重复调用幂等）。 */
export interface GroupWorkspaceReclaimResult {
  groupId: string;
  state: 'reclaimed';
  reclaimedAt: number;
  alreadyReclaimed: boolean;
  archived: boolean;
  branchDeleted: boolean;
  branchDeleteWarning?: string;
}

/** 群级提示词组装相关字段（`group.create` / `group.update` / `group.list` / `group.view` 读回）。 */
export interface GroupPromptLayersFields {
  sharedFragments?: SharedFragmentRef[];
  loadWorkspaceInstructions?: boolean;
  promptLayers?: PromptLayerEntry[];
  promptLayersHash?: string;
}

/** `prompt.layers.inspect` / `prompt.preview` 的结果（五层分解 + 确定性 hash）。 */
export interface PromptLayersResult {
  layers: PromptLayerEntry[];
  promptLayersHash: string;
  sessionId?: string;
  memberId?: string;
  rendered?: string;
}

export interface TemplateSummary {
  toolOverrides?: Record<string,boolean>;
  toolStates?: Record<string,{enabled:boolean;source:string;available:boolean;reason:string;defaultEnabled:boolean}>;
  providerKind?: string;
  supportedEfforts?: string[];
  effectiveEffort?: string | null;
  image_generation_model?: ImageGenerationTarget | null;
  video_generation_model?: VideoGenerationTarget | null;
  name: string;
  provider?: string;
  model?: string;
  thinking_effort?: string | null;
  system_prompt?: string;
  /** 同伴协作备注（仅同群其他成员可见）；空/缺席表示未配置，不会自己出现在本成员提示词里。 */
  peer_notes?: string;
  promptComposition?: PromptComposition;
  tools?: string[];
  max_context_tokens?: number | null;
  input_modalities?: string[];
  compaction_style?: string;
  compaction_template?: string;
  compaction_instructions?: string;
  compaction_l1_instructions?: string;
  compaction_l2_instructions?: string;
  compaction_threshold_percent?: number;
  compaction_wait_threshold_percent?: number;
  avatar_path?: string | null;
}

/** `template.list` 的返回形状（含编辑器下拉的选项来源与生效时机说明）。 */
export interface TemplateToolGroup {
  id: string;
  label: string;
  tools: { name: string; summary: string }[];
}

export interface MemoryStyle {
  name: string;
  compactionInstructions: string;
  compactionL1Instructions: string;
  compactionL2Instructions: string;
  users: string[];
}

/**
 * `template.list` 只读角色预设（change `add-coordinator-quick-create-and-archive-view` 1.1）。
 *
 * 与核心 `templates.rs::role_presets()` 同源：`tools` 是按已注册工具目录生成的建议工具集，
 * `systemPrompt` 是追加说明，`writablePaths` 为可选物理写白名单（仅规划员预设声明）。
 * 预设只读，不改写已保存模板，也不携带 Provider / 模型。
 */
export interface RolePreset {
  name: string;
  label?: string;
  description?: string;
  systemPrompt?: string;
  tools: string[];
  writablePaths?: string[];
}

export interface TemplateListResult {
  toolPolicyVersion?: number;
  compactionStyles?: MemoryStyle[];
  localCodex?: string;
  localAntigravity?: string;
  templates: TemplateSummary[];
  tools: string[];
  providers: string[];
  defaultTools: string[];
  /** 只读角色预设（含统筹群 `coordinator-*`）；旧核心缺席时按可选字段处理。 */
  rolePresets?: RolePreset[];
  toolGroups?: TemplateToolGroup[];
  executionTargets?: { provider: string; kind?: string; recommendedTools?: string[] }[];
  thinkingEfforts: string[];
  allowedModalities: string[];
  effectiveNote: string;
}

/**
 * `template.peerNotes.draft` 的只读统计与可编辑草稿。
 *
 * 只基于本地已有协作记录生成，绝不自动保存：用户审定后再走 `template.save`。
 * 无历史样本时 `sampleSteps = 0`、`draft = ""`，`note` 说明原因。
 */
export interface TemplatePeerNotesDraft {
  templateName: string;
  sampleSteps: number;
  stats: {
    avgToolsPerStep: number;
    correctionSteps: number;
    skippedSteps: number;
    failedSteps: number;
  };
  draft: string;
  note: string;
}

/** `session.delete` 的结果形状。 */
export interface SessionDeleteResult {
  sessionId: string;
  deleted: boolean;
}

/** `session.switchTemplate` 的结果形状。 */
export interface SessionSwitchResult {
  promptSnapshotRetained?: boolean;
  sessionId: string;
  agentType: string;
  templateName: string;
}

export interface Message {
  id: string;
  hasProcess?: boolean;
  dispatchIssue?: 'member'|'mixed'|'goal'|'invalid'|'unknown';
  missingDelivery?:boolean;
  presentation?: { questionSeq?:number; clientSendId: string; order: number; seq: number; position: 'main' | 'process'; firstFolded?: number; attemptId?:string; partial?:boolean; validTitles?: string[];
    delivery?: {workId:string; submit:number; confirm:number}[]; attention?:string; reminders?:string[]; answeredClientSendId?:string; source?:string; stepId?:string; audience?:string; reason: string; pending?: boolean };
  clientSendId?: string;
  seq: number | null;
  sessionId: string;
  role: 'user' | 'assistant';
  content: string;
  toolCalls: unknown;
  thinking: unknown;
  displayParts?: DisplayPart[] | null;
  imagesSupportedAtSend?: boolean;
  tokenCount: number | null;
  outputTokenCount: number | null;
  createdAt: number;
  attachments: string[];
  attachment_ids?: string[];
  videoIds?: string[];
  /** 稳定成员 id（用户消息为 null）。 */
  author: string | null;
  /** public / private-to-author。 */
  visibility: 'public' | 'private-to-author';
}

export interface CacheMetrics {
  uncachedInputTokens?: number | null;
  cacheReadInputTokens?: number | null;
  cacheCreationInputTokens?: number | null;
  cacheHitRatio?: number | null;
}

export interface CacheAnomaly {
  kind?: string;
  consecutiveLowHit?: number;
  lastCacheHitRatio?: number | null;
  overallCacheHitRatio?: number | null;
  cumulativeUncachedInputTokens?: number;
  windowTokens?: number;
  prefixChangeReason?: string | null;
  stopped?: boolean;
}

export interface UsageDetail {
  estimatedInputTokens?: number;
  calibrationTokens?: number;
  calibrationSource?: string;
  reservedOutputTokens?: number;
  actualInputTokens?: number | null;
  source?: string | null;
  reason?: string;
  usedTokens: number;
  cacheMetrics?: CacheMetrics | null;
  prefixHash?: string | null;
  prefixChanged?: boolean;
  prefixChangeReason?: string | null;
  cacheAnomaly?: CacheAnomaly | null;
}

export interface ContextBreakdown extends UsageDetail {
  level2Tokens: number;
  level1Tokens: number;
  rawTokens: number;
  fixedOverheadTokens: number;
  windowTokens: number;
  conversationTokens: number;
}

export interface ToolActivity {
  id: string;
  toolName: string;
  input: Record<string, unknown>;
  status: 'executing' | 'done' | 'error';
  result?: string | null;
  resultPreview?: string | null;
}

export interface SnapshotEventData {
  attemptId?: string;
  detailSessionId?: string;
  detailMemberId?: string;
  sessionId: string;
  model: string;
  thinkingMode: string;
  thinkingEffort: string;
  capturedAt: string;
  windowTokens: number;
  agentType: string;
  breakdown: ContextBreakdown | null;
  messages: unknown[];
  /** `ContextSnapshot.toRawJson()` 的 system（change `web-management-ui` 2.3）。 */
  system?: string;
  /** `ContextSnapshot.toRawJson()` 的 tools（工具定义的 JSON 字符串）。 */
  tools?: string;
  skillFailures: string[];
  skillFailureNotice: string | null;
}

export interface AgentEvent {
  sessionId: string;
  /** 组事件的身份（单会话事件没有这两个字段）。 */
  groupId?: string;
  memberId?: string;
  type: string;
  data: Record<string, unknown>;
}

export interface CallerPresenceEvent {
  callerId?: string;
  name?: string;
  online: boolean;
  activeConnections?: number;
  directGroupId?: string | null;
  participantIds?: string[];
  sessionIds?: string[];
}

export interface CallerSummary {
  callerId: string;
  name: string;
  online?: boolean;
  directGroupId?: string | null;
  revokedAt?: number | null;
  createdAt?: number;
}

export type ConnectionStatus = 'connecting' | 'open' | 'reconnecting' | 'closed';

export type WorkspaceTarget =
  | import('./components/Video').VideoTarget
  | EditorTarget
  | { target: 'mobileAccess' }
  | { target: 'compactionTemplate'; id: string }
  | { target: 'session' | 'group'; id: string; memberId?: string; sourceRef?: string };

type Pending = {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
};

export interface RpcClientOptions {
  beforeConnect?: (current: () => boolean) => Promise<void>;
  allowWorkspaceShow?: boolean;
  inspectEditor?: (editor: EditorTarget) => unknown;
  /** 重连/心跳参数（默认取 tokens 的 `layoutConfig`，测试可注入小值）。 */
  config?: LayoutConfig;
  /** WebSocket 构造（默认浏览器全局；vitest 里注入 `ws` 的实现）。 */
  webSocketFactory?: (url: string) => WebSocket;
}

/** WHATWG WebSocket 的 OPEN 常量（平台值，不是业务魔数）。 */
const SOCKET_OPEN = 1;

export class RpcNotSentError extends Error {}

export class RpcClient {
  /** Keep full-size previews off the heartbeat and RPC socket. */
  generatedImageUrl(params: URLSearchParams): URL | null {
    if (!this.url) return null;
    const url = new URL('/generated-image', this.url);
    url.protocol = url.protocol === 'wss:' ? 'https:' : 'http:';
    if (url.origin !== location.origin) return null;
    url.search = params.toString();
    return url;
  }

  constructor(options: RpcClientOptions = {}) {
    this.beforeConnect = options.beforeConnect;
    this.allowWorkspaceShow = options.allowWorkspaceShow === true;
    this.inspectEditor = options.inspectEditor;
    this.config = options.config ?? layoutConfig;
    this.createSocket =
      options.webSocketFactory ?? ((url: string) => new WebSocket(url));
  }

  private readonly config: LayoutConfig;
  private readonly beforeConnect?: (current: () => boolean) => Promise<void>;
  private readonly allowWorkspaceShow: boolean;
  private readonly inspectEditor?: RpcClientOptions['inspectEditor'];
  private readonly createSocket: (url: string) => WebSocket;
  private viewport?: MediaQueryList;
  private readonly viewportChanged = (event: MediaQueryListEvent) => {
    // Adjust broadcasts without dropping an in-flight send on resize/rotation.
    if (this.socket?.readyState === SOCKET_OPEN) {
      void this.request('core.ping', { compactEvents: event.matches }).catch(() => {});
    }
  };
  private generation = 0;
  private socket: WebSocket | null = null;
  private url: string | null = null;
  private nextId = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly readingHandlers = new Set<(groupId:string)=>void>();
  onReading(handler:(groupId:string)=>void) {
    this.readingHandlers.add(handler);
    return () => { this.readingHandlers.delete(handler); };
  }
  private readonly eventHandlers = new Set<(event: AgentEvent) => void>();
  private readonly callerPresenceHandlers = new Set<(event: CallerPresenceEvent) => void>();
  private readonly codexAccountHandlers = new Set<() => void>();
  private readonly workspaceHandlers = new Set<(target: WorkspaceTarget) => void>();
  private readonly statusHandlers = new Set<(status: ConnectionStatus) => void>();
  private readonly reconnectedHandlers = new Set<() => void>();

  /** 已成功连上一次：之后的成功连接都算"重连"（要触发状态恢复）。 */
  private hasConnectedBefore = false;
  /** 用户主动 close()：不再自动重连。 */
  private closedByUser = false;
  private reconnectAttempt = 0;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private heartbeatInFlight = false;
  private pieceProgress?: () => void;

  onEvent(handler: (event: AgentEvent) => void): () => void {
    this.eventHandlers.add(handler);
    return () => this.eventHandlers.delete(handler);
  }

  onCallerPresence(handler: (event: CallerPresenceEvent) => void): () => void {
    this.callerPresenceHandlers.add(handler);
    return () => this.callerPresenceHandlers.delete(handler);
  }

  private readonly pairedHandlers = new Set<(action: string, id?: string) => void>();

  onPairedAction(handler: (action: string, id?: string) => void): () => void {
    this.pairedHandlers.add(handler);
    return () => { this.pairedHandlers.delete(handler); };
  }

  onCodexAccountChanged(handler: () => void): () => void {
    this.codexAccountHandlers.add(handler);
    return () => this.codexAccountHandlers.delete(handler);
  }
  onWorkspaceShow(handler: (target: WorkspaceTarget) => void): () => void {
    this.workspaceHandlers.add(handler);
    return () => this.workspaceHandlers.delete(handler);
  }

  onStatus(handler: (status: ConnectionStatus) => void): () => void {
    this.statusHandlers.add(handler);
    return () => this.statusHandlers.delete(handler);
  }

  /** 重连成功（不是首次连接）时回调：App 用它重拉当前页恢复状态（design D12）。 */
  onReconnected(handler: () => void): () => void {
    this.reconnectedHandlers.add(handler);
    return () => this.reconnectedHandlers.delete(handler);
  }

  connect(url: string): Promise<void> {
    if (!this.viewport && typeof window !== 'undefined') {
      this.viewport = window.matchMedia?.(PHONE_QUERY);
      this.viewport?.addEventListener?.('change', this.viewportChanged);
    }
    this.url = url;
    this.closedByUser = false;
    this.emitStatus(this.hasConnectedBefore ? 'reconnecting' : 'connecting');
    return this.openSocket();
  }

  /** Probe a potentially stale socket immediately when the tab returns to the foreground. */
  resumeHeartbeat(): boolean {
    if (this.socket?.readyState !== SOCKET_OPEN) return false;
    this.sendHeartbeat();
    return true;
  }

  request<T = unknown>(
    method: string,
    params: Record<string, unknown> = {},
    options?: { timeoutMs?: number },
  ): Promise<T> {
    const socket = this.socket;
    if (!socket || socket.readyState !== SOCKET_OPEN) {
      return Promise.reject(new RpcNotSentError('WebSocket 未连接'));
    }
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      const compact = isPhoneViewport() && (method === 'message.query' || method === 'group.view');
      const payload = JSON.stringify({ jsonrpc: '2.0', id, method, params: compact ? { ...params, compact } : params });
      let timer: ReturnType<typeof setTimeout> | undefined;
      const clearTimer = () => {
        if (timer !== undefined) {
          clearTimeout(timer);
          timer = undefined;
        }
      };
      this.pending.set(id, {
        resolve: (value) => {
          clearTimer();
          resolve(value as T);
        },
        reject: (reason) => {
          clearTimer();
          reject(reason);
        },
      });
      const timeoutMs = options?.timeoutMs;
      if (typeof timeoutMs === 'number' && Number.isFinite(timeoutMs) && timeoutMs > 0) {
        timer = setTimeout(() => {
          const entry = this.pending.get(id);
          if (!entry) return;
          this.pending.delete(id);
          entry.reject(new Error(`RPC 请求超时（${method}，${timeoutMs}ms）`));
        }, timeoutMs);
      }
      try {
        socket.send(payload);
      } catch (error) {
        clearTimer();
        this.pending.delete(id);
        reject(new RpcNotSentError('WebSocket 未发送', { cause: error }));
      }
    });
  }

  close(): void {
    this.viewport?.removeEventListener?.('change', this.viewportChanged);
    this.viewport = undefined;
    ++this.generation;
    this.closedByUser = true;
    this.clearReconnectTimer();
    this.stopHeartbeat();
    const socket = this.socket;
    this.socket = null;
    if (socket) {
      try {
        socket.close();
      } catch {
        // 关闭失败不影响状态收尾。
      }
    }
    this.rejectPending(new Error('WebSocket 已关闭'));
    this.emitStatus('closed');
  }

  // -------------------------------------------------------------------------
  // 连接 / 重连
  // -------------------------------------------------------------------------

  private async openSocket(): Promise<void> {
    const generation = ++this.generation;
    const current = () => this.generation === generation && !this.closedByUser;
    this.clearReconnectTimer();
    if (this.socket) {
      const stale = this.socket;
      this.socket = null;
      this.stopHeartbeat();
      this.rejectPending(new Error('连接已变更'));
      stale.close();
    }
    if (this.beforeConnect) {
      try { await this.beforeConnect(current); }
      catch (error) { if (current()) this.scheduleReconnect(); throw error; }
      if (!current()) return;
    }
    const url = this.url;
    if (!url) return Promise.reject(new Error('没有 WebSocket 地址'));
    return new Promise((resolve, reject) => {
      let settled = false;
      const endpoint = new URL(url, globalThis.location?.href);
      if (isPhoneViewport()) endpoint.searchParams.set('chat', 'compact');
      endpoint.searchParams.set('wire','pieces');
      const socket = this.createSocket(endpoint.toString());
      this.socket = socket;

      socket.onopen = () => {
        if (!current() || this.socket !== socket) { socket.close(); resolve(); return; }
        this.emitStatus('open');
        this.reconnectAttempt = 0;
        this.startHeartbeat();
        const isReconnect = this.hasConnectedBefore;
        this.hasConnectedBefore = true;
        settled = true;
        resolve();
        if (isReconnect) {
          for (const handler of this.reconnectedHandlers) handler();
        }
      };
      socket.onerror = () => {
        if (settled) return;
        settled = true;
        reject(new Error(`无法连接核心 WebSocket：${url}`));
      };
      socket.onclose = () => {
        if (!current() || this.socket !== socket) { resolve(); return; }
        this.stopHeartbeat();
        this.rejectPending(new Error('WebSocket 已断开'));
        if (this.socket === socket) this.socket = null;
        if (!settled) {
          settled = true;
          reject(new Error(`无法连接核心 WebSocket：${url}`));
        }
        this.scheduleReconnect();
      };
      let fragments:string[]=[];
      let bytes=0;
      socket.onmessage = (message) => {
        if(this.socket!==socket) return;
        const part=message.data;
        if(typeof part==='string' && (part.startsWith('~1')||part.startsWith('~0'))){
          const body=part.slice(2);
          const size = new TextEncoder().encode(body).length;
          bytes += size;
          // Intermediate pieces fill 16 KiB up to the last UTF-8 boundary.
          if (!body || bytes > 48*1024*1024 || size > 16384 || (part[1]==='1' && size < 16384-3)) {
            this.markDead();return;
          }
          fragments.push(body);
          this.pieceProgress?.();
          if(part[1]==='1')return;
          const json=fragments.join('');
          fragments=[];bytes=0;
          this.handleMessage(json);
        } else if(bytes>0) this.markDead();
        else this.handleMessage(part);
      };
    });
  }

  /** 指数退避：base × 2^attempt，封顶 cap；用户主动关闭后不再重连。 */
  private scheduleReconnect(): void {
    if (this.closedByUser) {
      this.emitStatus('closed');
      return;
    }
    this.emitStatus('reconnecting');
    const delay = Math.min(
      this.config.reconnectCapMs,
      this.config.reconnectBaseMs * 2 ** this.reconnectAttempt,
    );
    this.reconnectAttempt += 1;
    this.clearReconnectTimer();
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (this.closedByUser) return;
      this.openSocket().catch(() => {
        // 失败由 onclose 继续排下一次（不吞掉重连链）。
      });
    }, delay);
  }

  private clearReconnectTimer(): void {
    if (this.reconnectTimer !== null) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }

  // -------------------------------------------------------------------------
  // 心跳：周期 core.ping；超时未回判死 → 关连接 → 触发重连
  // -------------------------------------------------------------------------

  private startHeartbeat(): void {
    this.stopHeartbeat();
    this.heartbeatTimer = setInterval(() => this.sendHeartbeat(), this.config.heartbeatPeriodMs);
  }

  private stopHeartbeat(): void {
    if (this.heartbeatTimer !== null) {
      clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
    this.heartbeatInFlight = false;
    this.pieceProgress=undefined;
  }

  private sendHeartbeat(): void {
    if (this.heartbeatInFlight) return;
    const socket = this.socket;
    if (!socket || socket.readyState !== SOCKET_OPEN) return;
    this.heartbeatInFlight = true;
    let settled = false;
    const expired = () => {
      if (settled) return;
      settled = true;
      this.heartbeatInFlight = false;
      if (this.socket === socket) this.markDead();
    };
    let timeout=setTimeout(expired,this.config.heartbeatTimeoutMs);
    this.pieceProgress=()=>{
      if(settled || this.socket!==socket) return;
      clearTimeout(timeout);
      timeout=setTimeout(expired,this.config.heartbeatTimeoutMs);
    };
    this.request('core.ping').then(
      () => {
        if (settled) return;
        settled = true;
        clearTimeout(timeout);
        if (this.socket !== socket) return;
        this.pieceProgress = undefined;
        this.heartbeatInFlight = false;
      },
      () => {
        if (settled) return;
        settled = true;
        clearTimeout(timeout);
        if (this.socket !== socket) return;
        this.pieceProgress = undefined;
        this.heartbeatInFlight = false;
      },
    );
  }

  private markDead(): void {
    this.stopHeartbeat();
    this.rejectPending(new Error('心跳超时：判定连接已死'));
    const socket = this.socket;
    if (!socket) {
      this.scheduleReconnect();
      return;
    }
    this.socket = null;
    try {
      socket.close();
    } catch {
      // A failed close must not stop recovery.
    }
    // onclose ignores detached sockets and may never arrive on a dead link.
    this.scheduleReconnect();
  }

  // -------------------------------------------------------------------------
  // 收消息
  // -------------------------------------------------------------------------

  private emitStatus(status: ConnectionStatus): void {
    for (const handler of this.statusHandlers) handler(status);
  }

  private rejectPending(error: Error): void {
    for (const [, pending] of this.pending) pending.reject(error);
    this.pending.clear();
  }

  private handleMessage(raw: unknown): void {
    if (typeof raw !== 'string') return;
    let decoded: Record<string, unknown>;
    try {
      decoded = JSON.parse(raw) as Record<string, unknown>;
    } catch {
      return;
    }
    if (!decoded || typeof decoded !== 'object') return;
    if (import.meta.env.MODE === 'paired-acceptance' && decoded.method === 'workspace.paired') {
      if (!this.allowWorkspaceShow || decoded.jsonrpc !== '2.0' || 'id' in decoded) return;
      const p = decoded.params as Record<string, unknown> | null;
      if (!p || typeof p.action !== 'string') return;
      const group = ['prepareMessage','sendMessage','joinMember'].includes(p.action);
      if (group ? (typeof p.id !== 'string' || !p.id || Object.keys(p).length !== 2)
        : (!['prepareGroup','submitGroup'].includes(p.action) || Object.keys(p).length !== 1)) return;
      for (const handler of this.pairedHandlers) handler(p.action, group ? String(p.id) : undefined);
      return;
    }
    if (decoded.method === 'group.draft.attachVideo') {
      if (!this.allowWorkspaceShow || !this.inspectEditor || decoded.jsonrpc !== '2.0' || 'id' in decoded) return;
      const params = decoded.params as {token:string;editor:import('./group/videoDraft').Attach | {action:'parse';id:string;draftVersion:string;text:string}}|null;
      if (!params || typeof params.token!=='string')return;
      const editor=params.editor;
      if(editor.action==='parse'){
        void this.request('workspace.report',{token:params.token,state:parseVideoDraft(editor)}).catch(()=>{});
        return;
      }
      const applied=flushSync(()=>applyVideoDraft(editor));
      const state=applied?this.inspectEditor({target:'groupComposer',id:params.editor.id}):{matched:false};
      void this.request('workspace.report',{token:params.token,state}).catch(()=>{});
      return;
    }
    if (decoded.method === 'workspace.inspect') {
      if (!this.allowWorkspaceShow || !this.inspectEditor || decoded.jsonrpc !== '2.0' || 'id' in decoded) return;
      const params = decoded.params as Record<string, unknown> | null;
      if (params && typeof params.token === 'string' && params.token && typeof params.editor === 'object' && params.editor &&
          'target' in params.editor && params.editor.target==='reference' && 'id' in params.editor && typeof params.editor.id==='string' &&
          Object.keys(params.editor).length === 2 && Object.keys(params).length === 2) {
        void this.request('workspace.report',{token:params.token,state:inspectPreview(params.editor.id)}).catch(()=>{});
        return;
      }
      if (params && typeof params.token === 'string' && params.token && typeof params.editor === 'object' && params.editor &&
          'target' in params.editor && params.editor.target==='video' && 'id' in params.editor && typeof params.editor.id==='string') {
        const id=params.editor.id;
        void this.request('workspace.report',{token:params.token,state:inspectVideo(id)}).catch(()=>{});
        return;
      }
      if (!params || typeof params.token !== 'string' || !params.token || !isEditor(params.editor) ||
          'focus' in params.editor || 'provider' in params.editor || Object.keys(params).length !== 2) return;
      const state = this.inspectEditor(params.editor);
      void this.request('workspace.report', {token: params.token, state}).catch(() => {});
      return;
    }
    if (decoded.method === 'codex.auth.changed') {
      if (decoded.jsonrpc === '2.0' && !('id' in decoded) && decoded.params &&
          typeof decoded.params === 'object' && !Array.isArray(decoded.params) && !Object.keys(decoded.params).length) {
        for (const handler of this.codexAccountHandlers) handler();
      }
      return;
    }
    if (decoded.method === 'workspace.show') {
      if (!this.allowWorkspaceShow || decoded.jsonrpc !== '2.0' || 'id' in decoded) return;
      const params = decoded.params;
      if (!params || typeof params !== 'object' || Array.isArray(params) || !('target' in params)) return;
      const { target } = params;
      if (target === 'reference') { showPreview(params); return; }
      let destination: WorkspaceTarget;
      if(target==='video'&&'id' in params&&typeof params.id==='string'&&params.id.startsWith('vid_')){
        destination=params as WorkspaceTarget;
      } else if (isEditor(params)) {
        destination = params;
      } else if (target === 'mobileAccess' && Object.keys(params).length === 1) {
        destination = { target };
      } else if ((target === 'session' || target === 'group' || target === 'compactionTemplate') && Object.keys(params).length === 2 &&
        'id' in params && typeof params.id === 'string' && params.id.trim()) {
        destination = { target, id: params.id };
      } else if (target === 'group' && (Object.keys(params).length === 3 || (Object.keys(params).length === 4 && 'sourceRef' in params && typeof params.sourceRef === 'string')) &&
        'id' in params && typeof params.id === 'string' && params.id.trim() &&
        'memberId' in params && typeof params.memberId === 'string' && params.memberId.trim()) {
        destination = { target, id: params.id, memberId: params.memberId, ...('sourceRef' in params && typeof params.sourceRef==='string' ? {sourceRef:params.sourceRef} : {}) };
      } else return;
      for (const handler of this.workspaceHandlers) handler(destination);
      return;
    }
    if (decoded.method === 'group.reading.changed') {
      const id=(decoded.params as {groupId?:string})?.groupId;
      if(id) for(const handle of this.readingHandlers) handle(id);
      return;
    }
    if (decoded.method === 'caller.presence' && decoded.params && typeof decoded.params === 'object') {
      for (const handler of this.callerPresenceHandlers) {
        handler(decoded.params as CallerPresenceEvent);
      }
      return;
    }
    if (decoded.method === 'agent.event' && decoded.params) {
      const ev = decoded.params as AgentEvent;
      if (ev.type === 'caller.presence' && ev.data && typeof ev.data === 'object') {
        for (const handler of this.callerPresenceHandlers) {
          handler(ev.data as unknown as CallerPresenceEvent);
        }
        return;
      }
      for (const handler of this.eventHandlers) {
        handler(ev);
      }
      return;
    }
    const response = decoded as unknown as JsonRpcResponse;
    if (typeof response.id !== 'number') return;
    const pending = this.pending.get(response.id);
    if (!pending) return;
    this.pending.delete(response.id);
    if (response.error) {
      const error = new Error(
        `[${response.error.code}] ${response.error.message}`,
      );
      Object.assign(error, { data: response.error.data });
      pending.reject(error);
    } else {
      pending.resolve(response.result);
    }
  }
}
// ---------------------------------------------------------------------------
// 群聊（change `agent-group-chat`）
// ---------------------------------------------------------------------------

/** 覆盖层字段（与核心 `AgentInstanceOverrides` 同一格式）。 */
export interface InstanceOverrides {
  toolsSubset?: string[] | null;
  systemPromptAppend?: string | null;
  thinkingEffort?: string | null;
  /** 群内同伴协作备注覆盖：留空/缺席回退模板 `peer_notes`。 */
  peerNotes?: string | null;
  /** 成员物理写路径白名单（缺席/null = 无限制，[] = 零可写，string[] = 仅放行匹配的相对路径/glob）。 */
  writablePaths?: string[] | null;
}

/** 成员的生效配置（`group.list` 的 `effective`）：覆盖层"真的生效"在界面上可核。 */
export interface EffectiveMemberConfig {
  tools?: string[];
  systemPrompt?: string;
  thinkingMode?: string;
  thinkingEffort?: string;
  model?: string;
  maxContextTokens?: number;
  error?: string;
  /** 外部 harness 成员：provider 类型（`codex` 或 `antigravity`）；此时不声称本产品工具/窗口。 */
  providerKind?: string;
}

export interface GroupMemberSummary {
  configRevision?: string;
  id: string;
  name: string;
  template: string;
  /** 已移除成员的软删标记（毫秒）；null = 仍在组里。 */
  removedAt: number | null;
  overrides: InstanceOverrides | null;
  effective: EffectiveMemberConfig | null;
}

export interface ExternalParticipant {
  sourceKind?: 'member'|'independent';
  callerId?: string;
  online?: boolean;
  avatarSeed?: string;
  sourceTemplate?: string | null;
  mentionFailure?: string | null;
  id: string; name: string; sourceGroupId: string | null; sourceMemberId: string | null;
  read: boolean; send: boolean; delegate: boolean;
  historyAfterSeq: number; revokedAt: number | null;
}
export interface GroupDelegation {
  noticeFailure?: string | null;
  requestId: string; sourceGroupId: string | null; sourceKind?:'independent'|'member'; groupId: string;
  sourceClientSendId?: string | null; clientSendId?: string;
  previousRequestId: string | null; triggerSeq: number; status: string; reason?: string | null;
}
export interface GroupSummary extends Session, GroupPromptLayersFields {
  /** 群级隔离工作区摘要（可选；普通共享目录群缺席或为 null）。 */
  workspaceIsolation?: GroupWorkspaceIsolation | null;
  hasVideoJobs?: boolean;
  availableCallers?: {callerId:string;name:string}[];
  commonNotes?: string | null;
  members: GroupMemberSummary[];
  /**
   * 组级单运行门当前是否被占用（change `group-reactive-mode` D7 / D9）。
   *
   * 断线重连后本地 `sending` 会丢，web 靠它（+ `runningMemberId`）恢复"链在跑"
   * 的显示并启用取消按钮。
   */
  busy: boolean;
  /** 当前正在运行的成员 id（链在成员间隙时为 null）。 */
  runningMemberId: string | null;
  /**
   * 当前正在运行的成员 id **集合**（change `group-parallel-reactions` D7）。
   *
   * 并行组可同时多名成员在跑；串行组至多一个元素。断线重连后 web 按本集合恢复
   * 多成员运行态（不只首元素）。`runningMemberId` = 首元素或 null（兼容）。
   */
  runningMemberIds: string[];
}

/** `group.list` 的结果形状。 */
export interface GroupListResult {
  groups: GroupSummary[];
  /** 顶层已归档总数（核心恒返回；旧核心缺席时按 0 处理）。 */
  archivedCount?: number;
}

/** `session.list` 的结果形状（change `add-isolated-caller-group-lifecycle` D5）。 */
export interface SessionListResult {
  sessions: Session[];
  /** 顶层已归档总数（核心恒返回；旧核心缺席时按 0 处理）。 */
  archivedCount?: number;
}

/** `group.archive` 的结果形状（软归档：不删任何历史原件）。 */
export interface GroupArchiveResult {
  groupId: string;
  archived: boolean;
  archivedAt: number;
  alreadyArchived: boolean;
}

/** `group.restore` 的结果形状（恢复到活跃列表；不重新授予已撤销的权限）。 */
export interface GroupRestoreResult {
  groupId: string;
  restored: boolean;
  alreadyActive: boolean;
}

/** `group.create` 的结果形状（含群级片段绑定与工作区规则开关读回）。 */
export interface GroupCreateResult {
  group: Session & GroupPromptLayersFields;
}

/** 反应链 step 的来源（封闭枚举，与核心 `kReactionStepSources` 一致）。 */
export type GroupSendStepSource = 'speaker' | 'mention' | 'reaction' | 'job-settled';

/** 反应链 step 的状态（封闭枚举，与核心 `kReactionStepStatuses` 一致）。 */
export type GroupSendStepStatus =
  | 'replied'
  | 'passed'
  | 'forced_pass'
  | 'forced_empty'
  | 'empty'
  | 'failed'
  | 'cancelled';

/**
 * 运行中成员步的实时进度（change `improve-member-retry-visibility-and-skip` 阶段 O2）。
 *
 * 来源：`group.step.progress` 通知的 `data`、`group.chain.runningSteps` 与
 * `group.task.get.runningSteps`。字段恒为无正文的计数、标识与公有脱敏原因；配对移动端
 * 连接统一收到 `canSkip: false`（不渲染点击必被拒的按钮）。
 */
export interface RunningStep {
  groupId?: string;
  clientSendId?: string | null;
  stepId: string;
  attemptId: string;
  memberId: string;
  memberName: string;
  /** 步开始时核心时钟的毫秒时间戳（耗时以它为准，防时钟回拨）。 */
  startedAt: number;
  elapsedMs?: number;
  correctionsUsed: number;
  gatewayAttempts: number;
  /** 公有白名单脱敏后的纠正原因，永不含私有提示词或名单。 */
  lastCorrectionReason?: string | null;
  /** 本机可跳过；配对移动端恒为 false。 */
  canSkip: boolean;
  /**
   * 单调递增进度序号（change `streamline-delegated-work-and-live-tool-progress` 阶段 Q1）：
   * 每次阶段切换、工具起止、纠正与新请求都 +1，用于同 `attemptId` 内的权威单调合并。
   * 老核心不返回该字段。
   */
  progressSeq?: number;
  /** 基底或当前阶段：`starting`/`thread`/`sending`/`recovered`/`tool`（无正文公共元数据）。 */
  phase?: string | null;
  /** 阶段短中文公共文案；永不含参数、路径或正文。 */
  phaseLabel?: string | null;
  /** 正在执行的工具名（仅安全字符集，绝不带参数与路径）；无工具在途时为 null。 */
  activeTool?: string | null;
  /** 本步内已正常完成的工具调用次数（取消中断不计数）。 */
  toolCallsCompleted?: number;
  /** 最近一次进度变更时核心时钟的毫秒时间戳。 */
  lastActivityAt?: number;
}

/**
 * 在途后台作业的无正文公共元数据（change
 * `harden-external-retries-owner-self-claim-and-background-jobs` 阶段 Q2 / D3）。
 *
 * 来源：`group.job.progress` 通知的 `data`（单作业对象，终态清除事件另带
 * `terminal: true`）、`group.chain.backgroundJobs`、`group.task.get.backgroundJobs` 与
 * `dev-group status.backgroundJobs`。字段恒为标识、计数与时间戳，严禁携带命令文本、
 * 参数、路径或输出正文；配对移动端连接统一收到 `canKill: false`（不渲染点击必被拒的按钮）。
 */
export interface BackgroundJob {
  groupId?: string;
  clientSendId?: string | null;
  jobId: string;
  /** 作业类型：`command`（后台命令）或 `video`（后台视频生成监听）。 */
  kind: string;
  memberId: string;
  memberName: string;
  /** 命令启动时刻核心时钟的毫秒时间戳（耗时以它为准，防时钟回拨）。 */
  startedAt: number;
  elapsedMs: number;
  /** 最近一次输出增长时核心时钟的毫秒时间戳（静默时长以它为准）。 */
  lastOutputAt: number;
  silentMs: number;
  stdoutBytes: number;
  stderrBytes: number;
  /** 单调递增进度序号：同 `jobId` 内以它判定权威先后。 */
  progressSeq: number;
  /** 本机可停止；配对移动端恒为 false。 */
  canKill: boolean;
  /** 仅终态清除事件携带：true = 该作业已退出，界面立即移除。 */
  terminal?: boolean;
}

/** `group.job.kill` 的结果（仅本机控制；在途重复提交幂等）。 */
export interface GroupJobKillResult {
  ok: true;
  killing?: true;
  alreadyKilling?: true;
  jobId: string;
  memberId: string;
}

/**
 * 单个后台作业的解析（阶段 Q2 / D3）：缺标识或非对象直接丢弃（不伪造进度）。
 * 数值字段只接受非负安全整数，其余一律收敛为 0；`canKill` 必须是显式 `true`。
 */
export function readBackgroundJob(value: unknown): BackgroundJob | null {
  if (!value || typeof value !== 'object') return null;
  const raw = value as Partial<BackgroundJob>;
  if (typeof raw.jobId !== 'string' || raw.jobId.length === 0) return null;
  if (typeof raw.memberId !== 'string' || raw.memberId.length === 0) return null;
  if (typeof raw.kind !== 'string' || raw.kind.length === 0) return null;
  if (typeof raw.startedAt !== 'number' || !Number.isFinite(raw.startedAt)) return null;
  const count = (item: unknown) =>
    typeof item === 'number' && Number.isSafeInteger(item) && item >= 0 ? item : 0;
  const stamp = (item: unknown, fallback: number) =>
    typeof item === 'number' && Number.isFinite(item) ? item : fallback;
  return {
    groupId: typeof raw.groupId === 'string' ? raw.groupId : undefined,
    clientSendId: typeof raw.clientSendId === 'string' ? raw.clientSendId : null,
    jobId: raw.jobId,
    kind: raw.kind,
    memberId: raw.memberId,
    memberName: typeof raw.memberName === 'string' && raw.memberName ? raw.memberName : raw.memberId,
    startedAt: raw.startedAt,
    elapsedMs: count(raw.elapsedMs),
    lastOutputAt: stamp(raw.lastOutputAt, raw.startedAt),
    silentMs: count(raw.silentMs),
    stdoutBytes: count(raw.stdoutBytes),
    stderrBytes: count(raw.stderrBytes),
    progressSeq: count(raw.progressSeq),
    canKill: raw.canKill === true,
    ...(raw.terminal === true ? { terminal: true } : {}),
  };
}

/** `group.chain`/`group.task.get` 的 `backgroundJobs` 数组解析（缺字段或老核心回退 `[]`）。 */
export function readBackgroundJobs(value: unknown): BackgroundJob[] {
  if (!Array.isArray(value)) return [];
  return value
    .map(readBackgroundJob)
    .filter((job): job is BackgroundJob => job !== null);
}

/** `group.step.skip` 的结果（仅本机控制；重复跳过幂等）。 */
export interface GroupStepSkipResult {
  ok: true;
  skipped?: true;
  alreadySkipped?: true;
  stepId: string;
  attemptId: string;
  memberId: string;
}

/**
 * 反应链的一步（`group.chain` 的 `steps` 项；只是观察，不是第二套消息存储）。
 *
 * 终态语义：`status = "cancelled"` 且 `reasonCode = "user_skipped"` 表示该步已由用户
 * 通过 `group.step.skip` 跳过（界面渲染为「已由用户跳过」，不是失败或纠正暂停）。
 */
export interface GroupSendStep {
  requestId?: string;
  clientSendId?: string | null;
  handoffResults?: { workId: string; memberId: string; outcome: string; openingSeq: number }[];
  unclaimedWorkIds?: string[];
  reviewWorkIds?: string[];
  failedWorkIds?: string[];
  memberId: string;
  source: GroupSendStepSource;
  status: GroupSendStepStatus;
  /** 这一步回应的是哪条公开消息的 seq（安静态定向轮可为 null）。 */
  triggerSeq: number | null;
  /** 这一步产生的公开行 seq（`replied` 时非空）。 */
  publicSeq: number | null;
  finalText?: string | null;
  error?: string | null;
  stepId?: string;
  attemptId?: string;
  reasonCode?: string;
  /** 失败步骤实际使用的公开供应商名称（不含凭据；`publicOnly=true` 与移动端亦放行）。 */
  provider?: string | null;
  /** 失败步骤实际使用的公开模型名称（`publicOnly=true` 与移动端亦放行）。 */
  model?: string | null;
  retryable?: boolean;
  correctionsUsed?: number;
  hadToolError?: boolean;
  dispatchIssue?: 'member'|'mixed'|'goal'|'invalid'|'unknown';
  canRetry?: boolean;
  canEnd?: boolean;
  resolution?: 'ended' | 'retrying' | 'expired';
}

/**
 * `group.send` 的**同步回包**（change `group-reactive-mode` R.4/R.8 / D9）。
 *
 * 异步契约：`started` = 用户消息（若有）已写入、请求已入执行器队列并在后台跑。
 * **`group.send` 永不返回 busy**：执行器在跑时新请求照常入队/被吸收。**不再携带**
 * `steps` / `rounds` / `finalText` / `memberId` —— 链进度只从 `GroupChainResult` 与
 * `group.chain.completed` 事件读。
 */
export interface GroupSendResult {
  groupId: string;
  sessionId: string;
  /** 普通群为 `started`，零成员外部直聊房为 `delivered`。 */
  status: 'started' | 'delivered';
  /** 带文本时 = 用户消息 seq；speaker-only 时为 null（由链状态更新）。 */
  triggerSeq: number | null;
}

/**
 * 一次群主路由决策（`group.chain.routingDecisions` 项；change
 * `group-smart-routing` D7）。字段与核心 `GroupRoutingDecision.toJson()` 一一对应。
 */
export interface GroupRoutingDecision {
  /** 这次决策对应哪条公开消息的 seq。 */
  triggerSeq: number | null;
  /** 执行路由的群主成员 id。 */
  ownerMemberId: string;
  /** 被选中成员 id（有序 = 起跑优先级）；降级时是全组成员。 */
  selectedMemberIds: string[];
  /** true = 可见降级（全员可反应）。 */
  fallback: boolean;
  /** 降级原因 / 选空说明（可空）。 */
  reason: string | null;
  /** 群主生效模型。 */
  model: string;
  inputTokens: number;
  outputTokens: number;
}

/**
 * `group.chain` 的结果形状：当前 / 最近一条链的只读状态（change
 * `group-reactive-mode` R.4 / D9）。核心重启后为 `idle`。
 */
export interface GroupChainResult {
  groupId: string;
  sessionId: string;
  /** idle / running / completed / cancelled / failed。 */
  status: string;
  triggerSeq: number | null;
  /** 只计反应轮。 */
  rounds: number;
  /**
   * 运行中为 null；终态 ∈ {all_passed, round_cap, cancelled, failed, no_members, work_failed,
   * member_failed, user_skipped}。`user_skipped` = 唯一/全部活跃步均由用户跳过
   * （change `improve-member-retry-visibility-and-skip`）。
   */
  stopReason: string | null;
  /**
   * 失败真因（change `group-chat-layout` R.15）：`failed` 时非空且含可归因文本；
   * 其余状态为 null。界面以独立提示 `group-chain-error` 显示，一过性（下次发送清除）。
   * 配对移动端连接由核心剥离原始诊断正文，改由封闭 `reasonCode` 与公开 `provider`/`model` 说明。
   */
  error?: string | null;
  reasonCode?: string | null;
  provider?: string | null;
  model?: string | null;
  retryable?: boolean;
  /**
   * 并行组当前在途的成员 id 集合（change `group-parallel-reactions` D7；串行组在
   * 成员间隙为空、至多一个元素）。`group.chain` 与 `group.list` 同形。
   */
  runningMemberIds?: string[];
  /**
   * 当前在途成员步的实时进度（change `improve-member-retry-visibility-and-skip`：
   * `startedAt`/`elapsedMs`/`memberName`/`correctionsUsed`/`gatewayAttempts`/脱敏
   * `lastCorrectionReason`/`canSkip`）。旧核心没有该键 ⇒ `undefined`（按「无活跃步」处理）。
   */
  runningSteps?: RunningStep[];
  /**
   * 在途后台作业的无正文元数据（change
   * `harden-external-retries-owner-self-claim-and-background-jobs` 阶段 Q2 / D3）。
   * 老核心没有该键 ⇒ `undefined`（按「没有在途后台作业」处理）。
   */
  backgroundJobs?: BackgroundJob[];
  /**
   * 本次链的群主路由决策（change `group-smart-routing` D7；additive 字段）。
   *
   * 无路由时为 `[]`；老核心没有该键 ⇒ `undefined`（界面按"没有路由记录"处理，不假装
   * 有结论）。`steps` 的封闭枚举不因它改变。
   */
  routingDecisions?: GroupRoutingDecision[];
  steps: GroupSendStep[];
}

/** `group.view` 的结果形状：没有已保存的上下文时 `snapshot` 为 null。 */
export interface GroupViewResult extends GroupPromptLayersFields {
  /** 群级隔离工作区摘要（与 `group.list` 同形；移动端已剥离本机绝对路径）。 */
  workspaceIsolation?: GroupWorkspaceIsolation | null;
  /** 统筹群隔离开发子群开关（默认 false）。 */
  workspaceIsolationEnabled?: boolean;
  compactionWarning?: string;
  compactionLastError?: {
    attemptId?: string;
    purpose?: string;
    status?: string;
    outcome?: string | null;
    reason?: string | null;
    firstMarkerKind?: string | null;
    finishedAt?: number | null;
  } | null;
  recentCompactions?: Array<{
    level: number; template: string; model: string; version: string; currentVersion: string;
    accepted: boolean; generationTokens: number; actualOutputTokens: number | null;
    projectionBefore: number; projectionAfter: number; lo: number; hi: number;
  }>;
  lastUsage?: ((UsageDetail | ContextBreakdown) & { attemptId: string; uploadedAt: number }) | null;
  groupId: string;
  memberId: string;
  snapshot: SnapshotEventData | null;
  /** 外部 harness 成员：true = 本视图是外部占位（无快照、不画环）。 */
  external?: boolean;
  /** 外部占位的可读说明（核心给同一句，web 不复制文案）。 */
  note?: string;
}

/** `agent.cancel` 在组会话上的结果形状。 */
export interface GroupCancelResult {
  sessionId: string;
  groupId?: string;
  cancelled: boolean;
  reason: string;
  memberId?: string | null;
}

/** `group.workspace.merge` 受控合并结果（仅本机可用）。 */
export interface GroupWorkspaceMergeResult {
  groupId: string;
  merged: boolean;
  alreadyMerged?: boolean;
  conflicted: boolean;
  mergeCommit?: string;
  conflictFiles?: string[];
  branch: string;
  sourceRoot?: string;
  diffStat?: string;
}

/** 群聊 RPC 方法名（与核心 `rpc.rs` 路由的 37 个群聊方法一一对应）。 */
export const GROUP_RPC_METHODS = [
  'group.create',
  'group.create.status',
  'group.update',
  'group.chain',
  'group.task.get',
  'group.step.retry',
  'group.step.end',
  'group.step.skip',
  'group.job.kill',
  'group.list',
  'group.delete',
  'group.archive',
  'group.restore',
  'group.member.add',
  'group.member.remove',
  'group.member.update',
  'group.send',
  'group.view',
  'group.reading',
  'group.setWorkspace',
  'group.workspaceDirectories',
  'group.workspace.status',
  'group.workspace.merge',
  'group.workspace.reclaim',
  'group.work.list',
  'group.work.get',
  'group.work.cancel',
  'group.work.resolve',
  'group.work.policy',
  'group.work.trust',
  'group.child.create',
  'group.parent.set',
  'group.participant.grant',
  'group.participant.revoke',
  'group.owner.transfer',
  'group.delegation.get',
  'group.draft.attachVideo',
] as const;
