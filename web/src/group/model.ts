// 组视图的纯逻辑（change `agent-group-chat` 任务 8.2 / design D11）。
//
// 抽成纯函数是为了让分组规则、发言人校验与占用环分母都能用 vitest 证明，不必起浏览器：
//   - `splitGroupMessages`：一份原文 → 公开时间线 + 每成员私有分栏（含「已移除」栏）；
//   - `validateSpeaker`：空视图 / 本人 assistant 结尾两种退化发送的前置拒绝；
//   - `ringDenominator`：占用环分母 = **该成员自己**实例的窗口。
import type {
  ContextBreakdown,
  GroupViewResult,
  GroupMemberSummary,
  GroupRoutingDecision,
  GroupSendStep,
  Message,
  SnapshotEventData,
} from '../protocol';

export interface GroupLane {
  memberId: string;
  name: string;
  removed: boolean;
  messages: Message[];
}

export interface GroupTimelineItem {
  hasProcess?: boolean;
  dispatchIssue?: 'member'|'mixed'|'goal'|'invalid'|'unknown';
  missingDelivery?:boolean;
  createdAt?:number;
  presentation?: Message['presentation'];
  clientSendId?: string;
  messageId?: string;
  attachments?: string[];
  attachmentIds?: string[];
  videoIds?: string[];
  seq: number | null;
  author: string | null;
  authorName: string | null;
  content: string;
  role: 'user' | 'assistant';
}

export interface GroupSplit {
  timeline: GroupTimelineItem[];
  lanes: GroupLane[];
}

/**
 * 成员快照的四态（change `group-chat-layout` 任务 2.2 / design D4）。
 *
 * `null` 同时表示「读取失败」与「没有已保存的上下文」，界面无法区分；四态把
 * 错误与空明确分开：`error` 显示可重试提示，`empty` 才显示「没发过言」。
 */
export type MemberSnapshotState = Pick<GroupViewResult, 'compactionWarning' | 'compactionLastError' | 'recentCompactions' | 'promptLayers' | 'promptLayersHash'> & (
  | { status: 'loading'; snapshot: null; error: null }
  | { status: 'empty'; snapshot: null; error: null; lastUsage?: GroupViewResult['lastUsage'] }
  | { status: 'ok'; snapshot: SnapshotEventData; error: null }
  | { status: 'error'; snapshot: null; error: string }
  // change `add-external-harness-agent` 任务 9.3：外部 harness 成员不画环、不用历史拼
  // 假快照，显示核心给的同一句说明。
  | { status: 'external'; snapshot: null; error: null; note: string });

export function formatCompactionLastError(
  err: NonNullable<GroupViewResult['compactionLastError']>,
): string {
  const outcome = err.outcome ?? null;
  const reason = err.reason ?? null;
  const primary =
    outcome && outcome !== 'validated'
      ? reason && reason !== 'confirmed'
        ? `${outcome}（${reason}）`
        : outcome
      : (reason ?? '未知错误');
  const marker = err.firstMarkerKind ? ` · ${err.firstMarkerKind}` : '';
  return `最近压缩失败（${err.purpose?.toUpperCase() ?? 'L1'}）：${primary}${marker}`;
}

/** `group.view` → 界面四态（+ 外部占位）；五层提示词摘要两个分支都透传。 */
export function snapshotStateFromView(view: {
  compactionWarning?: string;
  compactionLastError?: GroupViewResult['compactionLastError'];
  recentCompactions?: GroupViewResult['recentCompactions'];
  lastUsage?: GroupViewResult['lastUsage'];
  snapshot: SnapshotEventData | null;
  external?: boolean;
  note?: string;
  promptLayers?: GroupViewResult['promptLayers'];
  promptLayersHash?: string;
}): MemberSnapshotState {
  // 五层摘要（`promptLayers` + `promptLayersHash`）：外部执行器分支也带，用于
  // 「已加载规则来源（L0–L4）」只读气泡列表（change `add-layered-prompts-and-card-assembly`）。
  const prompt = {
    ...(view.promptLayers && { promptLayers: view.promptLayers }),
    ...(view.promptLayersHash !== undefined && { promptLayersHash: view.promptLayersHash }),
  };
  if (view.external === true) {
    return {
      ...prompt,
      status: 'external',
      snapshot: null,
      error: null,
      note: view.note ?? '上下文由外部 harness 的原生 thread 管理。',
    };
  }
  const summary = {
    ...prompt,
    ...(view.recentCompactions && { recentCompactions: view.recentCompactions }),
    ...(view.compactionWarning && { compactionWarning: view.compactionWarning }),
    ...(view.compactionLastError && { compactionLastError: view.compactionLastError }),
  };
  return view.snapshot
    ? { ...summary, status: 'ok', snapshot: view.snapshot, error: null }
    : { ...summary, status: 'empty', snapshot: null, error: null, ...(view.lastUsage ? { lastUsage: view.lastUsage } : {}) };
}

