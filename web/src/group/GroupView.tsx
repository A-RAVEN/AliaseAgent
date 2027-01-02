import { useVirtualizer } from '@tanstack/react-virtual';
import { usePrivateHistory } from './usePrivateHistory';
import { mergeLatest } from '../chat/paging';
import { knownProviderOrGatewayError, userErrorMessage } from '../chat/userError';
import { CodexAccount } from '../components/CodexAccount';
import { UsageDetails } from '../components/ContextRing';
import { type Clip } from './videoDraft';
import { VideoPlayer, VideoMode } from '../components/Video';
import { type PendingImage } from '../chat/attachments';
import './GroupView.css';
import { PanelSeparator } from '../components/PanelSeparator';
import { GroupComposerBar } from './GroupComposerBar';
// 群视图（change `agent-group-chat` 任务 8.3~8.7；change `group-chat-layout` 2.1~2.5 布局重构）。
//
// 真实应用里的组屏幕：**两行头部 + `[群聊 | 成员视图]` 双标签**。
//   - 群聊标签：公开时间线 + 发送区（中）+ 成员名单（右；< xl 时是抽屉）；
//   - 成员视图：成员选择器 + 该成员私有过程行 + 真实上下文 + 占用环（分母是该成员自己的窗口）。
// 底部「成员私有分栏」已删除（design D3/D4/D5）。
//
// 组件是**纯展示 + 动作**：数据由 App 注入（它在真实 WS 上拉 group.list /
// message.query / group.view），动作直接走 `group.*` RPC 再让 App 重拉。
import { ReferencePreview } from '../components/ReferencePreview';
import { usePhonePages, useReadingState } from '../layout/phoneNavigation';
import {AudioReply} from '../components/AudioReply';
import { ChatMarkdown } from '../components/ChatMarkdown';
import { AddMemberDialog, AnnouncementEditor, GroupAssemblySettings, GroupSettingsDialog, GroupWorkspaceSettings, MemberToolSubset, projectMemberToolSubset, templateMemberTools } from './GroupEditors';
import { ContextSources, KeepMessage, gatewayMember } from './ContextSources';
import { PromptLayerSources, SavedPrompt } from '../components/PromptLibrary';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Settings } from 'lucide-react';

import type {
  BackgroundJob,
  CoreClient,
  GroupChainResult,
  GroupMemberSummary,
  GroupSummary,
  InstanceOverrides,
  RunningStep,
} from '../protocol';
import type { GroupLane, GroupTimelineItem, MemberSnapshotState } from './model';
import { memberPrivateSegments, type MemberLiveTool } from './memberPrivate';
import {History} from "./History";
import { BriefAnswer, useGroupReading } from './GroupReading';
import { GroupProcessRow, GroupRunningStepsBar, useJobKill, useStepSkip } from './GroupProcessRow';
import { VideoProgress, VideoProcessDetail, useVideoProgress } from './videoProgress';
import { VideoGenerationJobs, GroupVideoHistory } from '../components/VideoGenerationJobs';
import { backgroundJobsOfSend, currentJobs, groupTimelineRows, orphanBackgroundJobs, orphanRunningSteps, runningStepsOfSend, type GroupActivity, type WorkRecord } from './activity';
import { GroupActivityRow } from './GroupActivityRow';
import { GroupCorrectionNotice } from './GroupCorrectionNotice';
import { ThinkingCard } from '../components/ThinkingCard';
import { ToolTurnGroup } from '../components/ToolTurnGroup';
import { DraftStore } from '../chat/drafts';
import type { SendTracker } from '../chat/sendTracker';
import type { ReadToolImage } from '../components/ToolCard';

import {
  chainIsRunning,
  externalEffortOptions,
  formatCompactionLastError,
  kDefaultMaxReactionRounds,
  kMaxMaxReactionRounds,
  kMinMaxReactionRounds,
  kOwnerBadgeText,
  kOwnerMeaningText,
  memberCardOwnerBadge,
  memberEditorMode,
  memberIsExternal,
  ownerControls,
  ownerLabel,
  ownerUpdateParams,
  parseMaxRoundsInput,
  ringDenominator,
  routingNotice,
} from './model';
import {
  groupReactionSummary,
  memberActivityDisplay,
  memberPanelControls,
  type MemberActivityDisplay,
} from './cards';
import {
  initialGroupPanelState,
  selectGroupMember,
  switchGroupTab,
  resolveSelectedMemberId,
  type GroupPanelState,
} from './panel';
import type { AvatarData } from '../components/Avatar';
import { Avatar } from '../components/Avatar';
import { ContextRing, MemberRing } from '../components/ContextRing';
import { FolderPickerDialog } from '../components/FolderPickerDialog';
import { MessageBubble } from '../components/MessageBubble';
import { ImageThumbnail } from '../components/ImageThumbnail';
import { PublicImageMessage } from '../components/GeneratedImage';
import { RealContextView } from '../components/RealContextView';
import { avatarSizes } from '../tokens';
import { workspaceLabel, workspaceSummary } from '../workspace/model';
import {
  pickerStartPath,
  workspaceDirsParams,
  type WorkspaceDirsResult,
} from '../workspace/picker';

type TimelineAnchor = { key: string; offset: number; processKey?: string };

function captureTimelineAnchor(scroller: HTMLElement): TimelineAnchor | null {
  const top = scroller.getBoundingClientRect().top;
  const candidates = Array.from(scroller.querySelectorAll<HTMLElement>('[data-timeline-key]'))
    .filter(element => element.getBoundingClientRect().bottom > top);
  const row = candidates.find(el => el.dataset.seq && el.getBoundingClientRect().top < scroller.getBoundingClientRect().bottom) ?? candidates[0];
  return row?.dataset.timelineKey
    ? { key: row.dataset.timelineKey, processKey:row.dataset.processKey, offset: row.getBoundingClientRect().top - top }
    : null;
}

function restoreTimelineAnchor(scroller: HTMLElement, anchor: TimelineAnchor | null): boolean {
  if (!anchor) return false;
  const rows = Array.from(scroller.querySelectorAll<HTMLElement>('[data-timeline-key]'));
  const original = rows.find(element => element.dataset.timelineKey === anchor.key);
  const row = original ?? (anchor.processKey && rows.find(element => element.dataset.timelineKey === anchor.processKey));
  if (!row) return false;
  scroller.scrollTop += row.getBoundingClientRect().top - scroller.getBoundingClientRect().top - (original ? anchor.offset : 0);
  return true;
}

/** 没传成员头像时的兜底：身份图案（种子 = 成员 id，不阻断渲染）。 */
function fallbackAvatar(seed: string): AvatarData {
  return { dataUrl: null, source: 'identicon', seed };
}

function isImageAttachmentPath(path: string): boolean {
  return /\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(path);
}

function attachmentBasename(path: string): string {
  const parts = path.split(/[\\/]/);
  const base = parts[parts.length - 1] || path;
  return base.replace(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}_/i, '');
}

export const VIRTUAL_TIMELINE_THRESHOLD = 40;

export interface GroupComposerDraft { text: string; speaker: string; pinned?: boolean; images?: PendingImage[]; videos?: string[]; clips?:Record<string,Clip>; plainVideoText?:string; pendingVideoPath?:string; migrated?: boolean }

import { Participants } from './Participants';
import { GroupLinks } from './GroupLinks';
import { focusEditor, type EditorRequest } from '../workspaceEditor';

export interface GroupViewProps {
  editorRequest?: EditorRequest;
  contextTarget?: { memberId: string; sourceRef?:string } | null;
  onContextLocated?: () => void;
  sessions?: import('../protocol').Session[];
  remote?: boolean;
  onNavigate?: (id: string) => Promise<void>;
  sendTracker?: SendTracker;
  sendBlocked?: boolean;
  /** 把已归档群恢复到主列表（change `add-isolated-caller-group-lifecycle` D4 / D6）。 */
  onRestore?: () => void;
  sendProgress?: React.ReactNode;
  sendProgressForMessage?: (seq: number) => React.ReactNode;
  draftStore?: DraftStore<GroupComposerDraft>;
  templateSummaries?: import('../protocol').TemplateSummary[];
  client: CoreClient;
  runningUnknown?: boolean;
  group: GroupSummary;
  members: GroupMemberSummary[];
  timeline: GroupTimelineItem[];
  activities?: GroupActivity[];
  workEvents?: WorkRecord[];
  liveTools?: Record<string, MemberLiveTool>;
  readToolImage?: ReadToolImage;
  lanes: GroupLane[];
  snapshots: Record<string, MemberSnapshotState>;
  templates: string[];
  thinkingEfforts: string[];
  toolNames: string[];
  /**
   * 正在流式的成员 id（App 从 `agent.streaming` 事件按 `memberId` 累出来的，
   * change `group-reactive-mode` D10）。链断线重连后它是空的，但 `group.busy` /
   * `chain.status` 仍在 ⇒ 取消按钮照样可用。
   */
  streamingMembers: string[];
  /** 外部成员首字前的实时准备阶段文案（按 memberId 隔离，非持久化）。 */
  memberPhases?: Record<string, string>;
  /** 当前 / 最近一条链的只读状态（`group.chain`；断线重连后由 App 重拉）。 */
  chain: GroupChainResult | null;
  /**
   * 当前群的运行中成员步（change `improve-member-retry-visibility-and-skip` 阶段 O2）：
   * App 从 `group.step.progress` 实时维护，并在链同步/切群/重连时清理。
   */
  runningSteps?: RunningStep[];
  /**
   * 当前群的在途后台作业（阶段 Q2 / D3）：App 从 `group.job.progress` 实时维护，
   * 并在 `group.chain` 快照/切群/重连时协调。无正文元数据。
   */
  backgroundJobs?: BackgroundJob[];
  /**
   * `group.chain.completed` 事件计数。界面只在**事件**到达时提示一次
   * `round_cap` / `forced_pass`（刷新后不再显示，因为历史里没有这些提示）。
   */
  chainCompletedTick: number;
  /** 还有更早的消息（= 上一页的 prevCursor 非空）。 */
  earlierCursor?: number | null;
  historyRevision?:unknown;
  earlierError?: string;
  hasEarlier: boolean;
  loadingEarlier: boolean;
  /** 当前错误横幅文本（App 的 `error`）；组模式下没有 ChatScreen 承载它。 */
  error?: string | null;
  onLoadEarlier: () => void;
  /** 重拉组数据（`loadGroup` 的返回值 = 成功/失败，供 R.8 的 tick bump 判断）。 */
  onReload: () => Promise<boolean> | void;
  onTemplatesChanged?: () => void;
  /** 只重拉一个成员的快照（成员视图的「重试」，不重载整条时间线）。 */
  onReadMember?: (memberId: string) => Promise<GroupMemberSummary | null>;
  onReloadMemberSnapshot: (memberId: string) => void;
  onError: (message: string) => void;
  /** 成员头像（App 层按「成员 id + 所属模板的 avatar_path」+ 字节缓存算出，D2）。 */
  memberAvatars?: Record<string, AvatarData>;
  /** 用户头像（`profile.avatar_path`，没有则身份图案）。 */
  userAvatar?: AvatarData;
  /** 用户上传附件路径 → data URL（供直聊房/群时间线图片缩略图）。 */
  attachments?: Record<string, string | null>;
}

