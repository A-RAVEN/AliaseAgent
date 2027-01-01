// 成员卡片与紧凑环的纯逻辑（change `chat-bubbles-avatars` 任务 5.2 / design D5、D6）。
//
// 所有判定与几何都在这里算，组件只消费 —— 写进 JSX 就无法单测（本 change 的红靶之一）。
import type { BackgroundJob, GroupMemberSummary, RunningStep } from '../protocol';
import type { MemberSnapshotState } from './model';

// ---------------------------------------------------------------------------
// 工作状态（design D5 / D8；change `fix-group-member-activity-visibility`）
// ---------------------------------------------------------------------------

export type MemberRunState = 'running' | 'idle';

export type MemberActivityState = 'running' | 'idle' | 'unknown';
export type MemberActivityKind = 'active' | 'background' | 'idle' | 'unknown';

export interface MemberActivityDisplay {
  state: MemberActivityState;
  kind: MemberActivityKind;
  label: string;
}

export type ActivityBackgroundJob = Pick<BackgroundJob, 'memberId' | 'kind'> & {
  memberName?: string;
  terminal?: boolean;
};

export type ActivityRunningStep = Pick<RunningStep, 'memberId'> & {
  memberName?: string;
};

function backgroundActivityLabel(jobs: readonly ActivityBackgroundJob[]): string {
  if (jobs.every((job) => job.kind === 'video')) return '后台视频中';
  if (jobs.every((job) => job.kind === 'command')) return '后台命令中';
  return '后台作业中';
}

function backgroundSummaryTag(jobs: readonly ActivityBackgroundJob[]): string {
  if (jobs.every((job) => job.kind === 'video')) return '后台视频';
  if (jobs.every((job) => job.kind === 'command')) return '后台命令';
  return '后台作业';
}

/**
 * running = 该成员在**运行集合**里。
 *
 * 口径（change `group-parallel-reactions` D7 + `fix-group-member-activity-visibility`）：
 *   - 命中 `streamingMembers`、`runningStepMemberIds`、`backgroundJobMemberIds`、
 *     活跃链 `chainRunningMemberIds` 任一集合 ⇒ `'running'`；
 *   - **并行组**传入 `runningMemberIds`（可能为空集合）：命中 `runningMemberIds` ⇒ `'running'`，否则 `'idle'`；
 *   - **串行组**不传 `runningMemberIds`：保持既有回退 —— `streamingMembers` 为空且 `runningMemberId === id` ⇒ `'running'`。
 *
 * 链在成员间隙且无在途步/后台作业时 ⇒ 全员 idle（不猜"谁可能在下一位"）。
 */
export function memberRunState(args: {
  memberId: string;
  streamingMembers: string[];
  runningMemberId: string | null;
  /** 并行组的在途集合（D7）；串行组省略。 */
  runningMemberIds?: string[];
  /** 当前在途模型步的成员 id 集合。 */
  runningStepMemberIds?: string[];
  /** 当前未终态后台作业的成员 id 集合。 */
  backgroundJobMemberIds?: string[];
  /** 活跃链（status 为 running 或 queued）的在途成员 id 集合。 */
  chainRunningMemberIds?: string[];
}): MemberRunState {
  const {
    memberId,
    streamingMembers,
    runningMemberId,
    runningMemberIds,
    runningStepMemberIds,
    backgroundJobMemberIds,
    chainRunningMemberIds,
  } = args;
  if (
    streamingMembers.includes(memberId) ||
    runningStepMemberIds?.includes(memberId) ||
    backgroundJobMemberIds?.includes(memberId) ||
    chainRunningMemberIds?.includes(memberId)
  ) {
    return 'running';
  }
  if (runningMemberIds !== undefined) {
    return runningMemberIds.includes(memberId) ? 'running' : 'idle';
  }
  if (streamingMembers.length === 0 && runningMemberId === memberId) return 'running';
  return 'idle';
}

/**
 * 统一算出单成员的可视活动态与可见文案（供成员卡、成员视图选择器与运行提示复用）。
 *
 * 优先级：模型活跃态（`active`）> 未终态后台作业（`background`）> 未知态（`unknown`）> 空闲（`idle`）。
 */