/** 该成员是否使用外部 harness（Codex provider）的模板。 */
export function memberIsExternal(member: GroupMemberSummary): boolean {
  return member.effective?.providerKind === 'codex' || member.effective?.providerKind === 'antigravity';
}

/**
 * 成员编辑面板的模式（任务 9.4 / 14.5）：外部成员**恢复**工具子集控件（与内置同语义，
 * 收窄桥上暴露的应用工具面）；生效结果只显示 provider 类型/模型/思考强度，不声称
 * 本产品的工具清单。
 */
export function memberEditorMode(member: GroupMemberSummary): {
  external: boolean;
  showToolsSubset: boolean;
  effectiveText: string;
} {
  const effective = member.effective;
  if (!memberIsExternal(member)) {
    return {
      external: false,
      showToolsSubset: true,
      effectiveText: '',
    };
  }
  const effort =
    typeof effective?.thinkingEffort === 'string' && effective.thinkingEffort.length > 0
      ? `/${effective.thinkingEffort}`
      : '';
  return {
    external: true,
    showToolsSubset: true,
    effectiveText:
      `provider=${effective?.providerKind ?? 'codex'} · ` +
      `模型=${effective?.model ?? '（未知）'} · 思考=${effort || (effective?.providerKind === 'antigravity' ? 'CLI 默认' : '关闭')} · ` +
      '工具经 MCP 桥暴露（受模板勾选与工具子集约束）',
  };
}

/** 外部成员的思考档位选项：本产品档位 + 该成员实际生效的档位（去重保序）。 */
export function externalEffortOptions(
  member: GroupMemberSummary,
  base: string[],
): string[] {
  const out = [...base];
  const current = member.effective?.thinkingEffort;
  if (typeof current === 'string' && current.length > 0 && !out.includes(current)) {
    out.push(current);
  }
  return out;
}

/** 载入中的成员快照（`group.view` 还没回来）。 */
export function loadingMemberSnapshot(): MemberSnapshotState {
  return { status: 'loading', snapshot: null, error: null };
}

/** 成员 id → 显示名（含已移除成员：历史行一直要有归属）。 */
export function memberNames(members: GroupMemberSummary[]): Map<string, string> {
  return new Map(members.map((member) => [member.id, member.name]));
}

/**
 * 把一页（或多页）消息拆成公开时间线 + 成员私有分栏。
 *
 * 规则（spec「加载页内的行都有归属去处」）：
 *   - `public` 行 → 时间线（用户消息与成员公开回复都带作者归属）；
 *   - `private-to-author` 行 → 该作者的私有分栏（分栏头标"仅该成员可见"）；
 *   - 已移除成员也有一栏（标「已移除」），历史私有行有去处；
 *   - 同一行不丢、不重复显示。
 */