export function GroupView({
  editorRequest,
  contextTarget, onContextLocated,
  sessions, remote, onNavigate,
  client,
  group, runningUnknown = false,
  members,
  timeline,
  activities,
  workEvents,
  liveTools,
  readToolImage,
  lanes,
  snapshots,
  templates,
  thinkingEfforts,
  toolNames,
  templateSummaries,
  streamingMembers,
  memberPhases = {},
  chain,
  chainCompletedTick,
  runningSteps = [],
  backgroundJobs = [],
  earlierCursor,
  hasEarlier,
  earlierError,
  historyRevision,
  loadingEarlier,
  error,
  onLoadEarlier,
  onReload, onTemplatesChanged,
  sendTracker,
  sendBlocked = false,
  onRestore,
  sendProgress,
  sendProgressForMessage,
  draftStore,
  onReadMember,
  onReloadMemberSnapshot,
  onError,
  memberAvatars = {},
  userAvatar = fallbackAvatar(''),
  attachments = {},
}: GroupViewProps) {
  const navigation = usePhonePages();
  const navigationRef = useRef(navigation);
  navigationRef.current = navigation;
  const phone = navigation?.phone === true;
  /**
   * 已归档群（change `add-isolated-caller-group-lifecycle` D4）：顶部归档横幅 +
   * 禁发/禁写，只保留只读历史与过程查看。核心层对归档态的写入同样拒绝。
   */
  const archived = Boolean(group.archivedAt);
  const isolation = group.workspaceIsolation ?? null;
  const isolationActive = isolation?.state === 'active';
  const isolationReclaimed = isolation?.state === 'reclaimed';
  const writesBlocked = sendBlocked || archived || isolationReclaimed;
  const archiveSource =
    group.archivedByKind === 'caller'
      ? group.createdByCallerName ?? '应用外调用者'
      : '用户';
  const reading = useReadingState(`group:${group.id}`, () => ({
    anchor: null as TimelineAnchor | null,
    follow: true,
    members: new Map<string | null, number>(),
    detailsOffset: 0,
    composerExpanded: false,
    groups: {} as Record<string, boolean>,
    tools: {} as Record<string, boolean>,
    activities: {} as Record<string, boolean>,
  }));
  const display=useGroupReading(client,group.id,()=>{
    if (timelineRef.current) timelinePageAnchor.current=captureTimelineAnchor(timelineRef.current);
  });
  const all=display.mode==='all';
  const draftInput = useRef<HTMLTextAreaElement>(null);
  const attachVideoRef = useRef<(id: string) => void>(() => {});
  const onAttachVideo = useCallback((id: string) => {
    attachVideoRef.current(id);
  }, []);
  const [editor, setEditor] = useState<'member' | 'announcement' | 'settings' | 'retention' | null>(null);
  const [keepId,setKeepId] = useState('');
  const editorTrigger = useRef<HTMLElement | null>(null);
  function openEditor(kind: 'member' | 'announcement' | 'settings' | 'retention', trigger: HTMLElement) {
    editorTrigger.current = trigger;
    if (phone) navigation.open({ name: 'group-editor', enter: () => setEditor(kind), leave: dismissEditor });
    else setEditor(kind);
  }
  function dismissEditor() {
    setJobsOpen(false);
    setVideoFocus(undefined);
    setEditor(null);
    requestAnimationFrame(() => editorTrigger.current?.focus({ preventScroll: true }));
  }
  function closeEditor() {
    if (navigation?.top === 'group-editor') navigation.back('group-editor');
    else dismissEditor();
  }
  const [localDraftStore] = useState(() => new DraftStore<GroupComposerDraft>());
  const groupDraftStore = draftStore ?? localDraftStore;
  const [expandedPrivateGroups, setExpandedPrivateGroups] = useState(reading.groups);
  const [expandedPrivateTools, setExpandedPrivateTools] = useState(reading.tools);
  useLayoutEffect(() => {
    reading.groups = expandedPrivateGroups;
    reading.tools = expandedPrivateTools;
  }, [reading, expandedPrivateGroups, expandedPrivateTools]);
  const jobs = useMemo(() => currentJobs(workEvents ?? []), [workEvents]);
  const loadedSends = new Set(timeline.flatMap(message => message.role === 'user' && message.clientSendId ? [message.clientSendId] : []));
  const [jobsOpen,setJobsOpen] = useState(false);
  const [videoFocus,setVideoFocus] = useState<{id:string; expanded:true}>();
  const historyOpen = editor === 'settings' && jobsOpen;
  const videoRevision = JSON.stringify([chainCompletedTick, chain?.status, timeline.at(-1)?.seq,
    timeline.flatMap(item => item.videoIds ?? []),
    activities?.filter(a => a.toolName.includes('video')).map(a => [a.id,a.status])]);
  const videoSource = loadedSends.size > 0 && (group.hasVideoJobs !== false ||
    activities?.some(a => a.toolName === 'generate_video') || group.busy);
  const hasVideoHistory = !remote && !!group.hasVideoJobs;
  const progress = useVideoProgress(client,group.id,loadedSends,videoRevision,!!remote || !videoSource,historyOpen);
  const videoSends = JSON.stringify([...progress.bySend.keys()]);
  // 活跃成员步与在途后台作业的发送集合（阶段 O2/Q2：无工具调用/纯文本重试时也要挂载过程行）。
  const runningSendIds = JSON.stringify([...new Set([
    ...runningSteps.flatMap(step => step.clientSendId ? [step.clientSendId] : []),
    ...backgroundJobs.flatMap(job => job.clientSendId ? [job.clientSendId] : []),
  ])]);
  const publicRows = useMemo(() => {
    const withVideo = new Set<string>(JSON.parse(videoSends));
    for (const sendId of JSON.parse(runningSendIds) as string[]) withVideo.add(sendId);
    return groupTimelineRows(timeline.map(item => item.role === 'user' && item.clientSendId && withVideo.has(item.clientSendId)
      ? {...item,hasProcess:true} : item), activities ?? [], workEvents, all);
  }, [timeline, activities, workEvents, all, videoSends, runningSendIds]);
  // 审查发现 3：兑底条只接没落在任何实际过程行里的活跃步。过程行不只来自
  // 用户消息：工具或工作事件会在用户消息不在本页时也挂上同发送的过程行，
  // 所以必须按现有过程行去重，否则同一步会同时出现两个入口。
  const processRowSends = new Set(publicRows.flatMap(row =>
    row.kind === 'process' && row.clientSendId ? [row.clientSendId] : []));
  const orphanSteps = orphanRunningSteps(runningSteps, processRowSends);
  // 未落在任何过程行的在途后台作业走同一兑底状态条（阶段 Q2）。
  const orphanJobs = orphanBackgroundJobs(backgroundJobs, processRowSends);
  // 跳过/停止防重入状态提升到群视图，过程行与兑底条共享同一份（审查发现 3）。
  const skipControl = useStepSkip(group.id, client, runningSteps);
  const jobKill = useJobKill(group.id, client, backgroundJobs);

  function openVideoHistory(id:string | undefined, trigger:HTMLElement) {
    setVideoFocus(id ? {id,expanded:true} : undefined);
    setJobsOpen(true);
    if (!editor) openEditor('settings',trigger);
  }
  const [editing, setEditing] = useState<string | null>(null);
  const [readingEditor, setReadingEditor] = useState(false);
  const editorRevision = useRef<string | undefined>(undefined);
  const [subset, setSubset] = useState<Record<string, string[] | undefined>>({});
  const [append, setAppend] = useState<Record<string, string>>({});
  // 群内同伴协作备注覆盖（`overrides.peerNotes`）：留空保存 = 清除覆盖、回退模板值。
  const [peerNotes, setPeerNotes] = useState<Record<string, string>>({});
  // 成员物理写路径白名单（`overrides.writablePaths`）：仅本机可编辑；保存其他覆盖项时必须完整回填，绝不丢失。
  const [writablePathsEnabled, setWritablePathsEnabled] = useState<Record<string, boolean>>({});
  const [writablePathsText, setWritablePathsText] = useState<Record<string, string>>({});
  const [effort, setEffort] = useState<Record<string, string>>({});
  // 齿轮面板里的模板草稿（D5：改模板后保存必须把 templateName 发给核心）。
  const [templateDraft, setTemplateDraft] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  // `group.send` 的**同步阶段**状态（design D10）：收到 `started` 即解除，不等链结束。
  const [sending, setSending] = useState(false);
  // `forced_pass` / `forced_empty` 的可归因提示：只在**本次链结束事件**后存在，
  // 刷新后不再显示（没有对应公开行，design D7）。也不走 turn.failed。
  // 达每组轮数上限的提示（`stopReason = round_cap`；design D10 / D13）。
  const [roundCapNotice, setRoundCapNotice] = useState<string | null>(null);
  // R.15：链 `failed` 的真因（`group.chain.error`）。独立于加载/视图错误横幅，一过性：
  // 下次发送即清（不做常驻告警，也不复用 group-view-error / group-loading-error）。
  const [chainError, setChainError] = useState<string | null>(null);
  const [togglingReactions, setTogglingReactions] = useState(false);
  // 并行反应开关的保存态（`group.update {parallelEnabled}`；链运行中禁用）。
  const [togglingParallel, setTogglingParallel] = useState(false);
  // 统筹群隔离工作区子群开关的保存态（`group.update {workspaceIsolationEnabled}`；仅本机可改）。
  const [togglingIsolation, setTogglingIsolation] = useState(false);
  // 「反应轮数上限」输入框的草稿：`''` = 留空（保存时发 `maxRounds: null`）。
  const [roundCapDraft, setRoundCapDraft] = useState(
    group.maxRounds === null ? '' : String(group.maxRounds),
  );
  const [savingRoundCap, setSavingRoundCap] = useState(false);
  // 群设置里「群共享片段 + 工作区规则」区的未保存改动（折叠打开才挂载子区）。
  const [assemblyDirty, setAssemblyDirty] = useState(false);
  useEffect(() => { if (editor !== 'settings') setAssemblyDirty(false); }, [editor]);
  // 纯 CLI `workspace.show { target: "groupSettings", id }` 直接拉群设置抽屉。
  useEffect(() => {
    const destination = editorRequest?.editor;
    if (!destination || destination.target !== 'groupSettings' || destination.id !== group.id) return;
    if (destination.action === 'close') closeEditor();
    else setEditor('settings');
    editorRequest?.done();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editorRequest, group.id]);
  const [savingOwner, setSavingOwner] = useState(false);
  // 链活动里的群主路由指示（D7）：跟随当前 `group.chain`（断线重连后由 App 重拉）。
  const ownerRoutingText = routingNotice({
    ownerMemberId: group.ownerMemberId,
    routingDecisions: chain?.routingDecisions?.slice(-1).map(route => ({
      ...route, selectedMemberIds: route.selectedMemberIds.filter(id => chain.runningMemberIds?.includes(id)),
    })) ?? null,
    members,
  });
  // 群工作路径栏（change `custom-workspace` D9；返工 12.6 改成文件夹选择对话框）：
  // 「切换」弹框点选目录，不再就地手输。未设置工作区时栏里显示「缺省（应用主目录）」
  // —— 文案常量 `kDefaultWorkspaceLabel` 在 `web/src/workspace/model.ts`（与单聊
  // 标题旁共用同一份，不在组件里另写一份）。
  const [workspacePickerOpen, setWorkspacePickerOpen] = useState(false);
  const openWorkspace = () => {
    if (phone) navigation.open({
      name: 'group-workspace',
      enter: () => setWorkspacePickerOpen(true),
      leave: () => setWorkspacePickerOpen(false),
    });
    else setWorkspacePickerOpen(true);
  };
  // R.8：一次性提示游标的**挂载基线**是挂载时的 tick，不是 0。否则换群重挂后
  // 旧的 `chainCompletedTick`（全局单调）会立刻越过 0，把上一次链的提示重放一遍。
  const lastCompletedTick = useRef(chainCompletedTick);
  // 双标签与成员选择（change `group-chat-layout` D3/D4）：切换只改本地状态。
  const [panelState, setPanelState] = useState<GroupPanelState>(initialGroupPanelState);
  // 窄屏（< xl）成员名单抽屉的开关（D5）。
  const [membersOpen, setMembersOpen] = useState(false);
  const membersPanelRef = useRef<HTMLElement | null>(null);
  const membersToggleRef = useRef<HTMLButtonElement | null>(null);
  // 成员视图激活时链终态提示的未读点（D3）。
  const [chatUnread, setChatUnread] = useState(false);
  const tabRef = useRef(panelState.tab);
  tabRef.current = panelState.tab;
  // 时间线滚动位置的存档：未激活面板用 display:none 隐藏（design D3），而浏览器
  // 在盒子被销毁时会把 scrollTop 归零 —— 切回群聊时按存档恢复（见下方 effect）。
  const timelineRef = useRef<HTMLElement | null>(null);
  const timelineScrollRef = useRef(0);
  const timelineVisitAnchor = useRef(reading.anchor);
  const followTimeline = useRef(reading.follow);
  const previousTimelineTail = useRef<string | undefined>(undefined);
  const [newTimelineRows, setNewTimelineRows] = useState(false);
  const timelinePageAnchor = useRef<TimelineAnchor | null>(null);
  // R.9：成员视图与成员名单的滚动存档（时间线之外的两个滚动容器）。
  const memberViewRef = useRef<HTMLDivElement | null>(null);
  const memberViewScrollRef = useRef(0);
  const membersScrollRef = useRef(reading.detailsOffset);
  const [timelineHasHeight, setTimelineHasHeight] = useState(false);
  const useVirtual =
    (timelineHasHeight || Boolean(timelineRef.current?.clientHeight)) &&
    publicRows.length >= VIRTUAL_TIMELINE_THRESHOLD;
  const timelineSeqSummary = useMemo(() => {
    let first = 0;
    let last = 0;
    let count = 0;
    for (const row of publicRows) {
      if (row.kind === 'message' && typeof row.message.seq === 'number' && row.message.seq > 0) {
        if (first === 0) first = row.message.seq;
        last = row.message.seq;
        count += 1;
      }
    }
    return { first, last, count };
  }, [publicRows]);
  const rowVirtualizer = useVirtualizer({
    count: publicRows.length,
    getScrollElement: () => timelineRef.current,
    estimateSize: () => 96,
    overscan: 8,
    getItemKey: (index) => {
      const row = publicRows[index];
      return row.kind === 'process' ? group.id + row.key : row.key;
    },
    enabled: useVirtual,
  });
  const restoreTimelineAnchorWithVirtual = (scroller: HTMLElement, anchor: TimelineAnchor | null): boolean => {
    if (restoreTimelineAnchor(scroller, anchor)) return true;
    if (!anchor || !useVirtual) return false;
    const targetIndex = publicRows.findIndex(
      (row) => row.key === anchor.key || (anchor.processKey !== undefined && row.key === anchor.processKey),
    );
    if (targetIndex < 0) return false;
    rowVirtualizer.scrollToIndex(targetIndex, { align: 'start' });
    return true;
  };
  useLayoutEffect(() => {
    const el = timelineRef.current;
    const measured = Boolean(el?.clientHeight);
    if (measured !== timelineHasHeight) setTimelineHasHeight(measured);
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      const next = Boolean(el.clientHeight);
      setTimelineHasHeight((prev) => (prev === next ? prev : next));
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [panelState.tab, group.id]);

  const correctionTail = chain?.steps.map(step => [step.memberId, step.stepId, step.attemptId, step.status, step.resolution]);
  const timelineTail = publicRows.length || correctionTail?.length
    ? JSON.stringify([publicRows.at(-1)?.key, correctionTail ?? []]) : undefined;
  useLayoutEffect(() => {
    const previous = previousTimelineTail.current;
    previousTimelineTail.current = timelineTail;
    if (!timelineTail || timelineTail === previous) return;
    if (followTimeline.current) {
      const scroller = timelineRef.current;
      if (scroller?.clientHeight) {
        if (useVirtual && publicRows.length > 0) {
          rowVirtualizer.scrollToIndex(publicRows.length - 1, { align: 'end' });
        }
        scroller.scrollTop = scroller.scrollHeight;
        timelineScrollRef.current = scroller.scrollTop;
      }
    } else if (previous) setNewTimelineRows(true);
  }, [timelineTail]);

  const directExternal = group.directExternal === true;
  const directParticipant =
    group.directParticipant ??
    group.externalParticipants?.find((participant) => participant.sourceKind === 'independent') ??
    null;
  const directRevoked = directExternal && (!directParticipant || directParticipant.revokedAt !== null);
  const directOnline = directExternal && !directRevoked && directParticipant?.online === true;
  const activeMembers = members.filter((member) => member.removedAt === null);
  const keepMembers = activeMembers.filter(gatewayMember);
  const externalOwner = group.externalParticipants?.find(p => p.id === group.ownerMemberId && p.revokedAt === null);
  const owner = externalOwner ?? activeMembers.find(member => member.id === group.ownerMemberId);
  const autoReplyMeaning = !activeMembers.length ? '先添加群成员'
    : !owner ? '请先在群设置中指定群主'
    : activeMembers.length === 1 ? `由 ${activeMembers[0].name} 直接回复`
    : externalOwner ? '外部群主不在本群运行，请选择或 @ 内部成员'
    : !group.reactionsEnabled ? '成员不会主动接话，请选一位成员或在正文中 @ 对方'
    : owner ? `由群主 ${owner.name} 编排，可能无人回复`
    : '由成员自行决定是否回复';
  const chainRunning = chainIsRunning({
    busy: group.busy,
    chainStatus: chain?.status ?? null,
    streamingMembers: streamingMembers.length,
    sending,
  });
  const cancelEnabled = chainRunning && (!!group.busy || chain?.status === 'running' || streamingMembers.length > 0);
  // 群主管理的禁用态（链中禁用；可读原因一并算出来，组件不自己拼文案）。
  const ownerControlState = ownerControls({ chainRunning });

  // 群工作路径栏（change `custom-workspace` D9 / 返工 12.6）：点「切换」弹文件夹选择框
  // （`workspace.listDirs` 列子目录，起点 = 组的设置值；未设置 ⇒ 省略 path，核心用主
  // 目录）。确认走 `group.setWorkspace`，成功后重拉组数据；失败把可归因文本交回框内
  // （框不关、已保存路径不变）。
  const listWorkspaceDirs = async (path: string | null): Promise<WorkspaceDirsResult> =>
    client.request<WorkspaceDirsResult>('workspace.listDirs', workspaceDirsParams(path));

  const applyWorkspace = async (path: string): Promise<string | null> => {
    // 已归档群禁写：Web 界面守卫拦截工作区切换，核心层拦截发送/派工/续跑/子群写入口。
    if (sendBlocked || archived) return '该群已归档，恢复后方可继续操作';
    // 活跃隔离工作区禁止直接换绑（与核心 workspace_isolation_active 拦截一致）；
    // 已回收群允许通过重新绑定解锁恢复写入。
    if (isolationActive) return '该群使用隔离工作区，请先在群设置中安全回收后再重新绑定目录';
    try {
      await client.request('group.setWorkspace', {
        groupId: group.id,
        workspace: path,
      });
    } catch (error) {
      return `保存工作路径失败：${userErrorMessage(error)}`;
    }
    // 写成功才重拉；重拉失败走组级错误横幅（不再把已成功的写说成失败）。
    try {
      await onReload();
    } catch (reloadError) {
      onError(
        `工作路径已切换，但重拉组数据失败：${userErrorMessage(reloadError)}`,
      );
    }
    return null;
  };

  // 上限值随重拉更新（`group.update` 成功后 App 会重拉 group.list）。
  useEffect(() => {
    setRoundCapDraft(group.maxRounds === null ? '' : String(group.maxRounds));
  }, [group.maxRounds]);

  // 成员 id 从成员表消失时回退到默认成员（软删成员仍在表里 ⇒ 保持选中，D4）。
  useEffect(() => {
    setPanelState((previous) => {
      if (previous.memberId === null) return previous;
      const resolved = resolveSelectedMemberId(members, previous.memberId);
      if (resolved === previous.memberId) return previous;
      return { ...previous, memberId: resolved };
    });
  }, [members]);

  // 链结束事件到达：按终态/步骤给一次性提示（刷新后不再显示）。
  useEffect(() => {
    if (chainCompletedTick <= lastCompletedTick.current) return;
    lastCompletedTick.current = chainCompletedTick;
    const steps = chain?.steps ?? [];
    const rejected = steps.filter(
      (step) => step.status === 'forced_pass' || step.status === 'forced_empty',
    );
    const nextForcedNotice =
      rejected.length > 0
        ? rejected.map(step => members.find(m => m.id === step.memberId)?.name ?? '被点名的成员').join('、') + ' 没有回应，可以再次点名。'
        : null;
    const nextRoundCapNotice =
      chain?.stopReason === 'round_cap'
        ? '本轮讨论已结束，可以点名继续。'
        : null;
    setRoundCapNotice(nextRoundCapNotice);
    // 提示产生时用户正在成员视图：群聊标签置未读点，避免提示在隐藏面板里静默丢失。
    if (
      tabRef.current === 'members' &&
      (nextForcedNotice !== null ||
        nextRoundCapNotice !== null ||
        steps.some(step => step.status === 'failed'))
    ) {
      setChatUnread(true);
    }
  }, [chainCompletedTick, chain, members]);

  // R.15：链失败真因跟随当前 `group.chain` —— 只有 failed 且有 error 或封闭故障分类时显示；
  // completed / cancelled / running / idle 一律清掉（旧错不许残留）。
  useEffect(() => {
    // Step cards already identify member failures. Only a separate chain
    // error needs a banner, without raw provider diagnostics.
    const failures = chain?.steps.filter(step => step.status === 'failed') ?? [];
    const hasError = Boolean(chain?.error);
    const hasReasonCode = Boolean(chain?.reasonCode);
    const knownChainError = chain?.status === 'failed'
      ? knownProviderOrGatewayError({
        error: remote ? undefined : chain.error,
        reasonCode: chain.reasonCode,
        provider: chain.provider,
        model: chain.model,
      })
      : null;
    const explained =
      (hasError && failures.some(step => step.error === chain?.error)) ||
      (!hasError && hasReasonCode && failures.some(step =>
        Boolean(step.reasonCode) && step.reasonCode === chain?.reasonCode)) ||
      (chain?.stopReason === 'work_failed' && jobs.some(event => event.state === 'failed' &&
        event.clientSendId && chain.steps.some(step => step.clientSendId === event.clientSendId)));
    setChainError(chain?.status === 'failed' && (hasError || Boolean(knownChainError) || (remote && hasReasonCode)) && !explained
      ? chain.stopReason === 'work_failed'
        ? '有工作未完成，请查看任务记录'
        : knownChainError ?? '本次群聊执行中断'
      : null);
  }, [chain, jobs, remote]);

  const toggleReactions = async (next: boolean) => { if (writesBlocked) return;
    setTogglingReactions(true);
    try {
      await client.request('group.update', {
        groupId: group.id,
        reactionsEnabled: next,
      });
      await onReload();
    } catch (error) {
      onError(`切换自发反应失败：${userErrorMessage(error)}`);
    } finally {
      setTogglingReactions(false);
    }
  };

  // 并行反应开关（change `group-parallel-reactions` D7 / 任务 4.1）：走 `group.update`，
  // 链运行中禁用（链的语义在起链时已拍快照，中途改会让它不可解释）。
  const toggleParallel = async (next: boolean) => {
    if (writesBlocked) return;
    setTogglingParallel(true);
    try {
      await client.request('group.update', {
        groupId: group.id,
        parallelEnabled: next,
      });
      await onReload();
    } catch (error) {
      onError(`切换并行反应失败：${userErrorMessage(error)}`);
    } finally {
      setTogglingParallel(false);
    }
  };

  // 保存上限：留空 ⇒ `maxRounds: null`（恢复默认）；1..100 ⇒ 整数。越界不静默改正。
  const saveRoundCap = async () => {
    if (writesBlocked || savingRoundCap) return;
    const parsed = parseMaxRoundsInput(roundCapDraft);
    if ('error' in parsed) {
      onError(parsed.error);
      return;
    }
    if (parsed.value === group.maxRounds || chainRunning) return;
    setSavingRoundCap(true);
    try {
      await client.request('group.update', {
        groupId: group.id,
        maxRounds: parsed.value,
      });
      await onReload();
    } catch (error) {
      onError(`保存反应轮数上限失败：${userErrorMessage(error)}`);
    } finally {
      setSavingRoundCap(false);
    }
  };

  const cancelChain = async () => {
    try {
      await client.request('agent.cancel', { sessionId: group.id });
      await onReload();
    } catch (error) {
      onError(`取消失败：${userErrorMessage(error)}`);
    }
  };

  const toggleWorkspaceIsolation = async (enabled: boolean) => {
    if (remote || writesBlocked || chainRunning || togglingIsolation) return;
    setTogglingIsolation(true);
    try {
      await client.request('group.update', {
        groupId: group.id,
        workspaceIsolationEnabled: enabled,
      });
      await onReload();
    } catch (error) {
      onError(`更新统筹群隔离开发开关失败：${userErrorMessage(error)}`);
    } finally {
      setTogglingIsolation(false);
    }
  };

  const applyOwner = async (memberId: string) => {
    if (writesBlocked || savingOwner) return;
    setSavingOwner(true);
    try {
      if (externalOwner) await client.request('group.owner.transfer', {
        groupId: group.id, expectedOwnerMemberId: owner?.id, participantId: memberId,
      });
      else await client.request('group.update', ownerUpdateParams(group.id, memberId));
      await onReload();
    } catch (error) {
      onError(`设置群主失败：${userErrorMessage(error)}`);
    } finally {
      setSavingOwner(false);
    }
  };

  const beginEdit = async (shown: GroupMemberSummary) => {
    let member = shown;
    if (onReadMember) {
      setReadingEditor(true);
      try {
        const current = await onReadMember(shown.id);
        if (!current) return;
        if (current.removedAt !== null && shown.removedAt === null) {
          await onReload();
          onError('成员已被移除，请重新打开成员设置');
          return;
        }
        member = current;
      } catch (error) {
        onError(`读取成员设置失败：${userErrorMessage(error)}`);
        return;
      } finally {
        setReadingEditor(false);
      }
    }
    editorRevision.current = member.configRevision;
    setEditing(member.id);
    setSubset((previous) => ({
      ...previous,
      [member.id]: member.overrides?.toolsSubset ?? undefined,
    }));
    setAppend((previous) => ({
      ...previous,
      [member.id]: member.overrides?.systemPromptAppend ?? '',
    }));
    setPeerNotes((previous) => ({
      ...previous,
      [member.id]: member.overrides?.peerNotes ?? '',
    }));
    const existingWritable = Array.isArray(member.overrides?.writablePaths)
      ? member.overrides.writablePaths
      : null;
    setWritablePathsEnabled((previous) => ({
      ...previous,
      [member.id]: existingWritable !== null,
    }));
    setWritablePathsText((previous) => ({
      ...previous,
      [member.id]: existingWritable ? existingWritable.join(', ') : '',
    }));
    setEffort((previous) => ({
      ...previous,
      [member.id]: member.overrides?.thinkingEffort ?? 'inherit',
    }));
    setTemplateDraft((previous) => ({
      ...previous,
      [member.id]: member.template,
    }));
  };

  const saveOverrides = async (member: GroupMemberSummary) => {
    if (writesBlocked) return;
    // 已移除成员的面板是只读的：保存不发任何写请求（D5）。
    if (member.removedAt !== null) return;
    const overrides: InstanceOverrides = {};
    const selectedTemplate = templateDraft[member.id] ?? member.template;
    const tools = templateMemberTools(templateSummaries, selectedTemplate, toolNames);
    if (tools === undefined && selectedTemplate !== member.template && subset[member.id] !== undefined) {
      onError('无法读取目标模板的工具清单，请刷新后重试');
      return;
    }
    const projected = projectMemberToolSubset(tools, subset[member.id]);
    if (projected !== undefined) overrides.toolsSubset = projected;
    overrides.systemPromptAppend = append[member.id] ?? '';
    // 空串清除群内覆盖（不保留空键）并回退模板 `peer_notes`。
    overrides.peerNotes = peerNotes[member.id] ?? '';
    // 物理写路径白名单（`writablePaths`）：移动端只读原样回填，本机按显式开关回填，
    // 确保编辑其他覆盖字段（如 peerNotes/思考强度）时绝不丢失写路径白名单。
    if (remote) {
      if (Array.isArray(member.overrides?.writablePaths)) {
        overrides.writablePaths = [...member.overrides.writablePaths];
      }
    } else if (writablePathsEnabled[member.id]) {
      const parsed = (writablePathsText[member.id] ?? '')
        .split(/[\n,]/)
        .map((item) => item.trim())
        .filter((item) => item.length > 0);
      overrides.writablePaths = parsed;
    }
    const effortValue = effort[member.id] ?? 'inherit';
    const target = templateSummaries?.find(t => t.name === selectedTemplate);
    if (effortValue !== 'inherit') {
      if ((effortValue === '' && target?.providerKind && target.providerKind !== 'gateway') ||
          (effortValue && target?.supportedEfforts && !target.supportedEfforts.includes(effortValue))) {
        onError('当前模型不支持该推理选项，请改为跟随模板或重新选择');
        return;
      }
      overrides.thinkingEffort = effortValue;
    }
    setBusy(true);
    try {
      const result = await client.request<{ configRevision?: string }>('group.member.update', {
        groupId: group.id,
        memberId: member.id,
        // 面板里换模板也要真的提交（只改本地状态会让下拉成摆设，D5）。
        templateName: selectedTemplate,
        overrides,
        ...(editorRevision.current === undefined ? {} : { expectedRevision: editorRevision.current }),
      });
      editorRevision.current = result?.configRevision ?? editorRevision.current;
      // **保存后不自动收起面板**：用户要能立刻看到新的生效工具与思考强度（既有 8.4 也依赖）。
      await onReload();
    } catch (error) {
      onError(`保存覆盖层失败：${userErrorMessage(error)}`);
    } finally {
      setBusy(false);
    }
  };

  const removeMember = async (member: GroupMemberSummary) => {
    // 已移除成员的面板只读：移除按钮标 aria-disabled 且点击不发请求（D5）。
    if (writesBlocked) return;
    if (member.removedAt !== null) return;
    if (group.ownerMemberId === member.id || !owner) return;
    setBusy(true);
    try {
      await client.request('group.member.remove', {
        groupId: group.id,
        memberId: member.id,
      });
      await onReload();
    } catch (error) {
      onError(`移除成员失败：${userErrorMessage(error)}`);
    } finally {
      setBusy(false);
    }
  };

  const solo = activeMembers.length === 1 ? activeMembers[0] : undefined;
  const onBeforeSend = useCallback(() => {
    setRoundCapNotice(null);
    // R.15：失败真因是一过性的，下次发送即清（若这次链也失败，会拿到新的 error）。
    setChainError(null);
  }, []);
  const handleToggleComposerExpanded = useCallback((expanded: boolean) => {
    const scroller = timelineRef.current;
    const anchor = scroller ? captureTimelineAnchor(scroller) : null;
    reading.composerExpanded = expanded;
    requestAnimationFrame(() => {
      if (!scroller) return;
      if (followTimeline.current) scroller.scrollTop = scroller.scrollHeight;
      else restoreTimelineAnchorWithVirtual(scroller, anchor);
    });
  }, [reading, useVirtual, publicRows, rowVirtualizer]);

  /** 关抽屉并把焦点还给触发按钮（背景 / 关闭按钮 / Escape 三条路径共用）。 */
  const closeMembersDrawer = () => {
    if (navigation?.top === 'group-details') {
      navigation.back('group-details');
      return;
    }
    // R.9：关抽屉前存成员名单的滚动位置（再打开时恢复）。
    membersScrollRef.current = membersPanelRef.current?.scrollTop ?? 0;
    setMembersOpen(false);
    membersToggleRef.current?.focus();
  };
  const openDetails = () => {
    navigation?.open({
      name: 'group-details',
      enter: () => setMembersOpen(true),
      leave: () => {
        membersScrollRef.current = membersPanelRef.current?.scrollTop ?? 0;
        setMembersOpen(false);
        requestAnimationFrame(() => membersToggleRef.current?.focus({ preventScroll: true }));
      },
    });
  };

  // R.5：断点监听 —— Tailwind v4 的 xl 是 80rem；跨到 xl 时收起抽屉（否则打开态
  // 会留下关不掉的 absolute 浮层）。监听器必须在卸载时移除（换群重挂 / StrictMode）。
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return undefined;
    const query = window.matchMedia('(min-width: 80rem)');
    const onChange = () => {
      // 只在跨到 xl 时收抽屉；缩回窄屏时保持关闭（不自行重开）。
      if (query.matches && navigationRef.current?.top !== 'group-details') setMembersOpen(false);
    };
    query.addEventListener('change', onChange);
    return () => query.removeEventListener('change', onChange);
  }, []);

  // R.5：抽屉打开时的对话框语义：焦点进入抽屉、Escape 关闭并回到触发按钮。
  useEffect(() => {
    if (!membersOpen || phone) return undefined;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      closeMembersDrawer();
    };
    document.addEventListener('keydown', onKeyDown);
    membersPanelRef.current?.focus();
    return () => document.removeEventListener('keydown', onKeyDown);
    // `closeMembersDrawer` 每帧重建，但它只读写 ref / setter；跟随 membersOpen 订阅即可。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [membersOpen, phone]);

  const tab = panelState.tab;
  const selectedMemberId = panelState.memberId;
  const memberScroll = useRef(reading.members);
  const openMember = (memberId: string, trigger: HTMLElement) => {
    const previous = panelState;
    const saveMemberScroll = (id: string | null) => {
      memberScroll.current.set(id, memberViewRef.current?.scrollTop ?? 0);
    };
    const restoreMemberScroll = (id: string | null) => {
      requestAnimationFrame(() => {
        if (memberViewRef.current) memberViewRef.current.scrollTop = memberScroll.current.get(id) ?? 0;
      });
    };
    navigation?.open({
      name: 'group-member',
      enter: () => {
        if (previous.tab === 'chat') {
          const scroller = timelineRef.current;
          timelineScrollRef.current = scroller?.scrollTop ?? 0;
          if (scroller && !followTimeline.current) timelineVisitAnchor.current = captureTimelineAnchor(scroller);
          if (membersOpen) membersScrollRef.current = membersPanelRef.current?.scrollTop ?? 0;
        } else saveMemberScroll(previous.memberId);
        setPanelState(selectGroupMember({ ...previous, tab: 'members' }, memberId, members));
        restoreMemberScroll(memberId);
        requestAnimationFrame(() => memberViewRef.current?.focus({ preventScroll: true }));
      },
      leave: () => {
        saveMemberScroll(memberId);
        setPanelState(previous);
        if (previous.tab === 'members') restoreMemberScroll(previous.memberId);
        requestAnimationFrame(() => trigger.focus({ preventScroll: true }));
      },
    });
  };
  const selectedMember =
    members.find((member) => member.id === selectedMemberId) ?? null;
  const activeChainRunningMemberIds = useMemo(
    () =>
      chain?.status === 'running' || chain?.status === 'queued'
        ? chain.runningMemberIds ?? []
        : [],
    [chain?.status, chain?.runningMemberIds],
  );
  const activeRunningSteps = runningSteps;
  const activeBackgroundJobs = useMemo(
    () => backgroundJobs.filter((job) => job.terminal !== true),
    [backgroundJobs],
  );
  const runningStepMemberIds = useMemo(
    () => activeRunningSteps.map((step) => step.memberId),
    [activeRunningSteps],
  );
  const showReactionIndicator =
    chainRunning || activeRunningSteps.length > 0 || activeBackgroundJobs.length > 0;
  const memberActivityById = useMemo(() => {
    const map = new Map<string, MemberActivityDisplay>();
    const parallelRunningIds = group.parallelEnabled ? group.runningMemberIds : undefined;
    for (const member of members) {
      map.set(
        member.id,
        memberActivityDisplay({
          memberId: member.id,
          streamingMembers,
          runningMemberId: group.runningMemberId,
          runningMemberIds: parallelRunningIds,
          runningStepMemberIds,
          chainRunningMemberIds: activeChainRunningMemberIds,
          backgroundJobs: activeBackgroundJobs,
          memberPhases,
          runningUnknown,
        }),
      );
    }
    return map;
  }, [
    members,
    streamingMembers,
    group.runningMemberId,
    group.parallelEnabled,
    group.runningMemberIds,
    runningStepMemberIds,
    activeChainRunningMemberIds,
    activeBackgroundJobs,
    memberPhases,
    runningUnknown,
  ]);
  const openMemberFromStatus = (memberId: string, trigger: HTMLElement) => {
    if (phone) {
      openMember(memberId, trigger);
    } else {
      timelineScrollRef.current = timelineRef.current?.scrollTop ?? 0;
      setPanelState(previous => selectGroupMember({ ...previous, tab: 'members' }, memberId, members));
    }
  };
  const [sourceTarget, setSourceTarget]=useState<typeof contextTarget>(null);
  const contextSection = useRef<HTMLElement>(null);
  const lastTarget = useRef<typeof contextTarget>(null);
  useEffect(() => {
    if (!contextTarget || !members.some(m => m.id === contextTarget.memberId)) return;
    if (lastTarget.current !== contextTarget) {
      lastTarget.current = contextTarget;
      setSourceTarget(contextTarget.sourceRef ? contextTarget : null);
      openMemberFromStatus(contextTarget.memberId, timelineRef.current ?? document.body);
    }
    if (tab !== 'members' || selectedMemberId !== contextTarget.memberId) return;
    const frame = requestAnimationFrame(() => {
      contextSection.current?.scrollIntoView?.({ block: 'start' });
      onContextLocated?.();
    });
    return () => cancelAnimationFrame(frame);
  }, [contextTarget, members, tab, selectedMemberId, onContextLocated]);
  const correctionNotices = (chain?.steps ?? [])
    .map((step, index) => {
      if (tab === 'members' && step.memberId !== selectedMemberId) return null;
      if (tab === 'chat') {
        if (step.status === 'forced_pass' || step.status === 'forced_empty') {
          return <p key={step.attemptId ?? index} className="my-1 text-xs text-warn" data-testid="forced-notice">
            {members.find(m => m.id === step.memberId)?.name ?? '被点名的成员'} 没有回应，可以再次点名。
          </p>;
        }
        // 已由用户跳过（阶段 O2）：默认聊天视图放行，由 GroupCorrectionNotice 中性展示。
        if (step.reasonCode === 'user_skipped') {
          // 不归入“已完成回复”过滤，下面直接交给 GroupCorrectionNotice 展示。
        } else {
          // Completed replies are already in the conversation.
          if (step.status !== 'failed' && !step.canRetry && !step.canEnd) return null;
          if (!step.canRetry && !step.canEnd && step.source !== 'job-settled' && step.stepId && step.clientSendId) {
            const claims = workEvents?.filter(e => e.clientSendId === step.clientSendId &&
              e.stepId === step.stepId && e.action === 'claim');
            if (claims?.length && claims.every(claim => jobs.some(job =>
              job.workId === claim.workId && job.state === 'done'))) return null;
          }
          if (step.resolution === 'retrying' || (step.stepId && chain?.steps.slice(index + 1).some(next =>
            next.stepId === step.stepId && next.requestId === step.requestId))) return null;
        }
      }
      const member = members.find(member => member.id === step.memberId);
      return <GroupCorrectionNotice
        key={JSON.stringify([chain?.groupId, step.stepId ?? index, step.attemptId])}
        step={step} member={member} groupId={chain?.groupId ?? group.id} client={client}
        memberView={!remote && tab === 'members'} remote={remote} offline={writesBlocked} refresh={onReload}
        openMember={tab === 'chat' && member ? trigger => openMemberFromStatus(member.id, trigger) : undefined} />;
    });
  const noticesBySend = new Map<string, typeof correctionNotices>();
  correctionNotices.forEach((notice, index) => {
    if (!notice || tab !== 'chat') return;
    const send = chain?.steps[index].clientSendId;
    const key = send && loadedSends.has(send) ? send : '';
    const items = noticesBySend.get(key) ?? [];
    items.push(notice);
    noticesBySend.set(key, items);
  });
  const runningNotices = members
    .filter((member) => {
      const activity = memberActivityById.get(member.id);
      return activity?.state === 'running' && (tab === 'chat' || member.id === selectedMemberId);
    })
    .map((member) => {
      const activity = memberActivityById.get(member.id)!;
      return (
        <p
          key={member.id}
          role="status"
          data-activity={activity.kind}
          className={
            activity.kind === 'background'
              ? 'my-2 inline-flex items-center gap-1 text-xs text-accent'
              : 'my-2 inline-flex items-center gap-1 text-xs text-ok'
          }
        >
          <span
            aria-hidden="true"
            className="status-spinner-running inline-block h-3 w-3 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent"
          />
          <span>
            {member.name} · {activity.label}
          </span>
        </p>
      );
    });
  const selectedLane =
    selectedMemberId === null
      ? null
      : lanes.find((lane) => lane.memberId === selectedMemberId) ?? null;
  const revealTool=editorRequest?.editor.target==='groupTool' && editorRequest.editor.id===group.id ? editorRequest.editor : undefined;
  const [pinnedTool,setPinnedTool]=useState<typeof revealTool>();
  const toolSection=useRef<HTMLDetailsElement>(null);
  const privatePage=usePrivateHistory(client,group.id,tab==='members'?selectedMemberId:null,
    pinnedTool?.memberId===selectedMemberId && pinnedTool?.id===group.id ? pinnedTool?.messageSeq:undefined,
    historyRevision);
  const privateSegments = panelState.tab === 'members' && selectedMember
    ? memberPrivateSegments(
        mergeLatest(privatePage.rows,selectedLane?.messages ?? []) as import("../protocol").Message[],
        group.id,
        Object.values(liveTools ?? {}).filter(({ tool }) => tool.memberId === selectedMember.id),
        (activities ?? []).filter((activity) => activity.memberId === selectedMember.id),
      )
    : [];
  useEffect(()=>{
    if(!revealTool || !editorRequest)return;
    if(revealTool!==pinnedTool){
      setPinnedTool(revealTool);
      openMemberFromStatus(revealTool.memberId,timelineRef.current??document.body);
      return;
    }
    if(tab!=='members' || selectedMemberId!==revealTool.memberId || privatePage.busy)return;
    if(privatePage.error){onError(userErrorMessage(privatePage.error));editorRequest.done();return;}
    const match=privateSegments.find(s=>s.tools.some(t=>t.id===revealTool.toolCallId && t.messageSeq===revealTool.messageSeq));
    const section=toolSection.current;
    if(!match || !section)return;
    section.open=true;
    const turnKey=JSON.stringify([selectedMemberId,match.runId??match.key]);
    const groupKey=JSON.stringify([turnKey,revealTool.toolCallId]);
    const toolKey=turnKey+':'+revealTool.toolCallId;
    if(!expandedPrivateGroups[groupKey])setExpandedPrivateGroups(prev=>({...prev,[groupKey]:true}));
    if(!expandedPrivateTools[toolKey])setExpandedPrivateTools(prev=>({...prev,[toolKey]:true}));
    const locate=()=>{
      const card=[...section.querySelectorAll<HTMLElement>('[data-tool-id]')].find(node=>node.dataset.toolId===revealTool.toolCallId &&
        node.dataset.messageSeq===String(revealTool.messageSeq));
      if(!card || !card.dataset.resultLength) return false;
      card.scrollIntoView?.({block:'start'});
      editorRequest.done();
      return true;
    };
    if(locate())return;
    const observer=new MutationObserver(()=>{if(locate())observer.disconnect()});
    observer.observe(section,{childList:true,subtree:true,attributes:true,attributeFilter:['data-result-length']});
    return ()=>observer.disconnect();
  },[editorRequest,selectedMemberId,tab,privatePage.rows,privatePage.busy,pinnedTool,expandedPrivateGroups,expandedPrivateTools]);
  const memberIds = new Set(members.map((member) => member.id));
  const unknownLanes = lanes.filter((lane) => !memberIds.has(lane.memberId));
  const snapshotState =
    selectedMemberId === null ? undefined : snapshots[selectedMemberId];

  // 头部反应指示：统一汇总模型活跃成员与未终态后台作业成员（纯函数收口到 cards.ts）。
  const reactionText = groupReactionSummary({
    members,
    streamingMembers,
    runningSteps: activeRunningSteps,
    chainStatus: chain?.status ?? null,
    chainRunningMemberIds: activeChainRunningMemberIds,
    runningMemberIds: group.runningMemberIds,
    runningMemberId: group.runningMemberId,
    backgroundJobs: activeBackgroundJobs,
    memberPhases,
  });

  const switchTab = (nextTab: 'chat' | 'members') => {
    if (panelState.tab === 'chat' && nextTab === 'members') {
      timelineScrollRef.current = timelineRef.current?.scrollTop ?? 0;
      // 离开群聊标签会隐藏成员名单（< xl 抽屉 / xl 静态列都在面板内）：先存一份。
      membersScrollRef.current = membersPanelRef.current?.scrollTop ?? 0;
    }
    if (panelState.tab === 'members' && nextTab === 'chat') {
      memberViewScrollRef.current = memberViewRef.current?.scrollTop ?? 0;
    }
    setPanelState((previous) => switchGroupTab(previous, nextTab, members));
    // R.3：切标签一律收起窄屏抽屉 —— 否则切回群聊时它自行重开，且背景/按钮状态说谎。
    setMembersOpen(false);
    if (nextTab === 'chat') setChatUnread(false);
  };
  const changingDisplay = useRef<EditorRequest | null>(null);
  const lastProcessPage = useRef<{ request: EditorRequest; first?: number | null } | null>(null);
  const request = editorRequest?.editor.target === 'groupComposer' ? editorRequest.editor : undefined;
  const revealSend = request?.clientSendId;
  const [jump, setJump] = useState<{seq:number;display?:'default'|'brief'|'all'}>();
  const waitingForMode=!!jump?.display && display.mode!==jump.display;
  const [located,setLocated]=useState<{seq:number}>();
  useLayoutEffect(()=>{if(jump)setLocated(jump)},[jump]);
  const jumpTarget = timeline.find(m => m.seq === jump?.seq);
  const jumpSend = !waitingForMode && !all && jumpTarget?.presentation?.position === 'process' ? jumpTarget.presentation.clientSendId : undefined;
  useEffect(() => {
    const scroll=timelineRef.current;
    if (!jump || !scroll || tab !== 'chat' || membersOpen || loadingEarlier) return;
    // Wait for the requested layout. A folded row and the all-messages row
    // share the same sequence but occupy different scroll positions.
    if (waitingForMode) {
      if (display.error) setJump(undefined);
      return;
    }
    if (!jumpTarget) {
      if (hasEarlier && earlierCursor && jump.seq<earlierCursor) ensureHistory(jump.seq);
      else {setJump(undefined);onError('当前记录中找不到这条消息');}
      return;
    }
    let frame=0;
    let scrolledVirtual=false;
    const locate=()=>{
      cancelAnimationFrame(frame);
      frame=requestAnimationFrame(()=>{
        const node=scroll.querySelector<HTMLElement>('[data-seq="'+jump.seq+'"]');
        if(!node){
          if(useVirtual && !scrolledVirtual){
            const targetIndex=publicRows.findIndex(row=>
              (row.kind==='message' && row.message.seq===jump.seq) ||
              (jumpSend!==undefined && row.kind==='process' && row.clientSendId===jumpSend));
            if(targetIndex>=0){
              scrolledVirtual=true;
              timelinePageAnchor.current=null;
              followTimeline.current=false;
              rowVirtualizer.scrollToIndex(targetIndex,{align:'center'});
            }
          }
          return;
        }
        if(scroll.querySelector('[data-testid="group-process"][aria-busy=true]'))return;
        timelinePageAnchor.current=null;
        followTimeline.current=false;
        node.scrollIntoView?.({block:'center',behavior:'instant'});
        // Expanded process rows can move a message by several viewports.
        // Check the actual timeline after the browser applies scroll anchoring.
        frame=requestAnimationFrame(()=>{
          if(!node.isConnected)return;
          const box=node.getBoundingClientRect(), viewport=scroll.getBoundingClientRect();
          if(viewport.height>0 && (box.top>=viewport.bottom || box.bottom<=viewport.top)){
            scroll.scrollTop+=box.top-viewport.top-Math.max(0,(viewport.height-box.height)/2);
          }
          timelineScrollRef.current=scroll.scrollTop;
          reading.anchor=captureTimelineAnchor(scroll);
          setJump(undefined);
        });
      });
    };
    const watch=new MutationObserver(locate);
    watch.observe(scroll,{childList:true,subtree:true,attributes:true,attributeFilter:['aria-busy']});
    locate();
    return ()=>{watch.disconnect();cancelAnimationFrame(frame)};
  }, [jump,waitingForMode,display.error,tab,membersOpen,publicRows,loadingEarlier,earlierCursor,hasEarlier]);
  useEffect(() => {
    const target = editorRequest?.editor;
    if(editorRequest && target?.target==='groupParticipant' && target.id===group.id){
      if(tab!=='chat') switchTab('chat');
      setMembersOpen(true);
      return;
    }
    if (editorRequest && target?.target==='groupSettings' && target.id===group.id) {
      if (target.action==='close') {
        if(editor==='settings' && roundCapDraft===String(group.maxRounds ?? '')) closeEditor();
      } else if (!editor) openEditor('settings', draftInput.current ?? document.body);
      editorRequest.done();
      return;
    }
    if (editorRequest && target?.target === 'videoGeneration') {
      if (target.groupId !== group.id) return;
      if (tab !== 'chat' || membersOpen) {
        switchTab('chat');
        setMembersOpen(false);
        return;
      }
      if (remote) { editorRequest.done(); return; }
      if (target.jobId && videoSource && !progress.loaded && !historyOpen) return;
      const original = target.jobId && [...progress.bySend.values()].find(job => job.id === target.jobId);
      if (original && publicRows.some(row => row.kind === 'process' && row.clientSendId === original.clientSendId)) {
        if (editor === 'settings') closeEditor();
        setVideoFocus({id:original.id, expanded:true});
      } else {
        openVideoHistory(target.jobId, draftInput.current ?? document.body);
      }
      editorRequest.done();
      return;
    }
    if (!editorRequest || !target || target.id !== group.id ||
        (target.target !== 'groupInvite' && target.target !== 'groupComposer')) return;
    if (tab !== 'chat' || membersOpen) {
      switchTab('chat');
      return;
    }
    if (target.target === 'groupInvite' && !editor) {
      openEditor('member', draftInput.current ?? document.body);
      return;
    }
    if(request?.display && request.messageSeq && display.mode!==request.display){
      if(changingDisplay.current!==editorRequest){
        changingDisplay.current=editorRequest;
        display.change(request.display,true);
      } else if(display.error || !client.onReading && request.display==='brief'){
        editorRequest.done();
      }
      return;
    }
    if (revealSend) {
      setVideoFocus(undefined);
      if (loadingEarlier) return;
      if (request?.messageSeq ? !timeline.some(m => m.seq === request.messageSeq && (m.presentation?.clientSendId === revealSend || m.presentation?.answeredClientSendId===revealSend))
        : !publicRows.some(row => row.kind === 'process' && row.clientSendId === revealSend)) {
        const first = earlierCursor;
        if (hasEarlier && (lastProcessPage.current?.request !== editorRequest || lastProcessPage.current.first !== first)) {
          lastProcessPage.current = { request: editorRequest, first };
          onLoadEarlier();
          return;
        }
        onError('当前记录中没有找到这次提问的过程');
        editorRequest.done();return;
      } else {
        if (useVirtual) {
          const processIndex = publicRows.findIndex(
            (row) => row.kind === 'process' && row.clientSendId === revealSend,
          );
          if (processIndex >= 0) rowVirtualizer.scrollToIndex(processIndex, { align: 'center' });
        }
        if (request?.messageSeq) setJump({seq:request.messageSeq,display:request.display});
      }
    } else if (!request?.display) focusEditor(target);
    if(request?.display && changingDisplay.current!==editorRequest) display.change(request.display,true);
    changingDisplay.current=null;
    if(request?.messageSeq)timelinePageAnchor.current=null;
    editorRequest.done();
  }, [editorRequest, group.id, editor, tab, membersOpen, progress.loaded, revealSend, display.mode,display.error,loadingEarlier, hasEarlier, earlierCursor, publicRows, onLoadEarlier, onError]);
  useLayoutEffect(() => {
    const route = navigationRef.current;
    if (!route || phone || tab !== 'members') return;
    return route.registerDesktopLayer({
      name: 'group-member',
      enter: () => switchTab('members'),
      leave: () => switchTab('chat'),
    }, 10);
  }, [phone, tab, selectedMemberId]);

  // 切回群聊后恢复时间线滚动位置（display:none 期间 scrollTop 会被重置）。
  useLayoutEffect(() => {
    if (tab !== 'chat') return;
    const scroller = timelineRef.current;
    if (!scroller) return;
    const anchor = timelineVisitAnchor.current;
    timelineVisitAnchor.current = null;
    if (!restoreTimelineAnchorWithVirtual(scroller, anchor) && scroller.scrollTop !== timelineScrollRef.current) {
      scroller.scrollTop = phone && followTimeline.current ? scroller.scrollHeight : timelineScrollRef.current;
    }
  }, [tab, phone]);

  // R.9：成员视图 / 成员名单的滚动恢复必须在容器**可见后**写回（同一 tick 写入会被
  // display:none 忽略或清掉）。
  useEffect(() => {
    if (tab !== 'members') return;
    const view = memberViewRef.current;
    if (view !== null && view.scrollTop !== memberViewScrollRef.current) {
      view.scrollTop = memberViewScrollRef.current;
    }
  }, [tab]);

  useEffect(() => {
    if (tab !== 'chat') return;
    const panel = membersPanelRef.current;
    if (panel !== null && panel.scrollTop !== membersScrollRef.current) {
      panel.scrollTop = membersScrollRef.current;
    }
  }, [tab]);

  useEffect(() => {
    if (!membersOpen) return;
    const panel = membersPanelRef.current;
    if (panel !== null) {
      panel.scrollTop = membersScrollRef.current;
      if (phone) panel.focus({ preventScroll: true });
    }
  }, [membersOpen, phone]);

  const historyTarget = useRef<{group:string; seq:number; cursor?:number|null} | null>(null);
  const ensureHistory = (seq:number,retry=false) => {
    if (earlierError || !hasEarlier || !earlierCursor || seq >= earlierCursor || loadingEarlier || !Number.isSafeInteger(seq)) return;
    if (!retry && historyTarget.current?.group === group.id && historyTarget.current.cursor === earlierCursor) return;
    historyTarget.current = {group:group.id, seq, cursor:earlierCursor};
    loadEarlierFromTimeline();
  };
  useEffect(() => {
    if (all) {
      const earliest = timeline.reduce((lo,m)=>Math.min(lo,m.presentation?.firstFolded ?? Infinity), Infinity);
      ensureHistory(earliest);
    }
  }, [all,timeline,earlierCursor,loadingEarlier,hasEarlier]);
  const requestedCursor = useRef<number|null>(null);
  useLayoutEffect(()=>{requestedCursor.current=null;},[group.id]);
  const maybeLoadEarlier = (scroller:HTMLElement, scrolling=false) => {
    if (!hasEarlier || earlierError || loadingEarlier || tab!=='chat' || !scroller.clientHeight ||
        requestedCursor.current===earlierCursor || jump || (phone && membersOpen)) return;
    const short=scroller.scrollHeight<=scroller.clientHeight+1;
    const sparse=publicRows.filter(r=>r.kind==='message').length<30 && timeline.length>=30;
    if (!short && !sparse && !(scrolling && scroller.scrollTop<=scroller.clientHeight/3)) return;
    requestedCursor.current=earlierCursor ?? null;
    loadEarlierFromTimeline();
  };
  useEffect(()=>{
    const el=timelineRef.current;
    if(!el || tab!=='chat')return;
    maybeLoadEarlier(el);
    if(typeof ResizeObserver==='undefined')return;
    const observer=new ResizeObserver(()=>maybeLoadEarlier(el));
    observer.observe(el);
    return ()=>observer.disconnect();
  },[tab,group.id,all,publicRows,earlierCursor,hasEarlier,earlierError,loadingEarlier,membersOpen,jump]);
  const loadEarlierFromTimeline = () => {
    const scroller = timelineRef.current;
    if (scroller && !jump && scroller.scrollHeight>scroller.clientHeight) timelinePageAnchor.current = captureTimelineAnchor(scroller);
    onLoadEarlier();
  };

  useLayoutEffect(() => {
    const anchor = timelinePageAnchor.current;
    const scroller = timelineRef.current;
    if (loadingEarlier || tab !== 'chat' || !anchor || !scroller) return;
    timelinePageAnchor.current = null;
    if (restoreTimelineAnchorWithVirtual(scroller, anchor)) {
      timelineScrollRef.current = scroller.scrollTop;
    }
  }, [loadingEarlier, publicRows, tab]);

  useEffect(() => {
    const scroller = timelineRef.current;
    if (!phone || tab !== 'chat' || membersOpen || !scroller || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      if (followTimeline.current) scroller.scrollTop = scroller.scrollHeight;
      else restoreTimelineAnchorWithVirtual(scroller, reading.anchor);
    });
    observer.observe(scroller);
    return () => observer.disconnect();
  }, [phone, tab, membersOpen, reading]);

  function renderMessage(item:GroupTimelineItem, key:string) {
    const issue = item.dispatchIssue ?? (item.role === 'user' && item.clientSendId && chain?.groupId === group.id
      ? chain.steps.find(s=>s.clientSendId===item.clientSendId && s.dispatchIssue)?.dispatchIssue : undefined);
    const video = item.role === 'user' && item.clientSendId && progress.bySend.get(item.clientSendId);
    const author = item.author;
    if (author === null && item.role === 'assistant') {
      return (
        <li key={key} data-timeline-key={key} data-testid="timeline-item"
          data-seq={item.seq ?? ''} data-bubble-side="system">
          <div data-testid="timeline-system-message"
            className="mx-auto w-fit max-w-full rounded-card border border-line px-3 py-2 text-sm">
            <div className="text-xs text-muted">系统通知</div>
            <div className="whitespace-pre-wrap [overflow-wrap:anywhere]">{item.content}</div>
          </div>
        </li>
      );
    }
    const isUser = author === null;
    const visitor = group.externalParticipants?.find(p=>p.id===author);
    const original=<PublicImageMessage preserveLineBreaks text={item.content} attachmentIds={item.attachmentIds ?? []}
                scope={{ sessionId: group.id, publicSeq: item.seq ?? undefined }} />;
    const avatar = isUser
      ? userAvatar
      : memberAvatars[author] ?? fallbackAvatar(author);
    return (
      <li
        key={key}
        data-timeline-key={key}
        data-process-key={item.presentation?.position==='process'?'process:'+item.presentation.clientSendId:undefined}
        data-testid="timeline-item"
        data-seq={item.seq ?? ''}
        className="group/retain"
        data-bubble-side={isUser ? 'user' : 'member'}
      >
        {!all && item.presentation?.position==='process' && <div className="mb-1 text-xs text-muted">
          {item.presentation.source==='claim'?'认领附言':item.presentation.source==='submit'?'提交附言':'协作消息'}
          {item.createdAt ? ' · '+new Date(item.createdAt).toLocaleString() : ''}
        </div>}
        <MessageBubble
          side={isUser ? 'user' : 'member'}
          avatar={avatar}
          avatarSize={avatarSizes.bubble}
          testId={isUser ? 'timeline-user-message' : 'timeline-member-message'}
          action={item.seq !== null && item.messageId && item.content.trim() && keepMembers.length > 0 &&
            <button type="button" title="保留原文" aria-label={`保留第 ${item.seq} 条原文`}
              className="shrink-0 rounded-card p-2 text-muted hover:text-accent focus-visible:opacity-100 group-hover/retain:opacity-100 [@media(hover:hover)]:opacity-0"
              onClick={e=>{setKeepId(item.messageId!);openEditor('retention',e.currentTarget);}}>
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinejoin="round">
                <path d="M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4Z"/>
              </svg>
            </button>}
          name={isUser ? null : visitor
            ? visitor.name + (visitor.sourceKind==='independent'?' · 外部参与者（应用外）':' · 外部参与者') : item.authorName}
          onAvatarClick={phone && author && memberIds.has(author)
            ? event => openMember(author, event.currentTarget)
            : undefined}
        >
          {item.presentation?.partial && <div className="text-xs text-muted">部分工作已重新打开。这条答复仍适用于「{item.presentation.validTitles?.join("、")}」。</div>}
          {item.presentation?.reason==='unverified' && !item.presentation.pending && <div className="text-xs text-muted">尚未确认这条发言对应的交付，已保留原文。</div>}
          {item.videoIds?.map(id=><VideoPlayer key={id} client={client} id={id} onAttach={onAttachVideo}/>)}
          <AudioReply client={client} groupId={group.id}>
          {isUser ? (
            <>
              {item.content && <ChatMarkdown preserveLineBreaks text={item.content} scope={{seq: item.seq ?? undefined}} />}
              {item.attachments && item.attachments.length > 0 && (
                <div className="mt-2 flex flex-wrap gap-2" data-testid="group-user-attachments">
                  {item.attachments.map((path) => {
                    const name = attachmentBasename(path);
                    const dataUrl = attachments[path];
                    if (isImageAttachmentPath(path) && typeof dataUrl === 'string') {
                      return (
                        <ImageThumbnail
                          key={path}
                          testId="group-attachment-thumbnail"
                          url={dataUrl}
                          alt={`附件 ${name}`}
                          imageTitle={name}
                          imageClassName="h-16 w-16 rounded-card object-cover"
                        />
                      );
                    }
                    return (
                      <span
                        key={path}
                        data-testid="group-attachment-chip"
                        title={name}
                        className="inline-flex max-w-full items-center gap-1 rounded-card border border-line bg-surface px-2 py-1 text-xs text-fg"
                      >
                        <span aria-hidden="true">📎</span>
                        <span className="truncate">{name}</span>
                      </span>
                    );
                  })}
                </div>
              )}
            </>
          ) : display.mode==='brief' && item.presentation?.delivery?.length && item.seq!=null &&
              !item.presentation.partial && !item.attachmentIds?.length && !item.videoIds?.length ?
              <BriefAnswer client={client} key={JSON.stringify([group.id,item.seq,item.presentation.delivery])}
                seq={item.seq} groupId={group.id} send={item.presentation.clientSendId}
                tick={display.tick} locate={jump?.seq===item.seq ? jump : located?.seq===item.seq ? located : undefined}>
                {original}
              </BriefAnswer> : original}
          </AudioReply>
        </MessageBubble>
        {isUser && issue && <div className="text-xs text-warn" role="status">{{
          mixed: '有工作没派出去。群主同时尝试了其他操作，安排没有生效。可以请群主重新安排。',
          member: '有工作没派出去。请确认接手人还在群里，或换位成员。',
          goal: '有工作没派出去。请群主检查工作说明并重新安排。',
          invalid: '有工作没派出去。请让群主检查工作要求后重新安排。',
          unknown: '还无法确认工作是否派出。请先查看过程，避免重复安排。',
        }[issue]}</div>}
        {item.missingDelivery && <div className="text-xs text-muted">工作已确认，未收到公开答复。可查看过程。</div>}
        {isUser && item.seq !== null && sendProgressForMessage?.(item.seq)}
        {video && <VideoProgress key={video.id} client={client} job={video} update={progress.update}/>}
        {item.role === 'user' && item.clientSendId && noticesBySend.get(item.clientSendId)}
      </li>
    );
  }

  const notices = <>
      {archived && (
        <div
          data-testid="group-archive-banner"
          className="border-b border-line bg-surface-2 px-4 py-2 text-sm text-fg"
        >
          <p>{`该群已归档（由 ${archiveSource} 归档），历史记录完整保留`}</p>
          {onRestore && (
            <button
              type="button"
              data-testid="group-restore"
              onClick={onRestore}
              className="mt-1 min-h-6 rounded-card border border-accent px-2 py-1 text-xs text-accent hover:bg-surface"
            >
              恢复到列表
            </button>
          )}
        </div>
      )}

      {directRevoked && (
        <p
          data-testid="direct-revoked-banner"
          className="border-b border-warn/40 bg-surface-2 px-4 py-2 text-xs text-warn"
        >
          该外部调用者已被撤销，直聊房保留历史记录（只读）。
        </p>
      )}
      {directExternal && !directRevoked && !directOnline && (
        <p
          data-testid="direct-offline-hint"
          className="border-b border-line px-4 py-1 text-xs text-muted"
        >
          当前离线，发送的消息会在对方重新上线后自动送达。
        </p>
      )}
      {group.createdByCallerName && (
        <p
          data-testid="group-caller-origin"
          className="border-b border-line px-4 py-1 text-xs text-muted"
        >
          {`由 ${group.createdByCallerName}（应用外）创建`}
        </p>
      )}

      {error !== null && error !== undefined && (
        <div
          data-testid="group-view-error"
          className="border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm text-danger"
        >
          {error}
        </div>
      )}

      {!remote && /Codex.*(登录|授权|unauthorized|401)/i.test([error, chainError, ...chain?.steps.filter(s => s.status === 'failed').map(s => s.error) ?? []].join(' ')) &&
        <CodexAccount client={client} />}
  </>;
  return (
    <GroupVideoHistory.Provider value={remote ? null : openVideoHistory}>
    <ReferencePreview sessionId={group.id} view={JSON.stringify([tab,selectedMemberId])}><div
      data-phone-details={phone && membersOpen && tab === 'chat'}
      className="relative flex h-full min-h-0 flex-col bg-bg text-fg"
      data-testid="group-view"
      data-active-tab={tab}
    >
      <header className="group-header relative z-30 border-b border-line px-4 py-2">
        {/* 第一行：临时运行提示不挤走群标题或操作 */}
        <div className="flex min-h-8 items-center justify-between gap-2 max-sm:grid max-sm:grid-cols-group-header max-sm:grid-rows-group-header">
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-center gap-2">
            <h1 className="truncate text-xl font-semibold">{directExternal ? (
              <span>{group.title}</span>
            ) : phone ? (
              tab === 'chat' && !membersOpen
                ? <button type="button" ref={membersToggleRef} data-testid="phone-group-details"
                    className="max-w-full truncate" onClick={openDetails}>{group.title} <span className="text-xs text-muted">· {activeMembers.length} 人 ›</span></button>
                : tab === 'members' ? selectedMember?.name ?? '成员视图' : group.title
            ) : <button type="button" className="max-w-full truncate" onClick={() => {
              if (membersPanelRef.current?.clientWidth) {
                membersPanelRef.current.scrollTop = 0;
                membersPanelRef.current.querySelector('button')?.focus();
              } else setMembersOpen(true);
            }}>{group.title} ›</button>}</h1>
            {directExternal && (
              <span
                data-testid="direct-presence-badge"
                data-online={directOnline ? 'true' : 'false'}
                className="inline-flex shrink-0 items-center gap-1 rounded-card border border-line bg-surface px-2 py-1 text-xs text-muted"
              >
                <span
                  aria-hidden="true"
                  className={`inline-block h-2 w-2 rounded-full ${directOnline ? 'bg-ok' : 'bg-muted'}`}
                />
                {directRevoked ? '已撤销' : directOnline ? '在线' : '离线'}
              </span>
            )}
            {isolation && (
              <span
                data-testid="group-isolation-badge"
                data-state={isolation.state}
                title={
                  isolationReclaimed
                    ? '隔离工作区已回收，该群仅保留只读历史'
                    : isolation.branch ? `隔离工作区分支：${isolation.branch}` : '隔离工作区'
                }
                className={
                  isolationReclaimed
                    ? 'inline-flex shrink-0 items-center rounded-card border border-warn/40 bg-warn/10 px-2 py-1 text-xs text-warn'
                    : 'inline-flex shrink-0 items-center rounded-card border border-line bg-surface px-2 py-1 text-xs text-muted'
                }
              >
                {isolationReclaimed
                  ? '工作区已回收（只读历史）'
                  : isolation.branch ? `隔离分支 · ${isolation.branch}` : '隔离工作区（活跃）'}
              </span>
            )}
            </div>
          </div>
          <div className="flex min-w-0 max-w-group-actions items-center gap-2 max-sm:contents">
            {showReactionIndicator && (
              <span
                className="inline-flex min-w-0 max-w-full items-center gap-1 rounded-full border border-accent/40 bg-accent/10 px-2 py-0 text-xs font-medium text-accent max-sm:col-span-2 max-sm:row-start-2 max-sm:justify-self-start"
                title={reactionText}
                data-testid="reaction-active"
              >
                <span
                  aria-hidden="true"
                  className="status-spinner-running inline-block h-3 w-3 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent"
                />
                <span className="min-w-0 overflow-x-auto whitespace-nowrap [scrollbar-width:none]">
                  {reactionText}
                </span>
              </span>
            )}
            <div className="flex shrink-0 items-center gap-2">
            {cancelEnabled && <button
              type="button"
              data-testid="group-cancel"
              disabled={!cancelEnabled}
              onClick={() => void cancelChain()}
              className="min-h-6 shrink-0 rounded-card border border-danger/40 px-2 py-1 text-xs text-danger/80 hover:text-danger disabled:opacity-40"
            >
              停止本轮
            </button>}
            {!phone && <span className="sr-only" data-testid="group-kind">
              kind={group.kind}
            </span>}
            {/* R.7：「成员」按钮只在群聊标签渲染/可用（成员视图里抽屉没有意义，
                `aria-expanded` 也只会说谎）。 */}
            {!directExternal && !phone && tab === 'chat' && (
              <button
                type="button"
                ref={membersToggleRef}
                data-testid="group-members-toggle"
                aria-expanded={membersOpen}
                aria-controls="group-members"
                onClick={() => setMembersOpen((previous) => !previous)}
                className="min-h-6 shrink-0 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg xl:hidden"
              >
                成员
              </button>
            )}
            </div>
          </div>
        </div>
        {/* 第二行：标签 + 组设置（直聊房无内部成员与群主，不展示成员视图标签与群主文案） */}
        {!directExternal && <div className="group-view-controls mt-2 flex flex-wrap items-center justify-between gap-2">
          <div role="tablist" aria-label="群聊视图" className="group-view-tabs flex items-center gap-1">
            <button
              type="button"
              role="tab"
              id="group-tab-chat"
              aria-controls="group-chat-panel"
              aria-selected={tab === 'chat'}
              data-testid="group-tab-chat"
              data-unread={chatUnread ? 'true' : undefined}
              onClick={() => switchTab('chat')}
              className={
                tab === 'chat'
                  ? 'flex min-h-6 items-center gap-1 rounded-card border border-accent bg-surface-2 px-2 py-1 text-xs text-fg'
                  : 'flex min-h-6 items-center gap-1 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg'
              }
            >
              群聊
              {chatUnread && (
                <span
                  data-testid="group-tab-unread"
                  className="text-accent"
                  aria-label="有新提示"
                >
                  ●
                </span>
              )}
            </button>
            <button
              type="button"
              role="tab"
              id="group-tab-members"
              aria-controls="member-view"
              aria-selected={tab === 'members'}
              data-testid="group-tab-members"
              onClick={() => switchTab('members')}
              className={
                tab === 'members'
                  ? 'min-h-6 rounded-card border border-accent bg-surface-2 px-2 py-1 text-xs text-fg'
                  : 'min-h-6 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg'
              }
            >
              成员视图
            </button>
          </div>
          <div className="flex min-w-0 flex-1 items-center justify-end gap-3">
            {tab === 'chat' && display.menu}
            {/* 群主（change `group-smart-routing` 4.1）：当前群主 + 一句含义。
                指定即开启发言路由——没有独立的 routing 开关（D1：一个概念一个控制点）。 */}
            <span className="truncate text-xs text-muted" title={externalOwner ? externalOwner.name : ownerLabel(group.ownerMemberId, members)} data-testid="group-owner">
              {externalOwner ? '外部群主 · ' + externalOwner.name : ownerLabel(group.ownerMemberId, members)}
            </span>
            {/* 链活动指示里的最近一次群主路由（D7）；无群主 / 本链无决策时不显示。 */}
            {chainRunning && ownerRoutingText !== null && (
              <span className="truncate text-xs text-accent" title={ownerRoutingText} data-testid="group-owner-routing">
                {ownerRoutingText}
              </span>
            )}
          </div>
        </div>}
      </header>
      {!directExternal && sessions && onNavigate && <GroupLinks editorRequest={editorRequest} key={group.id} {...{sessions, remote, onNavigate, group, client, templates, onError, onReload}} />}

      {tab !== 'chat' && notices}
      {!directExternal && !owner && <p role="status" className="border-b border-warn/40 px-4 py-2 text-sm text-warn">
        {activeMembers.length ? '请在群设置中指定群主后再发送。' : '请添加第一位成员作为群主。'}
      </p>}


      {/* 群聊标签：公开时间线 + 发送区（中） + 成员名单（右，< xl 抽屉）。
          这一层必须是 `relative`：抽屉背景的包含块在此（R.3），只覆盖时间线/发送区，
          不得以 group-view 根为包含块盖住头部标签。 */}
      <div
        id="group-chat-panel"
        role="tabpanel"
        aria-labelledby="group-tab-chat"
        data-testid="group-chat-panel"
        aria-hidden={tab !== 'chat' ? 'true' : undefined}
        className={tab === 'chat' ? 'relative flex min-h-0 flex-1' : 'relative hidden'}
      >
        {/* R.6：主地标由 `ChatShell` 提供，这里用 section（时间线列不写 main）。 */}
        <section data-group-conversation data-display={display.mode} className="group-conversation flex min-w-0 flex-1 flex-col" inert={phone && membersOpen}>
          {tab === 'chat' && !membersOpen && notices}
          {display.panel}
          <section
            ref={timelineRef}
            className="min-h-0 flex-1 overflow-y-auto px-4 py-3"
            data-testid="group-timeline"
            data-first-seq={timelineSeqSummary.first}
            data-last-seq={timelineSeqSummary.last}
            data-loaded-count={timelineSeqSummary.count}
            onScroll={event => {
              if (!event.currentTarget.clientHeight) return;
              const scroller = event.currentTarget;
              followTimeline.current = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 24;
              reading.follow = followTimeline.current;
              maybeLoadEarlier(scroller,true);
              if (followTimeline.current) {
                reading.anchor = null;
                navigation?.readingSequences.current.delete(group.id);
                setNewTimelineRows(false);
              } else {
                reading.anchor = captureTimelineAnchor(scroller);
                const visible = publicRows.findIndex(row => row.key === reading.anchor?.key);
                for (let index = visible; index >= 0; index--) {
                  const row = publicRows[index];
                  const seq = row.kind === 'message' ? row.message.seq : row.kind === 'process' ? row.position : row.activity.calls[0]?.afterSeq;
                  if (seq == null) continue;
                  navigation?.readingSequences.current.set(group.id, seq);
                  break;
                }
              }
            }}
          >
            <div className="mb-2 flex items-center justify-between gap-2">
              <h2 className={phone ? 'sr-only' : 'text-xs font-semibold uppercase tracking-wide text-muted'}>
                公开时间线
              </h2>
              {loadingEarlier && <span role="status" className="text-xs text-muted">正在加载…</span>}
              {earlierError && <button type="button" title={earlierError}
                onClick={loadEarlierFromTimeline} className="text-xs text-accent">
                加载更早的消息失败，重试
              </button>}
            </div>
            {publicRows.length === 0 &&
              (directExternal ? (
                <p className="text-sm text-muted" data-testid="direct-timeline-empty">
                  {directRevoked
                    ? '该外部调用者已被撤销，当前没有历史消息。'
                    : `直接发消息或文件给 ${directParticipant?.name ?? '外部 Agent'}，无需群内成员中转。`}
                </p>
              ) : activeMembers.length === 0 ? (
                <div
                  data-testid="group-empty-members"
                  className="rounded-card border border-dashed border-line bg-surface px-4 py-4 text-sm text-muted"
                >
                  <p className="font-semibold text-fg">这个群还没有成员</p>
                  <p className="mt-1">
                    先添加第一位成员，之后就能点名回复，或直接发给全群。
                  </p>
                  <button
                    type="button"
                    data-testid="empty-group-add-member"
                    onClick={e => openEditor('member', e.currentTarget)}
                    className="mt-3 rounded-card border border-accent px-3 py-2 text-sm font-semibold text-accent"
                  >
                    添加第一位成员
                  </button>
                </div>
              ) : (
                <p className="text-sm text-muted" data-testid="timeline-empty">
                  {!owner ? '请先设置群主。' : solo ? `发消息给 ${solo.name}，开始聊天。`
                    : externalOwner || !group.reactionsEnabled ? '选择回复者，或在消息中 @ 一位成员。'
                    : '可直接发给全群，或先点名一位成员。'}
                </p>
              ))}
            {(() => {
              const renderPublicRow = (row: (typeof publicRows)[number]) => {
                if (row.kind === 'process') {
                  const video = row.clientSendId && progress.bySend.get(row.clientSendId);
                  const focus = video && videoFocus?.id === video.id && !historyOpen ? videoFocus : undefined;
                  return <GroupProcessRow
                    videoDetail={video && <VideoProcessDetail key={video.id} job={video} client={client} focus={focus}/>}
                    renderMessage={renderMessage} ensureHistory={ensureHistory} jumpTo={seq=>setJump({seq})}
                    reveal={jump && jumpSend === row.clientSendId ? {messageSeq:jump.seq} :
                      revealSend && tab === 'chat' && !membersOpen && request?.id === group.id && revealSend === row.clientSendId &&
                      (!request.messageSeq || request.expanded !== undefined) ? request : focus}
                    revision={JSON.stringify([chainCompletedTick, chain?.status, chain?.steps.filter(step =>
                      step.clientSendId === row.clientSendId).map(step => [step.attemptId,step.status,step.resolution])])}
                    key={group.id + row.key} row={row} groupId={group.id}
                    runningSteps={row.clientSendId ? runningStepsOfSend(runningSteps, row.clientSendId) : []}
                    backgroundJobs={row.clientSendId ? backgroundJobsOfSend(backgroundJobs, row.clientSendId) : []}
                    remote={remote}
                    skipControl={skipControl}
                    jobKill={jobKill}
                    client={client} reading={reading.activities} memberName={id =>
                      members.find(member => member.id === id)?.name ??
                      group.externalParticipants?.find(member => member.id === id)?.name ?? '未知成员'} />;
                }
                if (row.kind === 'activity') {
                  return <GroupActivityRow key={row.key} row={row.activity} reading={reading.activities}
                    memberName={members.find((member) => member.id === row.activity.memberId)?.name ?? '未知成员'} />;
                }
                return renderMessage(row.message,row.key);
              };
              if (useVirtual) {
                return (
                  <div
                    className="relative w-full"
                    data-testid="group-timeline-virtual"
                    style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
                  >
                    {rowVirtualizer.getVirtualItems().map((virtualRow) => {
                      const row = publicRows[virtualRow.index];
                      if (!row) return null;
                      return (
                        <div
                          key={virtualRow.key}
                          data-index={virtualRow.index}
                          ref={rowVirtualizer.measureElement}
                          className="absolute left-0 top-0 w-full pb-2"
                          style={{ transform: `translateY(${virtualRow.start}px)` }}
                        >
                          <ul className="list-none">{renderPublicRow(row)}</ul>
                        </div>
                      );
                    })}
                  </div>
                );
              }
              return (
                <ul className="space-y-2">
                  {publicRows.map((row) => renderPublicRow(row))}
                </ul>
              );
            })()}
            {progress.error && <p className="text-xs text-warn" role="alert">暂时无法核实视频生成状态。
              <button type="button" onClick={progress.refresh}>重新查询</button></p>}
            <GroupRunningStepsBar steps={orphanSteps} jobs={orphanJobs} groupId={group.id} client={client} remote={remote}
              skipControl={skipControl} jobKill={jobKill}
              memberName={id => members.find(member => member.id === id)?.name ??
                group.externalParticipants?.find(member => member.id === id)?.name ?? '未知成员'} />
            {tab === 'chat' && noticesBySend.get('')}
            {tab === 'chat' && chainError && <p role="alert" data-testid="group-chain-error" className="text-sm text-danger">{chainError}</p>}
          </section>
          {newTimelineRows && (
            <button type="button" className="self-center rounded-card border border-line px-3 py-2 text-sm text-accent"
              onClick={() => {
                const scroller = timelineRef.current;
                if (useVirtual && publicRows.length > 0) {
                  rowVirtualizer.scrollToIndex(publicRows.length - 1, { align: 'end' });
                }
                if (scroller) scroller.scrollTop = scroller.scrollHeight;
                followTimeline.current = true;
                reading.follow = true;
                reading.anchor = null;
                navigation?.readingSequences.current.delete(group.id);
                setNewTimelineRows(false);
              }}>
              有新消息 · 跳到最新
            </button>
          )}

          <GroupComposerBar
            client={client}
            group={group}
            activeMembers={activeMembers}
            solo={solo}
            owner={owner}
            externalOwner={externalOwner}
            templates={templates}
            timeline={timeline}
            groupDraftStore={groupDraftStore}
            sendTracker={sendTracker}
            sendBlocked={writesBlocked}
            sendProgress={sendProgress}
            busy={busy}
            setBusy={setBusy}
            onSendingChange={setSending}
            ownerSetDisabled={ownerControlState.setOwnerDisabled}
            autoReplyMeaning={autoReplyMeaning}
            roundCapNotice={roundCapNotice}
            onBeforeSend={onBeforeSend}
            onReload={onReload}
            onError={onError}
            remote={remote}
            phone={phone}
            tab={tab}
            membersOpen={membersOpen}
            editor={editor}
            draftInputRef={draftInput}
            attachVideoRef={attachVideoRef}
            initialExpanded={reading.composerExpanded}
            onToggleExpand={handleToggleComposerExpanded}
          />
        </section>

        {/* 成员名单（右置；< xl 时同一份 DOM 变成右侧抽屉；直聊房零内部成员不展示右栏） */}
        {!directExternal && (<>
        {membersOpen && !phone && (
          <div
            data-testid="group-members-backdrop"
            aria-hidden="true"
            onClick={closeMembersDrawer}
            className="absolute inset-0 z-10 bg-bg/60 xl:hidden"
          />
        )}
        <PanelSeparator panel="members" />
        <aside
          ref={membersPanelRef}
          onScroll={event => {
            if (event.currentTarget.clientHeight) reading.detailsOffset = event.currentTarget.scrollTop;
          }}
          id="group-members"
          data-testid="group-members"
          role={membersOpen && !phone ? 'dialog' : undefined}
          aria-modal={membersOpen && !phone ? 'true' : undefined}
          aria-label={membersOpen ? '成员名单' : undefined}
          tabIndex={membersOpen ? -1 : undefined}
          className={
            membersOpen
              ? 'absolute inset-y-0 right-0 z-20 flex w-72 flex-col overflow-y-auto border-l border-line bg-surface px-3 py-3 xl:static xl:flex'
              : 'hidden w-72 shrink-0 flex-col overflow-y-auto border-l border-line bg-surface px-3 py-3 xl:static xl:flex'
          }
        >
          <div className="mb-2 flex items-center justify-between gap-1 text-xs">
            <span>{autoReplyMeaning}</span>
            {(!owner || hasVideoHistory || progress.hasJobs || (activeMembers.length > 1 && !externalOwner) || Boolean(isolation)) &&
              <button type="button" data-testid="group-settings" onClick={event => openEditor('settings', event.currentTarget)}
                className="group-settings-trigger shrink-0 rounded-card border border-line px-2 py-1 text-muted hover:text-fg">
                {owner ? hasVideoHistory || progress.hasJobs || Boolean(isolation) ? '群设置' : '回复设置' : '补设群主'}
              </button>}
          </div>
          <div
            data-testid="group-workspace"
            className="mb-2 rounded-card border border-line bg-bg/40 p-2"
          >
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-xs font-semibold uppercase tracking-wide text-muted">
                PC 上的群工作目录
              </h2>
              <button
                type="button"
                data-testid="group-workspace-edit"
                disabled={chainRunning || archived || isolationActive}
                aria-disabled={chainRunning || archived || isolationActive ? 'true' : undefined}
                title={
                  archived
                    ? '该群已归档，恢复后方可切换工作路径'
                    : isolationActive
                      ? '该群使用隔离工作区，请先在群设置中安全回收后再切换目录'
                      : chainRunning
                        ? '链运行中：不能切换工作路径（先取消，或等链结束）'
                        : '打开文件夹选择框'
                }
                onClick={openWorkspace}
                className="min-h-6 shrink-0 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg disabled:opacity-40"
              >
                <span className="grid">
                  <span className={chainRunning ? 'invisible' : ''} style={{gridArea:'1/1'}} aria-hidden={chainRunning}>切换</span>
                  <span className={chainRunning ? '' : 'invisible'} style={{gridArea:'1/1'}} aria-hidden={!chainRunning}>结束后切换</span>
                </span>
              </button>
            </div>
            <details key={group.workspace} className="mt-1 min-w-0 text-xs text-muted">
              <summary className="cursor-pointer truncate" data-testid="group-workspace-path"
                title={workspaceLabel(group.workspace)}>
                {workspaceSummary(group.workspace)}
              </summary>
              <p className="mt-1 whitespace-pre-wrap [overflow-wrap:anywhere]">{workspaceLabel(group.workspace)}</p>
            </details>
          </div>
          <section className="mb-3 rounded-card border border-line bg-bg/40 p-2">
            <h2 className="text-xs font-semibold text-muted">群公告</h2>
            <button type="button" data-testid="group-announcement-open" disabled={archived} onClick={e => openEditor('announcement', e.currentTarget)}
              className="mt-1 block w-full text-left text-sm hover:text-accent disabled:cursor-not-allowed disabled:opacity-40">
              <span className="line-clamp-2 whitespace-pre-wrap break-words">{group.commonNotes || '设置群公告'}</span>
            </button>
          </section>
          <p className="mb-2 text-xs text-muted">新成员仅能看到加入后的群消息和工作。群公告和工作区文件会共享给新成员。</p>
          <div className="mb-2 flex items-center gap-2">
            <h2 className="mr-auto text-xs font-semibold text-muted">成员（{activeMembers.length}）</h2>
            <button type="button" aria-label="添加成员" title="添加成员" data-testid="member-add-open" disabled={archived}
              className="h-7 w-7 rounded-card border border-line hover:text-accent disabled:cursor-not-allowed disabled:opacity-40"
              onClick={e => openEditor('member', e.currentTarget)}>＋</button>
            <button
              type="button"
              data-testid="group-members-close"
              onClick={closeMembersDrawer}
              className="min-h-6 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg xl:hidden"
            >
              关闭
            </button>
          </div>
          <ul className="space-y-2" data-testid="group-members-list">
            {members.map((member) => {
              const activity = memberActivityById.get(member.id) ?? {
                state: runningUnknown ? ('unknown' as const) : ('idle' as const),
                kind: runningUnknown ? ('unknown' as const) : ('idle' as const),
                label: runningUnknown ? '状态待更新' : '空闲',
              };
              const runState = activity.state;
              const statusLabel = activity.label;
              const controls = memberPanelControls({ removed: member.removedAt !== null });
              const selectedTemplate = templateDraft[member.id] ?? member.template;
              const target = templateSummaries?.find(t => t.name === selectedTemplate);
              const external = target?.providerKind ? target.providerKind !== 'gateway' : memberEditorMode(member).external;
              const authorizedTools = editing === member.id
                ? templateMemberTools(templateSummaries, selectedTemplate, toolNames)
                : undefined;
              const avatar = memberAvatars[member.id] ?? fallbackAvatar(member.id);
              return (
                <li
                  key={member.id}
                  aria-label={`成员卡片：${member.name}`}
                  className={
                    activity.kind === 'active'
                      ? 'rounded-card border border-ok/60 bg-ok/10 p-2'
                      : activity.kind === 'background'
                        ? 'rounded-card border border-accent/60 bg-accent/10 p-2'
                        : 'rounded-card border border-line bg-bg/40 p-2'
                  }
                >
                  <div className="flex items-center gap-2">
                    <Avatar
                      {...avatar}
                      size={avatarSizes.member}
                      label={`${member.name}的头像`}
                      testId={`member-avatar-${member.id}`}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex min-w-0 items-center gap-1">
                        {phone ? (
                          <button type="button" onClick={event => openMember(member.id, event.currentTarget)}
                            className="min-w-0 truncate text-left text-sm" aria-label={`查看成员 ${member.name}`}
                            data-testid={`member-name-${member.id}`}>
                            {member.name} ›
                          </button>
                        ) : (
                          <span className="min-w-0 truncate text-sm" data-testid={`member-name-${member.id}`}>
                            {member.name}
                          </span>
                        )}
                        {member.removedAt !== null && (
                          <span className="shrink-0 whitespace-nowrap text-xs text-warn"
                            data-testid={`member-removed-${member.id}`}>
                            （已移除）
                          </span>
                        )}
                        {/* 群主徽标（D7）：可读文本，不是仅颜色。 */}
                        {memberCardOwnerBadge({
                          ownerMemberId: group.ownerMemberId,
                          memberId: member.id,
                        }) && (
                          <span
                            className="shrink-0 rounded-card border border-accent px-1 text-xs text-accent"
                            data-testid={`member-owner-badge-${member.id}`}
                          >
                            {kOwnerBadgeText}
                          </span>
                        )}
                        {/* 外部成员（任务 9.3）：可读「外部」徽标，不画占用环。 */}
                        {memberIsExternal(member) && (
                          <span
                            className="shrink-0 rounded-card border border-line px-1 text-xs text-muted"
                            data-testid={`member-external-badge-${member.id}`}
                          >
                            外部
                          </span>
                        )}
                      </div>
                      {/* 等高常驻状态槽位：三态共用固定单行，避免状态切换时行高与焦点抖动。 */}
                      <div className="mt-1 flex min-w-0 items-center">
                        <span
                          data-testid={`member-status-${member.id}`}
                          data-state={runState}
                          data-activity={activity.kind}
                          title={statusLabel}
                          aria-label={statusLabel}
                          className={
                            activity.kind === 'active'
                              ? 'inline-flex max-w-full items-center gap-1 rounded-full border border-ok/40 bg-ok/15 px-2 py-0 text-xs font-medium text-ok'
                              : activity.kind === 'background'
                                ? 'inline-flex max-w-full items-center gap-1 rounded-full border border-accent/40 bg-accent/15 px-2 py-0 text-xs font-medium text-accent'
                                : 'inline-flex max-w-full items-center gap-1 rounded-full border border-transparent px-0 py-0 text-xs text-muted'
                          }
                        >
                          {runState === 'running' ? (
                            <>
                              <span
                                aria-hidden="true"
                                className="status-spinner-running inline-block h-3 w-3 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent"
                              />
                              <span
                                className="truncate"
                                data-testid={`member-streaming-${member.id}`}
                              >
                                {activity.label}
                              </span>
                            </>
                          ) : (
                            <>
                              <span
                                aria-hidden="true"
                                className="inline-block h-2 w-2 shrink-0 rounded-full bg-muted"
                              />
                              <span className="truncate">{activity.label}</span>
                            </>
                          )}
                        </span>
                      </div>
                      {Array.isArray(member.overrides?.writablePaths) && (
                        <div
                          className="truncate text-xs text-muted"
                          data-testid={`member-writable-paths-${member.id}`}
                          title={
                            member.overrides.writablePaths.length > 0
                              ? `写路径白名单：${member.overrides.writablePaths.join(', ')}`
                              : '写路径白名单：仅只读（不允许写文件）'
                          }
                        >
                          {member.overrides.writablePaths.length > 0
                            ? `仅限写入：${member.overrides.writablePaths.join(', ')}`
                            : '仅限写入：无（只读）'}
                        </div>
                      )}
                    </div>
                    {!memberIsExternal(member) && snapshots[member.id]?.status !== "external" && (
                      <MemberRing memberId={member.id} snapshot={snapshots[member.id]} />
                    )}
                    <button
                      type="button"
                      data-testid={`member-edit-${member.id}`}
                      aria-expanded={editing === member.id}
                      aria-controls={`override-editor-${member.id}`}
                      disabled={readingEditor || busy}
                      onClick={() => (editing === member.id ? setEditing(null) : void beginEdit(member))}
                      className="flex min-h-6 min-w-6 shrink-0 items-center justify-center rounded-card border border-line px-1 text-muted hover:text-fg"
                      title="成员设置"
                      aria-label={`${member.name}的成员设置`}
                    >
                      <Settings size={16} aria-hidden="true" />
                    </button>
                  </div>
                  {editing === member.id && (
                    <div
                      id={`override-editor-${member.id}`}
                      className="mt-2 space-y-1 text-xs"
                      data-testid={`override-editor-${member.id}`}
                    >
                      {member.removedAt === null && <>
                        <div className="flex flex-wrap gap-2">
                          {member.id !== owner?.id && !(remote && externalOwner) &&
                            <button type="button" data-testid={`member-set-owner-${member.id}`}
                              disabled={busy || savingOwner || ownerControlState.setOwnerDisabled || archived}
                              className="min-h-8 rounded-card border border-line px-2" onClick={() => void applyOwner(member.id)}>
                              {owner ? '转让群主' : '设为群主'}
                            </button>}
                          {owner && member.id !== owner.id && <button type="button"
                            data-testid={`member-remove-${member.id}`} disabled={busy || chainRunning || archived}
                            className="min-h-8 rounded-card border border-line px-2 text-danger"
                            onClick={() => { if (window.confirm('移除「' + member.name + '」？历史记录仍将保留。')) void removeMember(member); }}>移除</button>}
                        </div>
                        <details><summary className="cursor-pointer py-2">调整角色与权限</summary>
                      <label className="block">
                        模板
                        <select
                          data-testid={`member-template-${member.id}`}
                          value={selectedTemplate}
                          disabled={busy || controls.controlsDisabled}
                          onChange={(event) =>
                            setTemplateDraft((previous) => ({
                              ...previous,
                              [member.id]: event.target.value,
                            }))
                          }
                          className="mt-1 h-7 w-full rounded-card border border-line bg-surface px-1 text-xs"
                        >
                          {templates.map((template) => (
                            <option key={template} value={template}>
                              {template}
                            </option>
                          ))}
                        </select>
                      </label>
                      {memberEditorMode(member).showToolsSubset && (
                        <>
                          <div className="font-semibold text-muted">成员可用的工具（不能超出模板允许的范围）</div>
                          <MemberToolSubset memberId={member.id}
                            tools={authorizedTools ?? []} unavailable={authorizedTools===undefined}
                            subset={subset[member.id]} disabled={busy || controls.controlsDisabled || authorizedTools === undefined}
                            onChange={value => setSubset(previous => ({ ...previous, [member.id]: value }))} />
                        </>
                      )}
                      <label className="block">
                        提示词追加
                        <input
                          type="text"
                          data-testid={`append-${member.id}`}
                          value={append[member.id] ?? ''}
                          disabled={busy || controls.controlsDisabled}
                          onChange={(event) =>
                            setAppend((previous) => ({
                              ...previous,
                              [member.id]: event.target.value,
                            }))
                          }
                          className="mt-1 h-7 w-full rounded-card border border-line bg-surface px-2 text-xs"
                        />
                      </label>
                      <label className="block">
                        同伴协作备注覆盖（仅同群其他成员可见）
                        <textarea
                          data-testid={`peer-notes-${member.id}`}
                          value={peerNotes[member.id] ?? ''}
                          rows={2}
                          placeholder="留空沿用模板设置；填写则在当前群内覆盖"
                          disabled={busy || controls.controlsDisabled}
                          onChange={(event) =>
                            setPeerNotes((previous) => ({
                              ...previous,
                              [member.id]: event.target.value,
                            }))
                          }
                          className="mt-1 w-full rounded-card border border-line bg-surface px-2 py-1 text-xs"
                        />
                      </label>
                      <div className="space-y-1">
                        <label className="flex flex-wrap items-center gap-2 text-xs text-muted">
                          <input
                            type="checkbox"
                            data-testid={`writable-paths-enabled-${member.id}`}
                            checked={Boolean(writablePathsEnabled[member.id])}
                            disabled={remote || busy || controls.controlsDisabled}
                            onChange={(event) =>
                              setWritablePathsEnabled((previous) => ({
                                ...previous,
                                [member.id]: event.target.checked,
                              }))
                            }
                          />
                          限制可写文件路径白名单（writablePaths）
                        </label>
                        {writablePathsEnabled[member.id] && (
                          <input
                            type="text"
                            data-testid={`writable-paths-${member.id}`}
                            value={writablePathsText[member.id] ?? ''}
                            placeholder="例如 openspec/**, Docs/**, *.md（留空表示零可写）"
                            disabled={remote || busy || controls.controlsDisabled}
                            onChange={(event) =>
                              setWritablePathsText((previous) => ({
                                ...previous,
                                [member.id]: event.target.value,
                              }))
                            }
                            className="h-7 w-full rounded-card border border-line bg-surface px-2 text-xs"
                          />
                        )}
                        {remote && (
                          <p className="text-xs text-muted" data-testid={`writable-paths-remote-note-${member.id}`}>
                            写路径白名单仅电脑端可修改。
                          </p>
                        )}
                      </div>
                      <label className="block">
                        思考强度
                        <select
                          data-testid={`effort-${member.id}`}
                          value={effort[member.id] ?? 'inherit'}
                          disabled={busy || controls.controlsDisabled}
                          onChange={(event) =>
                            setEffort((previous) => ({
                              ...previous,
                              [member.id]: event.target.value,
                            }))
                          }
                          className="mt-1 h-7 w-full rounded-card border border-line bg-surface px-1 text-xs"
                        >
                          <option value="inherit">跟随模板{target?.effectiveEffort ? ' · ' + target.effectiveEffort : ''}</option>
                          {effort[member.id] && effort[member.id] !== 'inherit' && target?.supportedEfforts && !target.supportedEfforts.includes(effort[member.id]) &&
                            <option disabled value={effort[member.id]}>不支持 · {effort[member.id]}</option>}
                          {!external && <option value="">关闭思考</option>}
                          {(target?.supportedEfforts ?? externalEffortOptions(member, thinkingEfforts)).map((value) => (
                            <option key={value} value={value}>
                              {value}
                            </option>
                          ))}
                        </select>
                      </label>
                        <button
                          type="button"
                          data-testid={`member-save-${member.id}`}
                          disabled={busy || controls.saveDisabled || archived}
                          aria-disabled={controls.saveDisabled || archived ? 'true' : undefined}
                          onClick={() => void saveOverrides(member)}
                          className="min-h-6 rounded-card border border-accent px-2 py-1 text-accent disabled:opacity-40"
                        >
                          保存（重建实例）
                        </button>
                        </details>
                      </>}
                      <div className="font-semibold text-muted">生效结果</div>
                      <p className="text-muted" data-testid={`effective-${member.id}`}>
                        {memberEditorMode(member).external
                          ? memberEditorMode(member).effectiveText
                          : `生效工具：` +
                            `${(member.effective?.tools ?? []).join('、') || '（无）'} · 思考：` +
                            `${member.effective?.thinkingMode ?? 'disabled'}` +
                            `${member.effective?.thinkingEffort ? `/${member.effective.thinkingEffort}` : ''}`}
                      </p>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
          <Participants memberAvatars={memberAvatars} key={group.id} {...{group,sessions,client,onReload,onError,onNavigate,remote,editorRequest}} />
          {tab === 'chat' && membersOpen &&
            <div className="sticky bottom-0 z-10 max-h-group-status shrink-0 overflow-y-auto bg-surface empty:hidden" role="status">
              {notices}
            </div>}
        </aside>
        </>) }
      </div>

      {/* 成员视图标签：选择器 + 私有过程 + 真实上下文 + 占用环（单列滚动）。 */}
      <div
        ref={memberViewRef}
        id="member-view"
        role="tabpanel"
        aria-labelledby="group-tab-members"
        data-testid="member-view"
        tabIndex={phone ? -1 : undefined}
        onScroll={event => {
          if (event.currentTarget.clientHeight) memberScroll.current.set(selectedMemberId, event.currentTarget.scrollTop);
        }}
        aria-hidden={tab !== 'members' ? 'true' : undefined}
        className={tab === 'members' ? 'min-h-0 flex-1 overflow-y-auto px-4 py-3' : 'hidden'}
      >
        <div role="group" aria-label="选择成员" className="flex flex-wrap gap-2">
          {members.length === 0 && (
            <p className="text-sm text-muted" data-testid="member-view-empty">
              群里还没有成员：先在「群聊」标签右侧的成员名单里加入成员。
            </p>
          )}
          {members.map((member) => {
            const activity = memberActivityById.get(member.id);
            return (
              <button
                key={member.id}
                type="button"
                data-testid={`member-select-${member.id}`}
                aria-pressed={selectedMemberId === member.id}
                onClick={event => {
                  if (phone && member.id !== selectedMemberId) openMember(member.id, event.currentTarget);
                  else setPanelState((previous) => selectGroupMember(previous, member.id, members));
                }}
                className={
                  selectedMemberId === member.id
                    ? 'flex min-h-6 items-center gap-1 rounded-card border border-accent bg-surface-2 px-2 py-1 text-xs text-fg'
                    : 'flex min-h-6 items-center gap-1 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg'
                }
              >
                {member.name}
                {member.removedAt !== null && (
                  <span className="text-warn">（已移除）</span>
                )}
                {activity?.state === 'running' && (
                  <span
                    data-activity={activity.kind}
                    className={
                      activity.kind === 'background'
                        ? 'inline-flex items-center gap-1 text-accent'
                        : 'inline-flex items-center gap-1 text-ok'
                    }
                  >
                    <span
                      aria-hidden="true"
                      className="status-spinner-running inline-block h-3 w-3 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent"
                    />
                    {activity.label}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {unknownLanes.length > 0 && (
          <div
            data-testid="member-unknown-authors"
            className="mt-3 rounded-card border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn"
          >
            未知作者私有行（不在成员表里，只读）：
            {unknownLanes
              .map((lane) => `${lane.name}（${lane.messages.length} 行）`)
              .join('、')}
          </div>
        )}

        {tab === 'members' && selectedMember && (
          <>
            {runningNotices}
            {correctionNotices}
            <VideoMode key={selectedMember.id+selectedMember.template} client={client} groupId={group.id} memberId={selectedMember.id} name="视频"/>
            <details><summary className="cursor-pointer text-xs text-muted">成员指令</summary>
              <SavedPrompt key={selectedMember.id} client={client} sessionId={group.id} memberId={selectedMember.id} /></details>
            {timeline.some(item => item.author === selectedMember.id && item.seq !== null) && (
              <section className="mt-4 space-y-2" aria-label="公开发言">
                <h2 className="text-xs font-semibold text-muted">最近回复</h2>
                {timeline.filter(item => item.author === selectedMember.id && item.seq !== null)
                  .slice(-1).map(item => <div key={item.seq}>
                    {item.videoIds?.map(id=><VideoPlayer key={id} client={client} id={id} onAttach={onAttachVideo}/>)}
                    <AudioReply client={client} groupId={group.id} memberId={selectedMember.id}>
                    <PublicImageMessage preserveLineBreaks text={item.content} attachmentIds={item.attachmentIds ?? []} referenceMember={selectedMember.id}
                    scope={{ sessionId: group.id, publicSeq: item.seq! }} /></AudioReply></div>)}
              </section>
            )}
            <section ref={contextSection} data-testid="member-context-section" className="mt-4">
              <h2 className="mb-2 text-xs font-semibold uppercase tracking-wide text-muted">
                真实上下文与占用
              </h2>
              {!remote && <History key={group.id+":"+selectedMember.id} client={client} sessionId={group.id} memberId={selectedMember.id} />}
              {gatewayMember(selectedMember) && <ContextSources avatars={memberAvatars} key={group.id+':'+selectedMember.id}
                sessionId={group.id} memberId={selectedMember.id} client={client}
                origin={sourceTarget?.memberId===selectedMember.id ? sourceTarget : null}
                revision={snapshotState?.snapshot?.capturedAt}
                loaded={new Set(timeline.flatMap(t=>t.seq === null ? [] : [t.seq]))}
                jump={seq=>{
                  if(phone && navigation?.top==='group-member') navigation.back('group-member');
                  else switchTab('chat');
                  setJump({seq});
                }} />}
              {snapshotState?.compactionWarning && <p role="alert">{snapshotState.compactionWarning}</p>}
              {snapshotState?.compactionLastError && (
                <p data-testid="member-compaction-last-error" className="mb-1 text-xs text-warn [overflow-wrap:anywhere]">
                  {formatCompactionLastError(snapshotState.compactionLastError)}
                </p>
              )}
              {!!snapshotState?.recentCompactions?.length && <details><summary>压缩记录</summary>
              {snapshotState?.recentCompactions?.map(item => (
                <p key={item.level} className="mb-1 text-xs text-muted [overflow-wrap:anywhere]">
                  L{item.level} · {item.template} / {item.model} · {item.version.slice(0, 12)}
                  {item.version !== item.currentVersion && '（旧版本）'} · 第 {item.lo}–{item.hi} 段 ·
                  {item.accepted ? ' 摘要' : ' 保留子摘要'} · 生成 {item.actualOutputTokens ?? '缺测'} ·
                  投影估算 {item.projectionBefore} → {item.projectionAfter}
                </p>
              ))}</details>}
              {snapshotState === undefined || snapshotState.status === 'loading' ? (
                <p className="text-sm text-muted" data-testid="member-snapshot-loading">
                  正在加载该成员的上下文…
                </p>
              ) : snapshotState.status === 'error' ? (
                <div className="rounded-card border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
                  <p data-testid="member-snapshot-error">读取失败：{userErrorMessage(snapshotState.error)}</p>
                  <button
                    type="button"
                    data-testid="member-snapshot-retry"
                    onClick={() => onReloadMemberSnapshot(selectedMember.id)}
                    className="mt-2 min-h-6 rounded-card border border-danger/40 px-2 py-1 text-xs text-danger hover:text-fg"
                  >
                    重试
                  </button>
                </div>
              ) : snapshotState.status === 'external' ? (
                <p className="text-sm text-muted" data-testid="member-external-note">
                  {snapshotState.note}
                </p>
              ) : snapshotState.status === 'empty' ? (
                <div className="text-sm text-muted" data-testid="member-no-snapshot">
                  {snapshotState.lastUsage ? <>
                    <p>上次请求用量 · {new Date(snapshotState.lastUsage.uploadedAt).toLocaleString()}</p>
                    {'conversationTokens' in snapshotState.lastUsage
                      ? <ContextRing breakdown={snapshotState.lastUsage} />
                      : <UsageDetails detail={snapshotState.lastUsage} />}
                    <p className="text-xs">这次请求没有可用的上下文原件，仅保留用量记录。</p>
                  </> : '暂无已发送的模型请求。'}
                </div>
              ) : (
                <div className="rounded-card border border-line bg-surface px-3 py-2">
                  <p className="text-xs text-muted" data-testid="member-window">
                    窗口 {ringDenominator(snapshotState.snapshot)} tokens
                  </p>
                  {snapshotState.snapshot.breakdown ? (
                    <div className="mt-2">
                      <ContextRing breakdown={snapshotState.snapshot.breakdown} />
                    </div>
                  ) : (
                    <p className="mt-2 text-xs text-warn" data-testid="member-no-breakdown">
                      没有占用拆分数据：不渲染环（不静默当成 0）。
                    </p>
                  )}
                  <details><summary className="cursor-pointer text-xs">查看原始请求</summary>
                    <RealContextView snapshot={snapshotState.snapshot} /></details>
                </div>
              )}
            </section>

            <section data-testid="member-rule-sources" className="mt-4">
              <h3 className="mb-2 text-xs font-semibold text-muted">已加载规则来源（L0–L4）</h3>
              <PromptLayerSources layers={snapshotState?.promptLayers}
                hint={snapshotState === undefined || snapshotState.status === 'loading'
                  ? '正在读取规则来源…' : '这个成员还没有规则来源摘要。'} />
            </section>

            <details ref={toolSection} data-tool-group={group.id} data-testid="member-private-section" className="mt-4">
              <summary className="mb-2 cursor-pointer text-xs font-semibold text-muted">私有过程（仅该成员可见）</summary>
              <ul data-testid="member-private-rows" className="space-y-1">
                {privateSegments.map(({ key: segmentKey, author, seq, content, thinking, tools, runId }) => {
                  const hasContent = content.trim().length > 0;
                  const key = JSON.stringify([selectedMember.id, segmentKey]);
                  const turnKey = runId ? JSON.stringify([selectedMember.id, runId]) : key;
                  const groupKeys = tools.map((tool) => JSON.stringify([turnKey, tool.id]));
                  const expanded = groupKeys.some((groupKey) => expandedPrivateGroups[groupKey]);
                  return (
                    <li
                      key={key}
                      data-testid="member-private-row"
                      data-seq={seq ?? ''}
                      // R.13：作者必须取 `message.author`（不能写 lane.memberId，否则恒真自证）。
                      data-author={author ?? ''}
                      data-tool-count={tools.length}
                      className="rounded-card border border-line/60 bg-surface px-3 py-2 text-xs text-muted"
                    >
                      {thinking.map((block) => <ThinkingCard key={block.index} thinking={block} />)}
                      {hasContent && <AudioReply client={client} groupId={group.id} memberId={selectedMember.id}><ChatMarkdown text={content} scope={{seq: seq ?? undefined, memberId: selectedMember.id}} /></AudioReply>}
                      {tools.length > 0 && (
                        <div
                          data-testid="member-private-tools"
                          data-tool-count={tools.length}
                          className={hasContent ? 'mt-1 space-y-1' : 'space-y-1'}
                        >
                          <ToolTurnGroup
                            turnKey={turnKey}
                            tools={tools}
                            running={tools.some((tool) => tool.status === 'executing')}
                            expanded={expanded}
                            onToggle={() => setExpandedPrivateGroups((prior) => ({
                              ...prior,
                              ...Object.fromEntries(groupKeys.map((groupKey) => [groupKey, !expanded])),
                            }))}
                            expandedTools={expandedPrivateTools}
                            onToggleTool={(toolKey) =>
                              setExpandedPrivateTools((prior) => ({ ...prior, [toolKey]: !prior[toolKey] }))}
                            readToolImage={readToolImage}
                          />
                        </div>
                      )}
                      {!hasContent && thinking.length === 0 && tools.length === 0 && (
                        <span>（私有过程：思考 / 工具调用）</span>
                      )}
                    </li>
                  );
                })}
              </ul>
              {privateSegments.length === 0 && (
                <p className="text-sm text-muted" data-testid="member-private-empty">
                  本次已加载页里没有私有行
                </p>
              )}
              {privatePage.enabled ? <>
                {privatePage.busy && <span role="status">正在加载…</span>}
                {(privatePage.cursor || privatePage.error) && <button type="button" data-testid="member-load-earlier"
                  disabled={privatePage.busy} onClick={privatePage.more} title={privatePage.error}
                  className="mt-2 text-xs text-accent">{privatePage.error?'读取失败，重试':'加载更早的消息'}</button>}
              </> : hasEarlier && <button type="button" data-testid="member-load-earlier" disabled={loadingEarlier}
                  onClick={onLoadEarlier} className="mt-2 text-xs text-accent">
                  {loadingEarlier ? '正在加载更早的消息…' : '加载更早的消息'}
              </button>}
            </details>
          </>
        )}
      </div>

      {/* 文件夹选择对话框（返工 12.6）：模态、`z-50` 盖住本视图顶栏（z-30）与管理页
          覆盖层（z-40）；确认走 `group.setWorkspace`（传播到所有在册成员）。 */}
      {editor === 'settings' && <GroupSettingsDialog groupId={group.id} dirty={roundCapDraft!==String(group.maxRounds ?? '') || assemblyDirty} onClose={closeEditor}>
          {!remote && (hasVideoHistory || progress.hasJobs || jobsOpen) && <details open={jobsOpen} onToggle={event => {
            setJobsOpen(event.currentTarget.open);
            if (!event.currentTarget.open) setVideoFocus(undefined);
          }} className="mb-3 min-w-0">
            <summary className="cursor-pointer py-1">视频生成记录</summary>
            {historyOpen && <div data-workspace-editor="videoGeneration" data-video-group={group.id} data-video-history="true">
              <VideoGenerationJobs key={videoFocus?.id ?? group.id} client={client} groupId={group.id} jobId={videoFocus?.id} focus={videoFocus}/>
            </div>}
          </details>}
          {!owner && <label className="mb-2 flex items-center gap-3 text-sm">
            群主
            <select aria-label="群主" data-testid="group-owner-select" value={group.ownerMemberId ?? ''}
              disabled={savingOwner || ownerControlState.setOwnerDisabled || !!(remote && externalOwner)}
              title={ownerControlState.reason ?? undefined}
              onChange={event => void applyOwner(event.target.value)}
              className="min-h-10 min-w-0 flex-1 rounded-card border border-line bg-bg px-2">
              {externalOwner && <option value={externalOwner.id}>外部 · {externalOwner.name}</option>}
              {!owner && <option disabled value="">请选择群主</option>}
              {activeMembers.map(member => <option key={member.id} value={member.id}>{member.name}</option>)}
            </select>
          </label>}
          {ownerControlState.reason && <p className="mb-2 text-xs text-muted">{ownerControlState.reason}</p>}
            <p
              className="text-xs text-muted [overflow-wrap:anywhere]"
              data-testid="group-owner-meaning"
              title={kOwnerMeaningText}
            >
              {kOwnerMeaningText}
            </p>
        <p className="mt-2 text-sm">{autoReplyMeaning}</p>
        {activeMembers.length > 1 && !externalOwner && <div className="mt-3 flex flex-wrap items-center gap-3">
            {/* 自发反应开关（change `group-reactive-mode` D10）：链运行中禁用。 */}
            <label className="flex items-center gap-1 text-xs text-muted">
              <input
                type="checkbox"
                data-testid="reactions-toggle"
                checked={group.reactionsEnabled}
                disabled={writesBlocked || chainRunning || togglingReactions}
                onChange={(event) => void toggleReactions(event.target.checked)}
              />
              允许成员主动接话
            </label>
            {/* 并行反应开关（change `group-parallel-reactions` D7）：与自发反应同排，
                链运行中禁用；新建组默认开、旧组升级后默认关。 */}
            {group.reactionsEnabled && <label className="flex items-center gap-1 text-xs text-muted">
              <input
                type="checkbox"
                data-testid="parallel-toggle"
                checked={group.parallelEnabled}
                disabled={writesBlocked || chainRunning || togglingParallel}
                onChange={(event) => void toggleParallel(event.target.checked)}
              />
              允许多名成员同时处理任务
            </label>}
            <details className="w-full text-xs text-muted"><summary className="cursor-pointer">
              每条消息最多讨论几轮 · {group.maxRounds ?? '默认 ' + kDefaultMaxReactionRounds} · 自定义
            </summary>
            <label className="flex items-center gap-1 text-xs text-muted">
              最多讨论轮数（1–100，留空恢复默认 100）
              <input
                type="number"
                min={kMinMaxReactionRounds}
                max={kMaxMaxReactionRounds}
                data-testid="group-round-cap"
                value={roundCapDraft}
                placeholder={`默认 ${kDefaultMaxReactionRounds}`}
                disabled={writesBlocked || chainRunning || savingRoundCap}
                onChange={(event) => setRoundCapDraft(event.target.value)}
                onKeyDown={event => { if (event.key === 'Enter') void saveRoundCap(); }}
                className="h-7 w-16 rounded-card border border-line bg-surface px-1 text-xs"
              />
            </label>
              <button type="button" disabled={writesBlocked || chainRunning || savingRoundCap} onClick={() => void saveRoundCap()}>保存轮数</button>
            </details>
        </div>}
          {group.workspaceIsolation && (
            <GroupWorkspaceSettings client={client} group={group} remote={remote} onReload={onReload} />
          )}
          <section
            className="mt-3 space-y-1 rounded-panel border border-line bg-surface p-3"
            data-testid="group-coordinator-isolation-section"
          >
            <h3 className="text-sm font-semibold">隔离开发子群（统筹群模式）</h3>
            <label className="flex flex-wrap items-center gap-2 text-xs text-muted">
              <input
                type="checkbox"
                data-testid="workspace-isolation-toggle"
                checked={Boolean(group.workspaceIsolationEnabled)}
                disabled={remote || writesBlocked || chainRunning || togglingIsolation || !group.workspace}
                onChange={(event) => void toggleWorkspaceIsolation(event.target.checked)}
              />
              允许拉起隔离工作区子群（统筹群模式）
            </label>
            <p className="text-xs text-muted">
              {remote
                ? '仅电脑端可修改统筹群隔离开发模式。'
                : !group.workspace
                  ? '请先绑定本地 Git 仓库工作目录后再开启。'
                  : '默认关闭；开启后本群统筹成员可通过受控工具拉起独立 Git Worktree 开发子群并合回主仓。'}
            </p>
          </section>
          <GroupAssemblySettings client={client} groupId={group.id}
            fragments={group.sharedFragments ?? []} loadWorkspace={group.loadWorkspaceInstructions ?? true}
            disabled={writesBlocked} onDirtyChange={setAssemblyDirty} onSaved={onReload} />
      </GroupSettingsDialog>}
      {editor==='retention' && keepMembers.length>0 && <KeepMessage avatars={memberAvatars} key={group.id+':'+keepId}
        client={client} sessionId={group.id} members={keepMembers} messageId={keepId}
        memberId={keepMembers.find(m=>m.id===selectedMemberId)?.id ?? keepMembers[0].id}
        onClose={closeEditor} />}
      {editor === 'member' && <AddMemberDialog key={group.id} client={client} groupId={group.id} commonNotes={group.commonNotes}
        templates={templates} summaries={templateSummaries} toolNames={toolNames}
        memberIds={activeMembers.map(m => m.id)} existingNames={[...activeMembers.map(m => m.name), ...(group.externalParticipants ?? []).filter(m => !m.revokedAt).map(m => m.name)]}
        offline={writesBlocked} onTemplatesChanged={onTemplatesChanged} onSaved={async () => {
          // The member is already stored: wait for the roster refresh before the
          // dialog closes; a failed reload goes to the group error banner so a
          // successful add never looks failed nor invites a duplicate submit.
          try {
            await onReload();
          } catch (reloadError) {
            onError(`成员已添加，但重拉组数据失败：${userErrorMessage(reloadError)}`);
          }
        }} onClose={closeEditor} />}
      {editor === 'announcement' && <AnnouncementEditor value={group.commonNotes ?? ''} onClose={closeEditor}
        onSave={async commonNotes => {
          if (writesBlocked) return; await client.request('group.update', { groupId: group.id, commonNotes });
          await onReload();
        }} />}
      {workspacePickerOpen && (
        <FolderPickerDialog
          title="选择群工作路径"
          initialPath={pickerStartPath(group.workspace)}
          listDirs={listWorkspaceDirs}
          onConfirm={applyWorkspace}
          onClose={() => navigation?.top === 'group-workspace'
            ? navigation.back('group-workspace') : setWorkspacePickerOpen(false)}
        />
      )}
    </div></ReferencePreview></GroupVideoHistory.Provider>
  );
}