export function memberActivityDisplay(args: {
  memberId: string;
  streamingMembers: string[];
  runningMemberId: string | null;
  runningMemberIds?: string[];
  runningStepMemberIds?: string[];
  chainRunningMemberIds?: string[];
  backgroundJobs?: readonly ActivityBackgroundJob[];
  memberPhases?: Record<string, string>;
  runningUnknown?: boolean;
}): MemberActivityDisplay {
  const modelActive =
    memberRunState({
      memberId: args.memberId,
      streamingMembers: args.streamingMembers,
      runningMemberId: args.runningMemberId,
      runningMemberIds: args.runningMemberIds,
      runningStepMemberIds: args.runningStepMemberIds,
      chainRunningMemberIds: args.chainRunningMemberIds,
    }) === 'running';
  if (modelActive) {
    const phase = args.memberPhases?.[args.memberId];
    return {
      state: 'running',
      kind: 'active',
      label: phase && phase.length > 0 ? phase : '正在反应…',
    };
  }
  const memberJobs = (args.backgroundJobs ?? []).filter(
    (job) => job.terminal !== true && job.memberId === args.memberId,
  );
  if (memberJobs.length > 0) {
    return {
      state: 'running',
      kind: 'background',
      label: backgroundActivityLabel(memberJobs),
    };
  }
  if (args.runningUnknown) {
    return { state: 'unknown', kind: 'unknown', label: '状态待更新' };
  }
  return { state: 'idle', kind: 'idle', label: '空闲' };
}

/**
 * 群顶栏状态胶囊汇总文案：统一合并模型活跃成员与未终态后台作业成员。
 *
 * - 存在模型活跃成员：输出 `回复中 · ...`（同步附带未重复的后台作业成员）；
 * - 仅存在在途后台作业成员：输出 `后台运行中 · <成员名>（后台命令/后台视频/后台作业）`；
 * - 无任何已知归属成员（过渡间隙）：回退 `'正在处理…'`。
 */
export function groupReactionSummary(args: {
  members: readonly Pick<GroupMemberSummary, 'id' | 'name'>[];
  streamingMembers: readonly string[];
  runningSteps?: readonly ActivityRunningStep[];
  chainStatus?: string | null;
  chainRunningMemberIds?: readonly string[];
  runningMemberIds?: readonly string[];
  runningMemberId: string | null;
  backgroundJobs?: readonly ActivityBackgroundJob[];
  memberPhases?: Record<string, string>;
}): string {
  const memberNameById = new Map<string, string>();
  for (const member of args.members) {
    if (member.name) memberNameById.set(member.id, member.name);
  }
  const stepNameById = new Map<string, string>();
  for (const step of args.runningSteps ?? []) {
    if (step.memberName && !stepNameById.has(step.memberId)) {
      stepNameById.set(step.memberId, step.memberName);
    }
  }

  const activeChainIds =
    args.chainStatus === undefined ||
    args.chainStatus === 'running' ||
    args.chainStatus === 'queued'
      ? (args.chainRunningMemberIds ?? [])
      : [];

  const activeModelIds: string[] = [];
  const activeModelSet = new Set<string>();
  const addModelMember = (memberId: string | null | undefined) => {
    if (!memberId || activeModelSet.has(memberId)) return;
    activeModelSet.add(memberId);
    activeModelIds.push(memberId);
  };

  for (const id of args.streamingMembers) addModelMember(id);
  for (const step of args.runningSteps ?? []) addModelMember(step.memberId);
  for (const id of activeChainIds) addModelMember(id);
  for (const id of args.runningMemberIds ?? []) addModelMember(id);
  addModelMember(args.runningMemberId);

  const bgJobsByMember = new Map<
    string,
    { jobs: ActivityBackgroundJob[]; fallbackName?: string }
  >();
  for (const job of args.backgroundJobs ?? []) {
    if (job.terminal === true || !job.memberId) continue;
    const entry = bgJobsByMember.get(job.memberId);
    if (entry) {
      entry.jobs.push(job);
      if (!entry.fallbackName && job.memberName) entry.fallbackName = job.memberName;
    } else {
      bgJobsByMember.set(job.memberId, {
        jobs: [job],
        fallbackName: job.memberName,
      });
    }
  }

  const formatModelMember = (memberId: string): string => {
    const name = memberNameById.get(memberId) ?? stepNameById.get(memberId) ?? memberId;
    const phase = args.memberPhases?.[memberId];
    return phase && phase.length > 0 ? `${name}（${phase}）` : name;
  };

  const formatBackgroundMember = (
    memberId: string,
    entry: { jobs: ActivityBackgroundJob[]; fallbackName?: string },
  ): string => {
    const name = memberNameById.get(memberId) ?? entry.fallbackName ?? memberId;
    return `${name}（${backgroundSummaryTag(entry.jobs)}）`;
  };

  if (activeModelIds.length > 0) {
    const items = activeModelIds.map(formatModelMember);
    for (const [memberId, entry] of bgJobsByMember) {
      if (activeModelSet.has(memberId)) continue;
      items.push(formatBackgroundMember(memberId, entry));
    }
    return `回复中 · ${items.join('、')}`;
  }

  if (bgJobsByMember.size > 0) {
    const bgItems = [...bgJobsByMember.entries()].map(([memberId, entry]) =>
      formatBackgroundMember(memberId, entry),
    );
    return `后台运行中 · ${bgItems.join('、')}`;
  }

  return '正在处理…';
}