export function splitGroupMessages(
  messages: Message[],
  members: GroupMemberSummary[],
): GroupSplit {
  const names = memberNames(members);
  const laneMap = new Map<string, GroupLane>();
  for (const member of members) {
    laneMap.set(member.id, {
      memberId: member.id,
      name: member.name,
      removed: member.removedAt !== null,
      messages: [],
    });
  }

  const timeline: GroupTimelineItem[] = [];
  for (const message of messages) {
    if (message.visibility === 'private-to-author' && message.author !== null) {
      const lane = laneMap.get(message.author);
      // 作者不在成员表里（脏数据）：不静默丢行，落到一个显式的"未知作者"栏。
      if (lane) {
        lane.messages.push(message);
      } else {
        laneMap.set(message.author, {
          memberId: message.author,
          name: message.author,
          removed: true,
          messages: [message],
        });
      }
      continue;
    }
    timeline.push({
      messageId: message.id,
      ...(message.createdAt ? {createdAt:message.createdAt}:{}),
      ...(message.presentation ? { presentation: message.presentation } : {}),
      ...(message.missingDelivery ? {missingDelivery:true} : {}),
      ...(message.hasProcess ? { hasProcess: true } : {}),
      ...(message.dispatchIssue ? { dispatchIssue: message.dispatchIssue } : {}),
      ...(message.clientSendId ? { clientSendId: message.clientSendId } : {}),
      ...(message.attachments?.length ? { attachments: message.attachments } : {}),
      ...(message.videoIds?.length ? {videoIds:message.videoIds}:{}),
      ...(message.attachment_ids?.length ? { attachmentIds: message.attachment_ids } : {}),
      seq: message.seq,
      author: message.author,
      authorName: message.author === null ? null : names.get(message.author) ?? message.author,
      content: message.content,
      role: message.role,
    });
  }

  return { timeline, lanes: [...laneMap.values()] };
}

/** 发言人校验的结果：`null` = 可以发送；否则是可归因的拒绝文案。 */
export type SpeakerError =
  | { code: 'no_speaker'; message: string }
  | { code: 'no_trigger'; message: string }
  | { code: 'empty_view'; message: string }
  | { code: 'prefill'; message: string };

/**
 * 发送前校验（与核心的前置门同一口径，界面先给出可归因提示）：
 *
 * **开关开启**（`reactionsEnabled: true`，change `group-reactive-mode` D10）：
 *   - 发言人**可选**：空 + 有文本 = 纯触发（放行）；空 + 空文本 ⇒ `no_trigger`；
 *   - 选了发言人时的两个退化前置门照旧（不带文本 + 空视图 / 本人 assistant 结尾）。
 *
 * **开关关闭**：
 *   - 空 speaker + 文本含 `@` ⇒ 放行（`@` 的有效性由**核心**裁决，前端不复制
 *     mention 解析规则 —— 两份规则必然漂移）；
 *   - 空 speaker + 文本不含 `@` ⇒ `no_speaker`（旧本地校验）。
 *
 * `reactionsEnabled` 缺省 `false`：既有调用方与既有用例保持旧口径。
 */
export function validateSpeaker(args: {
  speaker: string | null;
  text: string;
  viewMessages: Message[];
  reactionsEnabled?: boolean;
  directExternal?: boolean;
}): SpeakerError | null {
  const speaker = args.speaker?.trim() ?? '';
  const reactionsEnabled = args.reactionsEnabled ?? false;
  const hasText = args.text.trim().length > 0;
  if (args.directExternal) {
    if (hasText) return null;
    return { code: 'no_trigger', message: '请输入消息或选择附件后再发送' };
  }
  if (speaker.length === 0) {
    if (reactionsEnabled) {
      if (hasText) return null;
      return {
        code: 'no_trigger',
        message: '开启自发反应时必须输入一条消息（没有文本就没有可触发的公开消息）',
      };
    }
    if (hasText && args.text.includes('@')) return null;
    return { code: 'no_speaker', message: '请先选择一个发言人（群发送必须点名一个成员）' };
  }
  if (hasText) return null;
  if (args.viewMessages.length === 0) {
    return {
      code: 'empty_view',
      message: '该成员的视图为空：不带文本点名会发出空 messages，已被拒绝；请带一条用户消息',
    };
  }
  const last = args.viewMessages[args.viewMessages.length - 1];
  if (last.role === 'assistant' && last.author === speaker) {
    return {
      code: 'prefill',
      message: '该成员视图的最后一条可见项是它自己的回复：不带文本会退化成续写，已被拒绝；请带用户文本',
    };
  }
  return null;
}

/**
 * 占用环的分母 = **该成员自己实例的窗口**（不是共享分母）。
 *
 * 快照里的 `breakdown.windowTokens` 由核心按该成员实例的生效窗口给出；这里只在
 * breakdown 缺失时退回快照窗口，绝不回落到别的成员的窗口。
 */
export function ringDenominator(snapshot: {
  windowTokens: number;
  breakdown: ContextBreakdown | null;
}): number {
  if (snapshot.breakdown && snapshot.breakdown.windowTokens > 0) {
    return snapshot.breakdown.windowTokens;
  }
  return snapshot.windowTokens;
}

// ---------------------------------------------------------------------------
// 每组反应轮数上限（change `group-reactive-mode` R.4 / design D13）
// ---------------------------------------------------------------------------

/**
 * 产品默认上限。出处：2026-12-01 用户拍板「把上限搞大，给个100之类的」（并行模式下
 * 每次成员起跑计 1 份预算，默认 8 在 3 人组只够约 2.7 批）。与核心默认值一致。**不是** `config.json` 键。
 */
export const kDefaultMaxReactionRounds = 100;

/** 上限的合法下界（0 / 负数被拒绝，不静默截断）。 */
export const kMinMaxReactionRounds = 1;

/** 上限的合法上界（2026-12-01 用户拍板「给个100之类的」，范围 1..100）。 */
export const kMaxMaxReactionRounds = 100;

/** 「反应轮数上限」输入框的解析结果：值 / 恢复默认 / 可归因错误。 */
export type MaxRoundsParse =
  | { value: number | null }
  | { error: string };

/**
 * 解析输入框原文：留空 ⇒ `{value: null}`（`group.update {maxRounds: null}` = 恢复默认）；
 * 1..100 的整数 ⇒ `{value: N}`；其它（0 / 负数 / 越界 / 小数 / 非数字）⇒ 可归因错误。
 *
 * 越界**不静默改正**（design D10 / D13）：界面把核心的拒绝如实显示出来。
 */
export function parseMaxRoundsInput(raw: string): MaxRoundsParse {
  const trimmed = raw.trim();
  if (trimmed.length === 0) return { value: null };
  if (!/^\d+$/.test(trimmed)) {
    return {
      error: `反应轮数上限必须是 ${kMinMaxReactionRounds}..${kMaxMaxReactionRounds} 的整数，或留空恢复默认`,
    };
  }
  const value = Number(trimmed);
  if (value < kMinMaxReactionRounds || value > kMaxMaxReactionRounds) {
    return {
      error: `反应轮数上限必须在 ${kMinMaxReactionRounds}..${kMaxMaxReactionRounds} 之间（收到 ${value}）`,
    };
  }
  return { value };
}

/**
 * 链是否正在跑（界面据此禁用设置、显示活动指示、启用取消）。
 *
 * 三个来源任一成立即算在跑：核心的只读 `busy`、`group.chain` 的 `running`、本页
 * 观察到的流式成员。断线重连后前两个仍在，所以取消按钮不依赖本地发送状态
 * （design D10 / spec「断线重连后仍能取消」）。
 */
export function chainIsRunning(args: {
  busy: boolean;
  chainStatus: string | null;
  streamingMembers: number;
  sending?: boolean;
}): boolean {
  return (
    args.busy ||
    args.chainStatus === 'running' ||
    args.streamingMembers > 0 ||
    args.sending === true
  );
}

// ---------------------------------------------------------------------------
// 并行反应：多成员运行态与部分失败可辨（change `group-parallel-reactions` D5 / D7）
// ---------------------------------------------------------------------------

/** steps 里的失败成员名（按 steps 顺序去重；成员表里找不到时退回 id）。 */
export function failedMemberNames(
  steps: GroupSendStep[],
  members: GroupMemberSummary[],
): string[] {
  const names = new Map(members.map((member) => [member.id, member.name]));
  const out: string[] = [];
  for (const step of steps) {
    if (step.status !== 'failed') continue;
    const name = names.get(step.memberId) ?? step.memberId;
    if (!out.includes(name)) out.push(name);
  }
  return out;
}

/**
 * 并行链收尾时的**部分失败可辨**文案（design D5 / 任务 4.4）。
 *
 * 只有"链正常收尾（completed，stopReason = all_passed / round_cap）但 steps 里却有
 * failed 成员"才返回点名文案 —— 此时终态仍是 completed（不是 failed），不能让界面看起来
 * 和"全员成功"一模一样。`failed` 链有自己的真因横幅，这里返回 null（不重复告警）。
 */