// ---------------------------------------------------------------------------
// 紧凑环的状态（design D5 / D6）
// ---------------------------------------------------------------------------

export type MemberRingStateKind = 'ok' | 'loading' | 'empty' | 'error' | 'external';

export interface MemberRingState {
  kind: MemberRingStateKind;
  /** 是否画三瓣：只有 ok 且 breakdown 非空才画。 */
  drawSlices: boolean;
  /** 是否画常驻铺底轨道：ok 且有 breakdown 时恒画（三段全 0 也画）。 */
  drawTrack: boolean;
}

/**
 * 快照四态 → 环状态。
 *
 * `loading` / `empty` / `error` 一律只给占位（**不许画一个空环冒充零占用**）；
 * `ok` 且 breakdown 非空才画三瓣，轨道环同时常驻（三段全 0 时只剩它）。
 */
export function memberRingState(
  snapshot: MemberSnapshotState | undefined,
): MemberRingState {
  if (snapshot?.status === 'external') {
    // 外部 harness 成员没有本产品占用环：连占位环都不画。
    return { kind: 'external', drawSlices: false, drawTrack: false };
  }
  if (snapshot === undefined || snapshot.status !== 'ok') {
    return { kind: snapshot?.status ?? 'loading', drawSlices: false, drawTrack: false };
  }
  const breakdown = snapshot.snapshot.breakdown;
  const usable = breakdown !== null && breakdown.windowTokens > 0;
  return { kind: 'ok', drawSlices: usable, drawTrack: usable };
}

// ---------------------------------------------------------------------------
// 环几何（design D6 / D7）
// ---------------------------------------------------------------------------

/**
 * 默认 120 环的留白：`120/2 − 50 = 10`（现状几何的实测比例，不是新魔数）。
 *
 * 紧凑环按 `size / 120` 等比派生 padding 与描边宽，于是两种尺寸的"外径 / 容器边长"
 * 一致（由 `cards.test.ts` 的比例断言守住）。
 */
export const RING_PADDING = 10;

/** 基准容器边长（成员视图里那只完整环）。 */
export const RING_BASE_SIZE = 120;

/** 基准描边宽（紧凑环的描边按同一比例缩放）。 */
export const RING_STROKE_WIDTH = 10;

export interface RingGeometry {
  size: number;
  padding: number;
  strokeWidth: number;
  /** donut 的中心线半径（描边画在它上面）。 */
  radius: number;
  /** 环外径 = 2 × (中心线半径 + 半个描边)。 */
  outerDiameter: number;
}

/** 按容器边长派生 donut 几何：padding / strokeWidth 都 = size × 10 / 120。 */
export function ringGeometry(size: number): RingGeometry {
  const scale = size / RING_BASE_SIZE;
  const padding = RING_PADDING * scale;
  const strokeWidth = RING_STROKE_WIDTH * scale;
  const radius = size / 2 - padding - strokeWidth / 2;
  return {
    size,
    padding,
    strokeWidth,
    radius,
    outerDiameter: 2 * (radius + strokeWidth / 2),
  };
}

// ---------------------------------------------------------------------------
// 齿轮面板（design D5）
// ---------------------------------------------------------------------------

/** 面板字段清单（顺序即渲染顺序；save / remove 是动作，不是输入控件）。 */
export const kMemberPanelFields = [
  'template',
  'toolsSubset',
  'systemPromptAppend',
  'peerNotes',
  'thinkingEffort',
  'effective',
  'save',
  'remove',
] as const;

export type MemberPanelField = (typeof kMemberPanelFields)[number];

export interface MemberPanelControlState {
  /** 已移除成员的齿轮**仍可打开**（历史配置要能核对）。 */
  canOpen: boolean;
  /** 模板 / 工具 / 提示词 / 强度控件是否禁用。 */
  controlsDisabled: boolean;
  /** 保存与移除是否禁用（点击不发写请求）。 */
  saveDisabled: boolean;
  removeDisabled: boolean;
}

export function memberPanelControls(args: { removed: boolean }): MemberPanelControlState {
  return {
    canOpen: true,
    controlsDisabled: args.removed,
    saveDisabled: args.removed,
    removeDisabled: args.removed,
  };
}