export function partialFailureNotice(args: {
  status: string | null;
  stopReason: string | null;
  steps: GroupSendStep[];
  members: GroupMemberSummary[];
}): string | null {
  if (args.status !== 'completed') return null;
  if (args.stopReason !== 'all_passed' && args.stopReason !== 'round_cap') return null;
  const names = failedMemberNames(args.steps, args.members);
  if (names.length === 0) return null;
  return `链已结束，但有 ${names.length} 名成员失败：${names.join('、')}（详见成员视图）`;
}

// ---------------------------------------------------------------------------
// 群主与发言路由（change `group-smart-routing` D1 / D7 / 任务 4.1~4.3）
// ---------------------------------------------------------------------------

/** 没有群主时组设置区显示的文案（与 core 的 `ownerMemberId: null` 对应）。 */
export const kOwnerUnsetLabel = '未设置';

/** 组设置区「群主」一行的标签（代码/文档 = 同一文案，守卫生效）。 */
export const kOwnerLabelPrefix = '群主：';

/** 没有群主时组设置区的完整文案（文档守卫按整句 grep，所以写成字面量）。 */
export const kOwnerUnsetText = '群主：未设置';

/** 组设置区对群主含义的一句说明（文档与代码同一句）。 */
export const kOwnerMeaningText =
  '只有群主能发布工作、审批提议。转让群主保留各自的上下文。';

/** 成员卡上的群主徽标文本（可读文本，非仅颜色）。 */
export const kOwnerBadgeText = '群主';

/** 组设置区「群主」一行的值：群主名字，或「未设置」。 */
export function ownerLabel(
  ownerMemberId: string | null | undefined,
  members: GroupMemberSummary[],
): string {
  if (ownerMemberId === null || ownerMemberId === undefined) {
    return kOwnerUnsetText;
  }
  const member = members.find((entry) => entry.id === ownerMemberId);
  return `${kOwnerLabelPrefix}${member?.name ?? ownerMemberId}`;
}

/** 该成员卡是否显示「群主」徽标（可读文本由组件渲染）。 */
export function memberCardOwnerBadge(args: {
  ownerMemberId: string | null | undefined;
  memberId: string;
}): boolean {
  return (
    args.ownerMemberId !== null &&
    args.ownerMemberId !== undefined &&
    args.ownerMemberId === args.memberId
  );
}

/**
 * 群主管理入口的禁用态（链运行中禁用，同既有组设置的链中 busy 口径）。
 *
 * 已移除成员的面板本来只读（`memberPanelControls`），所以这里只管链运行中。
 */
export interface OwnerControlState {
  setOwnerDisabled: boolean;
  /** 禁用时的可读原因（界面显示，不只靠 disabled 属性）。 */
  reason: string | null;
}

export function ownerControls(args: { chainRunning: boolean }): OwnerControlState {
  const reason = args.chainRunning
    ? '链运行中：不能改群主（先取消，或等链结束）'
    : null;
  return {
    setOwnerDisabled: args.chainRunning,
    reason,
  };
}

export function ownerUpdateParams(groupId: string, memberId: string): Record<string, unknown> {
  if (!memberId.trim()) throw new Error('请选择群主');
  return { groupId, ownerMemberId: memberId };
}

/**
 * 链活动里的**群主路由**指示（D7）。
 *
 * 三态（spec「可归因」）：
 *   - 无群主 ⇒ null（不显示）；
 *   - 有群主但本链还没有路由决策 ⇒ null（没有可报的结论）；
 *   - 只显示仍在处理的成员。选空不显示。
 */
export function routingNotice(args: {
  ownerMemberId: string | null | undefined;
  routingDecisions: GroupRoutingDecision[] | null | undefined;
  members: GroupMemberSummary[];
}): string | null {
  if (args.ownerMemberId === null || args.ownerMemberId === undefined) return null;
  const decisions = args.routingDecisions ?? [];
  if (decisions.length === 0) return null;
  const latest = decisions[decisions.length - 1];
  if (latest.fallback) return '正在等待大家回复';
  if (latest.selectedMemberIds.length === 0) {
    return null;
  }
  const names = new Map(args.members.map((member) => [member.id, member.name]));
  const selected = latest.selectedMemberIds.map((id) => names.get(id) ?? '其他成员');
  return `等待回复 · ${selected.join('、')}`;
}
