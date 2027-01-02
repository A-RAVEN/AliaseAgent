import { historyReader, historyCapability } from './chat/history';
// web 客户端入口装配（change `web-chat-screen`）：RPC ↔ 聊天视图状态 ↔ 壳层。
//
// 分工：
//   - 事件归约在 `chat/events.ts`（纯函数，vitest 覆盖流式语义与归一）；
//   - 渲染在 `chat/render.ts`（纯函数，修空气泡/去重）；
//   - 布局/滚动在 `components/MessageList.tsx`（puppeteer 覆盖）；
//   - 主区判定在 `layout/model.ts`（vitest）；
//   - 这里只做"接线"：连 WS、拉会话/分页、把事件塞进归约、把状态交给组件。
//
// change `group-chat-layout`：会话列表的宿主上提到 `ChatShell`（常驻左列），主区
// 按选中会话的 `kind` 切换；群加载带代次守卫，激活会话按统一清单重置旧状态。
import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState, useSyncExternalStore } from 'react';

import { applyAgentEvent, type AgentEventLike } from './chat/events';
import { formatTurnFailedNotice, userErrorMessage } from './chat/userError';
import { DraftStore } from './chat/drafts';
import { VideoPlayer, type VideoTarget } from './components/Video';
import { canShowEditor, inspectEditor, isEditor, type EditorRequest } from './workspaceEditor';
import { coreChatStorageScope } from './chat/coreStorage';
import type { Draft } from './components/Composer';
import { SendProgress } from './chat/SendProgress';
import { sendIsTerminal, SendTracker } from './chat/sendTracker';
import type { PendingImage } from './chat/attachments';
import {
  parseSendFailure,
  type SendFailureInfo,
  type SendOutcome,
} from './chat/send';
import {
  bridgeLatestPage,
  extendToTurnStart,
  loadEarlierPage,
  loadInitialPage,
  mergeGroupEarlierCursor,
  mergeGroupLatest,
  prependOlder,
  restoreMessages,
} from './chat/paging';
import { emptyChatView, type ChatView } from './chat/render';
import type { ToolImageParams, ToolImageResult } from './chat/toolImage';
import type { BrowserScreenshotParams, BrowserScreenshotResult } from './browser/panel';
import { ChatScreen } from './components/ChatScreen';
import { ChatShell } from './components/ChatShell';
import { PhoneNavigation, usePhoneNavigation } from './layout/phoneNavigation';
import { GlobalSettingsMenu } from './components/GlobalSettingsMenu';
import { FeedbackPanel, copyTextWithFallback } from './components/FeedbackPanel';
import { MobileAccess } from './components/MobileAccess';
import { GeneratedImageClient, ReadChatAttachment } from './components/GeneratedImage';
import { isPhoneViewport } from './layout/phone';
import { SessionList } from './components/SessionList';
import {
  emptySessionReadState,
  ensureReadBaseline,
  loadSessionReadState,
  markSessionRead,
  saveSessionReadState,
  type SessionReadState,
} from './components/sidebarStatus';
import { UserAvatarBlock } from './components/UserAvatarBlock';
import type { AvatarData } from './components/Avatar';
import { GroupView, type GroupComposerDraft } from './group/GroupView';
import { mergeMemberToolEvent, removePersistedMemberTools, type MemberLiveTool } from './group/memberPrivate';
import { backgroundJobAdvanced, currentJobs, mergeBackgroundJobs, mergeGroupActivities, mergeRunningSteps, mergeWorkEvents, readRunningStep, reconcileBackgroundJobs, reconcileRunningSteps, runningProgressAdvanced, type GroupActivity, type WorkRecord } from './group/activity';
import { RefreshLane, SnapshotQueue, invalidateRunning } from './group/refresh';
import {
  splitGroupMessages,
  type MemberSnapshotState,
} from './group/model';
import { workspaceMode } from './layout/model';
import { ProvidersPage } from './components/ProvidersPage';
import { ConfiguredCreation, SavedPrompt } from './components/PromptLibrary';
import { SavedCompaction } from './components/CompactionPreview';
import { TemplatesPage } from './components/TemplatesPage';
import { Wizard } from './components/Wizard';
import { parseAgentSwitchError, type AgentSwitchFailure } from './manage/logic';
import { resolveAvatar } from './avatars/resolve';
import {
  RpcClient,
  readBackgroundJob,
  type AgentEvent,
  type BackgroundJob,
  type CallerPresenceEvent,
  type CallerSummary,
  type ConfigGetResult,
  type ConnectionStatus,
  type Profile,
  type RolePreset,
  type Session,
  type GroupChainResult,
  type GroupListResult,
  type GroupRestoreResult,
  type GroupSummary,
  type GroupViewResult,
  type Message,
  type RunningStep,

  type SessionListResult,
  type SessionResult,
  type SessionSwitchResult,
  type SnapshotEventData,
  type TemplateListResult,
  type TemplateSummary,
  type WorkspaceTarget,
  RpcNotSentError,
} from './protocol';
import { layoutConfig } from './tokens';
import { workspaceDirsParams, type WorkspaceDirsResult } from './workspace/picker';

// 聊天屏一次向核心要多少条历史：**调用方的显示选择**（pageSize 由请求方必填，
// 核心不提供默认值），不是核心的隐藏默认页大小。
const HISTORY_PAGE_SIZE = 30;

function newestPersistedSeq(messages: ChatView['messages']): number | undefined {
  for (let index = messages.length - 1; index >= 0; index--) {
    const seq = messages[index].seq;
    if (typeof seq === 'number') return seq;
  }
  return undefined;
}

const remoteMobile = !!document.querySelector('meta[name="aliasagent-mobile-access"]');
async function renewMobile(current: () => boolean) {
  document.documentElement.dataset.aliasagentMobile = 'reconnecting';
  const result = await fetch('/pair/renew', { method:'POST', cache:'no-store' });
  if (result.status === 401 && (await result.text()) === 'pairing_required') {
    if (!current()) return;
    document.documentElement.dataset.aliasagentMobile = 'unauthorized';
    location.replace('/pair');
    throw new Error('设备需要重新配对');
  }
  if (result.status !== 204) throw new Error('移动访问暂时不可用');
}
const coreWsUrl: string = remoteMobile ? `wss://${location.host}/ws` :
  (import.meta.env.VITE_CORE_WS as string | undefined) ??
  `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`;
type CoreIdentity = { historyChunks?:boolean; atomicGroupCreate?: boolean; groupCreateStatus?: boolean; profile?: string; dataRoot?: string; sessionListEvents?: boolean };

type WorkspaceRequest = { destination: WorkspaceTarget; isCurrent: () => boolean };
const workspaceEnabled = !remoteMobile || import.meta.env.MODE === 'paired-acceptance';

function createChatStorage(client: RpcClient, scope: string | undefined, isVerified: () => boolean) {
  const request = <T,>(method: string, params?: Record<string, unknown>): Promise<T> =>
    isVerified()
      ? client.request<T>(method, params)
      : Promise.reject(new RpcNotSentError('WebSocket 未连接'));
  const singleDrafts = new DraftStore<Draft>(scope ? {
    key: 'aliasagent:single-drafts:' + scope,
    snapshot: (draft) => draft.input || draft.images.length ? { ...draft, attachError: null } : undefined,
  } : undefined);
  const groupDrafts = new DraftStore<GroupComposerDraft>(scope ? {
    key: 'aliasagent:group-drafts:' + scope,
    snapshot: (draft) => draft.text || draft.speaker || draft.images?.length || draft.migrated ? draft : undefined,
  } : undefined);
  // A consumed legacy draft must not reappear on the next reconnect.
  for (const [id, draft] of singleDrafts.getSnapshot()) {
    if (!groupDrafts.getSnapshot().has(id)) {
      groupDrafts.update(id, () => ({ text: draft.input, images: draft.images, speaker: '', migrated: true }));
    }
  }
  return {
    scope,
    request,
    sends: new SendTracker(request, scope && `aliasagent:pending-sends:${scope}`),
    singleDrafts, groupDrafts,
  };
}

function errorText(error: unknown): string {
  return userErrorMessage(error);
}

/**
 * 群聊主区占位（change `group-chat-layout` D2）：摘要或首屏消息未齐时显示。
 *
 * `message.query` 失败时占位保留、错误可归因；不得用空时间线冒充加载完成。
 */
function GroupLoading({ error }: { error: string | null }) {
  return (
    <div className="flex h-full min-h-0 flex-col bg-bg text-fg">
      {error && (
        <div
          data-testid="group-loading-error"
          className="border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm text-danger"
        >
          {error}
        </div>
      )}
      <div
        data-testid="group-loading"
        className="flex min-h-0 flex-1 items-center justify-center px-4 py-3 text-sm text-muted"
      >
        正在加载群聊…
      </div>
    </div>
  );
}

export const MAX_ATTACHMENT_DATA_URLS = 128;

/**
 * Insert or refresh an attachment data URL while bounding total entries.
 * Active avatar paths in `protectedPaths` are never evicted so user and
 * template avatars do not regress to identicons under long image histories.
 */
export function insertBoundedAttachment(
  previous: Record<string, string | null>,
  path: string,
  value: string | null,
  protectedPaths: ReadonlySet<string>,
  limit = MAX_ATTACHMENT_DATA_URLS,
): { next: Record<string, string | null>; evicted: string[] } {
  const next: Record<string, string | null> = {};
  for (const [key, entry] of Object.entries(previous)) {
    if (key !== path) next[key] = entry;
  }
  next[path] = value;
  const evicted: string[] = [];
  const keys = Object.keys(next);
  let excess = keys.length - limit;
  if (excess > 0) {
    for (const key of keys) {
      if (excess <= 0) break;
      if (key === path || protectedPaths.has(key)) continue;
      delete next[key];
      evicted.push(key);
      excess -= 1;
    }
  }
  return { next, evicted };
}

export default function App() {
  // 重连/心跳四参数来自 tokens（可配、有文档键表），不在这里写数字。
  const client = useMemo(() => new RpcClient({
    config: layoutConfig,
    beforeConnect: remoteMobile ? renewMobile : undefined,
    // Remote views opt into workspace navigation only in the paired QA bundle.
    allowWorkspaceShow: workspaceEnabled,
    inspectEditor,
  }), []);
  const [storage, setStorage] = useState(() => createChatStorage(client, undefined, () => false));
  const knownStorage = useRef<typeof storage | null>(null);
  const verifiedStorage = useRef<typeof storage | null>(null);
  const initializedStorage = useRef<typeof storage | null>(null);
  const { sends: sendTracker, singleDrafts, groupDrafts } = storage;
  const trackedSends = useSyncExternalStore(sendTracker.subscribe, sendTracker.getSnapshot);
  const [status, setStatus] = useState<ConnectionStatus>('connecting');
  const [sessions, setSessions] = useState<Session[]>([]);
  const sessionsRef = useRef<Session[]>([]);
  sessionsRef.current = sessions;
  const [externalCallers, setExternalCallers] = useState<CallerSummary[]>([]);
  /**
   * 已归档群（change `add-isolated-caller-group-lifecycle` D5 / D6）：
   * `archivedCount` 来自核心顶层字段（恒返回），`archivedSessions` 仅在展开归档区、
   * 选中已归档群或 `workspace.show` 回退时按需加载。
   */
  const [archivedCount, setArchivedCount] = useState(0);
  const [archivedSessions, setArchivedSessions] = useState<Session[]>([]);
  const archivedSessionsRef = useRef<Session[]>([]);
  archivedSessionsRef.current = archivedSessions;
  const archivedCountRef = useRef(0);
  const [archivedLoading, setArchivedLoading] = useState(false);
  const [sessionReadState, setSessionReadState] = useState<SessionReadState>(emptySessionReadState);
  const sessionReadScopeRef = useRef<string | null>(null);
  const workspaceAttachedRef = useRef(false);
  const [documentVisible, setDocumentVisible] = useState<boolean>(
    () => typeof document === 'undefined' || document.visibilityState === 'visible',
  );
  const updateSessionReadState = useCallback(
    (updater: (previous: SessionReadState) => SessionReadState) => {
      setSessionReadState((previous) => {
        const next = updater(previous);
        if (next !== previous) saveSessionReadState(sessionReadScopeRef.current, next);
        return next;
      });
    },
    [],
  );
  const [currentSessionId, setCurrentSessionId] = useState<string | null>(null);
  const [creatingSession, setCreatingSession] = useState(false);
  const creatingSessionRef = useRef(false);
  const [memberTarget, setMemberTarget] = useState<{ groupId: string; memberId: string; sourceRef?: string } | null>(null);
  const [previewTemplate, setPreviewTemplate] = useState<string>();
  const [workspaceRequest, setWorkspaceRequest] = useState<WorkspaceRequest | null>(null);
  const [videoCommand,setVideoCommand]=useState<VideoTarget>();
  const [editorRequest, setEditorRequest] = useState<EditorRequest>();
  const hasSessionListEvents = useRef(false);
  const [view, setView] = useState<ChatView>(emptyChatView);
  const [earlierCursor, setEarlierCursor] = useState<number | null>(null);
  const [loadingEarlier, setLoadingEarlier] = useState(false);
  const [snapshot, setSnapshot] = useState<SnapshotEventData | null>(null);
  const [skillFailures, setSkillFailures] = useState<string[]>([]);
  const [metering, setMetering] = useState<Record<string, unknown> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const atomicCreation = useRef(false);
  const connectionEpoch = useRef(0);
  const [creationReady, setCreationReady] = useState(false);
  const [templates, setTemplates] = useState<string[]>([]);
  const templateRequest = useRef(0);
  const profileRequest = useRef(0);
  const groupOptionsRequest = useRef(0);
  const avatarPathsRef = useRef<Set<string>>(new Set());
  const [capabilityRevision, refreshCapability] = useState(0);
  const [switchFailure, setSwitchFailure] = useState<AgentSwitchFailure | null>(null);
  const [attachmentDataUrls, setAttachmentDataUrls] = useState<Record<string, string | null>>({});
  const [imageCapability, setImageCapability] = useState<{
    sessionId: string; templateName: string; supported: boolean;
  } | null>(null);
  const capabilityRequest = useRef(0);
  // 用户资料与模板摘要（change `chat-bubbles-avatars`）：头像路径从这两处来。
  const [profile, setProfile] = useState<Profile | null>(null);
  const [profileError, setProfileError] = useState<string | null>(null);
  // 浏览器按需截图的轮询间隔（change `browser-headless-panel`）：来自 config.get 的
  // `browser.screenshot.intervalMs`；null = 没读到（浮窗用兜底值，不假装读到了配置）。
  const [browserScreenshotIntervalMs, setBrowserScreenshotIntervalMs] =
    useState<number | null>(null);
  const [templateSummaries, setTemplateSummaries] = useState<TemplateSummary[]>([]);
  // `template.list` 只读角色预设（含统筹群 `coordinator-*`）：透传给建群表单。
  const [rolePresets, setRolePresets] = useState<RolePreset[]>([]);
  const [panel, setPanel] = useState<'providers' | 'templates' | 'configure-create' | 'mobile-access' | 'feedback' | null>(
    location.pathname === '/mobile-access' ? 'mobile-access' : null,
  );
  const [guideCopyState, setGuideCopyState] = useState<'idle' | 'copied' | 'failed'>('idle');
  const handleCopyExternalGuide = async () => {
    try {
      const res = await client.request<{ prompt: string }>('external.guide', {});
      const ok = await copyTextWithFallback(res.prompt);
      setGuideCopyState(ok ? 'copied' : 'failed');
    } catch {
      setGuideCopyState('failed');
    }
    window.setTimeout(() => setGuideCopyState('idle'), 2000);
  };
  const phoneNavigation = usePhoneNavigation();
  const readingSequences = phoneNavigation.readingSequences.current;
  const openPanel = (next: NonNullable<typeof panel>) => {
    if (!window.dispatchEvent(new Event('aliasagent:leave-template', {cancelable:true}))) return;
    setPreviewTemplate(undefined);
    phoneNavigation.open({ name: next, enter: () => setPanel(next), leave: () => setPanel(null) });
  };
  const closePanel = () => {
    if (panel && phoneNavigation.phone) phoneNavigation.back(panel);
    else setPanel(null);
  };
  const openPhoneChat = (session: Session, configured = false) => {
    if (!phoneNavigation.phone) {
      if (configured) setPanel(null);
      return;
    }
    phoneNavigation.open({
      name: 'chat',
      enter: () => {
        refreshChatConfiguration();
        if (currentSessionIdRef.current !== session.id) void activateSession(session);
      },
    }, configured);
  };
  useEffect(() => {
    if (location.pathname === '/mobile-access' && phoneNavigation.phone) openPanel('mobile-access');
  }, []);
  useEffect(() => {
    if (!panel || phoneNavigation.phone) return;
    return phoneNavigation.registerDesktopLayer({ name: panel, leave: () => setPanel(null) }, 5);
  }, [panel, phoneNavigation.phone]);
  const previousPhone = useRef(phoneNavigation.phone);
  useEffect(() => {
    const enteringPhone = !previousPhone.current && phoneNavigation.phone;
    previousPhone.current = phoneNavigation.phone;
    if (!enteringPhone || phoneNavigation.main) return;
    if (currentSessionIdRef.current) phoneNavigation.open({ name: 'chat' });
    if (panel) openPanel(panel);
  }, [phoneNavigation.phone]);
  const [configMissing, setConfigMissing] = useState(false);
  // 群视图状态（change `agent-group-chat`）：组成员、**原始消息列表**（分页的单一来源）、
  // 成员快照。时间线与成员视图由 `splitGroupMessages` 从同一份列表派生 —— 上翻补页时
  // 两处同步补、按 author/visibility 归位、不丢不重。
  const [groupSummary, setGroupSummary] = useState<GroupSummary | null>(null);
  const [groupLiveTools, setGroupLiveTools] = useState<Record<string, MemberLiveTool>>({});
  const [workEvents, setWorkEvents] = useState<WorkRecord[]>([]);
  const [groupActivities, setGroupActivities] = useState<GroupActivity[]>([]);
  const [groupMessages, setGroupMessages] = useState<Message[]>([]);
  const liveMessages = useRef(groupMessages);
  liveMessages.current = groupMessages;
  const highWater = useRef<{ sessionId: string | null; seq?: number }>({ sessionId: null });
  const [groupEarlierCursor, setGroupEarlierCursor] = useState<number | null>(null);
  const [groupLoadingEarlier, setGroupLoadingEarlier] = useState(false);
  const [earlierError,setEarlierError] = useState('');
  const loadingPage = useRef<symbol | null>(null);
  const [groupSnapshots, setGroupSnapshots] = useState<Record<string, MemberSnapshotState>>({});
  // 首屏消息是否已就绪：与 `groupSummary` 一起提交，占位以它为准（D2）。
  const [groupFirstPageReady, setGroupFirstPageReady] = useState(false);
  const [groupToolNames, setGroupToolNames] = useState<string[]>([]);
  const [groupEfforts, setGroupEfforts] = useState<string[]>([]);
  // 正在流式的成员 id（change `group-reactive-mode` D10）：`agent.streaming` 事件按
  // `memberId` 记，驱动成员卡片的「正在反应…」与取消按钮的可用性。断线重连后它清空，
  // 但 `group.list` 的 `busy` / `runningMemberId` 仍能恢复「链在跑」的判断。
  const [groupStreamingMembers, setGroupStreamingMembers] = useState<string[]>([]);
  const [groupMemberPhases, setGroupMemberPhases] = useState<Record<string, string>>({});
  // 当前 / 最近一条链（change `group-reactive-mode` R.4）：`group.chain` 重拉 + 事件驱动。
  // 它让「发送态」在 `started` 后立即解除，同时仍能显示「链在跑」并启用取消。
  const [groupChain, setGroupChain] = useState<GroupChainResult | null>(null);
  // 当前群的运行中成员步（change `improve-member-retry-visibility-and-skip` 阶段 O2）：
  // `group.step.progress` 实时维护；切群/重连/终态/`group.step.changed` 时清理，
  // 具体值以 `group.chain.runningSteps` 为准。
  const [groupRunningSteps, setGroupRunningSteps] = useState<RunningStep[]>([]);
  // `group.chain.completed` 事件计数：只在事件到达时给一次性提示（刷新不显示）。
  const [groupChainCompletedTick, setGroupChainCompletedTick] = useState(0);
  const currentSessionIdRef = useRef<string | null>(null);
  const pendingOpenGroupRef = useRef<string | null>(
    (() => {
      if (typeof window === 'undefined') return null;
      const value = new URLSearchParams(window.location.search).get('openGroup')?.trim();
      return value ? value : null;
    })(),
  );
  // 群加载请求代次（D2）：每次 `loadGroup` 自增，过期响应在每个 await 后丢弃。
  const loadGenerationRef = useRef(0);
  const lane = useRef(new RefreshLane());
  const snapshotQueue = useRef<SnapshotQueue | null>(null);
  const roster = useRef<GroupSummary | null>(null);
  const chainLoaded = useRef(false);
  // 只为新尝试和实际计数增长递增，重复事件或计时刷新不能阻止快照移除旧步。
  const runningCounter = useRef(0);
  // 真正存活的活跃步：同步维护（state 只用于渲染），所有 ref 写入都在 React updater 外，
  // 不存在 updater 多次执行或延迟提交导致的竞态。
  const runningActive = useRef<RunningStep[]>([]);
  // 已结束或被新尝试替换的步键（`stepId:attemptId`，仅当前群作用域）：迟到进度与旧快照里
  // 的这些步不得复活，也不得覆盖同 stepId 的新尝试；只在切群/重连等完整重置时清空。
  const runningRetired = useRef<Set<string>>(new Set());
  const runningSeen = useRef<Map<string, number>>(new Map());
  // 完整重置代次：重置前发出的 `group.chain` 回包作废。
  const runningEpoch = useRef(0);
  // 链快照请求序号：后发起的 `group.chain` 请求覆盖先前的，迟到旧回包不覆盖新状态。
  const chainRequest = useRef(0);
  const runningKey = useCallback((step: RunningStep) => step.stepId + ':' + step.attemptId, []);
  const commitRunningSteps = useCallback((next: RunningStep[]) => {
    const keep = new Set(next.map(runningKey));
    for (const step of runningActive.current) {
      const key = runningKey(step);
      if (!keep.has(key)) {
        runningRetired.current.add(key);
        runningSeen.current.delete(key);
      }
    }
    runningActive.current = next;
    setGroupRunningSteps(next);
  }, [runningKey]);
  // 仅在切群/重连/重置组视图时调用；单步结束与链终态都不是完整重置。
  const clearRunningSteps = useCallback(() => {
    runningEpoch.current += 1;
    runningActive.current = [];
    runningRetired.current.clear();
    runningSeen.current.clear();
    setGroupRunningSteps([]);
  }, []);
  // 当前群的在途后台作业（阶段 Q2 / D3）：无正文元数据，独立于 `runningSteps` 协调。
  // `group.job.progress` 实时维护，`group.chain.backgroundJobs` 快照按代次协调，
  // 终态清除事件（`terminal: true`）与链终态立即移除并记入失效集，迟到事件不得复活。
  const [groupBackgroundJobs, setGroupBackgroundJobs] = useState<BackgroundJob[]>([]);
  const jobCounter = useRef(0);
  const jobActive = useRef<BackgroundJob[]>([]);
  const jobRetired = useRef<Set<string>>(new Set());
  const jobSeen = useRef<Map<string, number>>(new Map());
  const commitBackgroundJobs = useCallback((next: BackgroundJob[]) => {
    const keep = new Set(next.map((job) => job.jobId));
    for (const job of jobActive.current) {
      if (!keep.has(job.jobId)) {
        jobRetired.current.add(job.jobId);
        jobSeen.current.delete(job.jobId);
      }
    }
    jobActive.current = next;
    setGroupBackgroundJobs(next);
  }, []);
  /**
   * 单个后台作业终态的唯一清除出口（阶段 Q2）：
   * `group.job.progress` 的 `terminal: true` 与 `command.settled` 共用。
   * 即使该作业还没有过活跃行（终态先于首帧）也记入失效集，
   * 使迟到的 `group.job.progress` 与旧 `group.chain` 快照都不得让它复活；
   * 只影响传入的 `jobId`，不碰其他并发作业。
   */
  const retireBackgroundJob = useCallback((jobId: string) => {
    jobRetired.current.add(jobId);
    jobSeen.current.delete(jobId);
    if (!jobActive.current.some((job) => job.jobId === jobId)) return;
    const next = jobActive.current.filter((job) => job.jobId !== jobId);
    jobActive.current = next;
    setGroupBackgroundJobs(next);
  }, []);
  // 仅在切群/重连/重置组视图时调用（连失效集一起清）。
  const clearBackgroundJobs = useCallback(() => {
    jobActive.current = [];
    jobRetired.current.clear();
    jobSeen.current.clear();
    setGroupBackgroundJobs([]);
  }, []);
  const [runningUnknown, setRunningUnknown] = useState(false);
  const resetGroupReads = useCallback(() => {
    loadGenerationRef.current++;
    lane.current = new RefreshLane();
    snapshotQueue.current?.close();
    snapshotQueue.current = null;
    roster.current = null;
    chainLoaded.current = false;
    setGroupSnapshots({});
    setGroupSummary(invalidateRunning);
    setGroupChain(null);
    clearRunningSteps();
    clearBackgroundJobs();
    setGroupStreamingMembers([]);
    setGroupMemberPhases({});
    setRunningUnknown(true);
  }, [clearRunningSteps, clearBackgroundJobs]);
  const requestedAttachments = useRef<Set<string>>(new Set());
  // 单聊发送与停止（change `improve-chat-tool-experience` 4.1）：
  //   - 在途发送按会话各一份；回执按提交快照与会话核对，跨会话不串；
  //   - 终态（用户消息已接收）之前显示停止；已请求停止但未收到终态时显示停止中。
  const [sendFailures, setSendFailures] = useState<Record<string, SendFailureInfo>>({});
  const [stoppingSessionIds, setStoppingSessionIds] = useState<string[]>([]);
  const [stopErrors, setStopErrors] = useState<Record<string, string>>({});
  const [cancelledSessions, setCancelledSessions] = useState<string[]>([]);
  const stopRequestsRef = useRef<Set<string>>(new Set());
  const cancelAcceptedRef = useRef<Set<string>>(new Set());

  currentSessionIdRef.current = currentSessionId;
  // 当前群可能已被软归档：从活跃列表与归档列表统一解析，不误判为已删除。
  const currentSession = sessions.find((session) => session.id === currentSessionId)
    ?? archivedSessions.find((session) => session.id === currentSessionId)
    ?? null;
  const currentAgentType = currentSession?.agentType ?? null;
  const mode = workspaceMode(currentSession);
  const currentTemplateTools = useMemo(
    () => templateSummaries.find((template) => template.name === currentAgentType)?.tools ?? [],
    [templateSummaries, currentAgentType],
  );
  const currentSendFailure =
    currentSessionId === null ? null : sendFailures[currentSessionId] ?? null;
  const currentStopError =
    currentSessionId === null ? null : stopErrors[currentSessionId] ?? null;
  const sessionSends = trackedSends.filter((send) => send.sessionId === currentSessionId);
  const blockedSend = sessionSends.some((send) =>
    ['uploading', 'sending', 'checking', 'retry'].includes(send.phase));
  const running = view.isStreaming || sessionSends.some((send) =>
    send.method === 'agent.send' && ['sending', 'accepted'].includes(send.phase));
  const progressMessages = mode === 'group' ? groupMessages : view.messages;
  highWater.current = { sessionId: currentSessionId, seq: newestPersistedSeq(progressMessages) };
  const messageSeqs = new Set(progressMessages.flatMap((message) =>
    typeof message.seq === 'number' ? [message.seq] : []));
  const failedWorkSends = new Set(currentJobs(workEvents)
    .flatMap(event => event.state === 'failed' && event.clientSendId ? [event.clientSendId] : []));
  const renderSendProgress = (sends: typeof sessionSends) => <SendProgress tracker={sendTracker} sends={sends}
    chain={mode === 'group' ? groupChain : null}
    failedWorkSends={failedWorkSends}
    online={status === 'open'}
    messageSeqs={messageSeqs} />;
  const sendProgress = renderSendProgress(sessionSends.filter((send) =>
    send.userSeq == null || (!messageSeqs.has(send.userSeq) && !sendIsTerminal(send))));
  const sendProgressForMessage = (seq: number) => {
    const sends = sessionSends.filter((send) => send.userSeq === seq);
    return sends.length > 0 ? renderSendProgress(sends) : null;
  };
  const stopping =
    currentSessionId !== null && stoppingSessionIds.includes(currentSessionId);
  const cancelled =
    currentSessionId !== null && cancelledSessions.includes(currentSessionId);

  const clearSendFailure = useCallback((sessionId: string) => {
    setSendFailures((previous) => {
      if (!Object.prototype.hasOwnProperty.call(previous, sessionId)) return previous;
      const next = { ...previous };
      delete next[sessionId];
      return next;
    });
  }, []);

  /** 配置文件是否存在：不存在 ⇒ 打开首启向导（design D2 / D11）。 */
  const checkConfig = useCallback(async (isCurrent?: () => boolean) => {
    const scope = verifiedStorage.current;
    const canUpdate = () => scope !== null && verifiedStorage.current === scope && (isCurrent?.() ?? true);
    try {
      const result = await client.request<ConfigGetResult>('config.get');
      if (!canUpdate()) return false;
      setConfigMissing(result.missing === true);
      return result.missing === false;
    } catch {
      if (!isCurrent && canUpdate()) setConfigMissing(false);
      return false;
    }
  }, [client]);

  const imagesSupported = status === 'open' && imageCapability &&
    imageCapability.sessionId === currentSessionId && imageCapability.templateName === currentAgentType
      ? imageCapability.supported : null;
  const loadImagesSupported = useCallback(async () => {
    const request = ++capabilityRequest.current;
    setImageCapability(null);
    if (status !== 'open' || !currentSessionId || !currentAgentType || mode !== 'chat') return;
    try {
      const capability = await client.request<{ templateName: string; imagesSupported: boolean }>(
        'session.imageCapability', { sessionId: currentSessionId },
      );
      if (request === capabilityRequest.current && capability.templateName === currentAgentType &&
          typeof capability.imagesSupported === 'boolean') {
        setImageCapability({ sessionId: currentSessionId, templateName: currentAgentType,
          supported: capability.imagesSupported });
      }
    } catch {
      // The composer keeps the pending attachment and offers a capability refresh.
    }
  }, [client, currentAgentType, currentSessionId, mode, status]);

  /** 历史附件：逐条 `attachment.read` 取字节（文件丢失记为 null ⇒ 显示「图片已丢失」）。 */
  const resolveAttachments = useCallback(
    async (paths: string[], retry = false) => {
      for (const path of paths) {
        if (retry) requestedAttachments.current.delete(path);
        if (!path || requestedAttachments.current.has(path)) continue;
        requestedAttachments.current.add(path);
        try {
          const result = await client.request<{ base64: string; mediaType: string }>(
            'attachment.read',
            { path },
          );
          const dataUrl = `data:${result.mediaType};base64,${result.base64}`;
          setAttachmentDataUrls((previous) => {
            const { next, evicted } = insertBoundedAttachment(
              previous,
              path,
              dataUrl,
              avatarPathsRef.current,
            );
            for (const removed of evicted) requestedAttachments.current.delete(removed);
            return next;
          });
        } catch {
          setAttachmentDataUrls((previous) => {
            const { next, evicted } = insertBoundedAttachment(
              previous,
              path,
              null,
              avatarPathsRef.current,
            );
            for (const removed of evicted) requestedAttachments.current.delete(removed);
            return next;
          });
        }
      }
    },
    [client],
  );

  /** 模板名列表（会话侧栏的切换下拉用）；核心没提供 `template.list` 时明确提示。 */
  const loadTemplates = useCallback(async (preserveOnError = false) => {
    const request = ++templateRequest.current;
    const scope = verifiedStorage.current;
    const isCurrent = () => request === templateRequest.current && scope === verifiedStorage.current;
    try {
      const result = await client.request<TemplateListResult>('template.list');
      if (!isCurrent()) return;
      setTemplates(result.templates.map((template) => template.name));
      // 模板摘要留着建"模板 → 上传头像路径"映射（design D2：头像数据来源不改 RPC）。
      setTemplateSummaries(result.templates);
      setRolePresets(result.rolePresets ?? []);
    } catch (templateError: unknown) {
      if (!isCurrent() || preserveOnError) return;
      setTemplates([]);
      setTemplateSummaries([]);
      setRolePresets([]);
      setNotice(`模板列表不可用：${errorText(templateError)}`);
    }
  }, [client]);

  const refreshChatConfiguration = useCallback(() => {
    if (!verifiedStorage.current) return;
    void loadTemplates(true);
    capabilityRequest.current++;
    setImageCapability(null);
    refreshCapability((revision) => revision + 1);
  }, [loadTemplates]);

  /**
   * 用户资料（`config.get` 的 `profile`）。
   *
   * 失败**必须可见**（侧栏用户头像块显示「头像资料读取失败：…」并可重试，D8），
   * 但不得挡住聊天屏 / 群视图 —— 这里只记错误文本，不抛给上层。
   */
  const loadProfile = useCallback(async () => {
    const request = ++profileRequest.current;
    const scope = verifiedStorage.current;
    const isCurrent = () => request === profileRequest.current && scope === verifiedStorage.current;
    try {
      const result = await client.request<ConfigGetResult>('config.get');
      if (!isCurrent()) return;
      setProfile(result.profile ?? null);
      const interval = result.browser?.screenshot?.intervalMs;
      setBrowserScreenshotIntervalMs(
        typeof interval === 'number' && Number.isFinite(interval) && interval > 0
          ? interval
          : null,
      );
      setProfileError(null);
    } catch (profileLoadError: unknown) {
      if (!isCurrent()) return;
      setProfile(null);
      setBrowserScreenshotIntervalMs(null);
      setProfileError(errorText(profileLoadError));
    }
  }, [client]);

  /** 「看页面」浮窗的截图 RPC（change `browser-headless-panel` 6.3）：App 持有 client，
   * 组件只消费注入的函数；失败以异常/载荷原样上抛，由浮窗显示可归因错误态。 */
  const requestBrowserScreenshot = useCallback(
    (params: BrowserScreenshotParams) =>
      client.request<BrowserScreenshotResult>('browser.screenshot', { ...params }),
    [client],
  );

  /**
   * 工具结果图片的受控读取（change `improve-chat-tool-experience` 3.3）。
   *
   * 只发会话 + 工具活动身份，**不发路径**；核心按已保存活动里的 `image.path`
   * 读文件并核对成员归属。页面因此无法借这个消息路径读取任意本地图片。
   */
  const requestToolImage = useCallback(
    (params: ToolImageParams) =>
      client.request<ToolImageResult>('attachment.read', { ...params }),
    [client],
  );

  /**
   * 首屏锚定最新一页（design D10：anchor=tail，不是最旧页），再按轮次补全
   * （design D1）：页首落在轮次中段时续取更早页，直到纳入该轮 user 消息。
   */
  const loadLatestPage = useCallback(
    async (sessionId: string) => {
      try {
        const generation = loadGenerationRef.current;
        const isCurrent = () => currentSessionIdRef.current === sessionId &&
          loadGenerationRef.current === generation;
        const tail = await loadInitialPage(
          historyReader(client),
          sessionId,
          HISTORY_PAGE_SIZE,
        );
        const pages = await bridgeLatestPage(tail, readingSequences.get(sessionId),
          before => loadEarlierPage(
            historyReader(client),
            sessionId, HISTORY_PAGE_SIZE, before,
          ), isCurrent);
        if (!isCurrent()) return;
        // 轮次对齐（D1）：任何轮次都不被切在已加载/未加载边界上，工具卡归属才稳定。
        const page = await extendToTurnStart({
          ...tail,
          messages: pages.flatMap(part => part.messages),
          earlierCursor: pages[0].earlierCursor,
        }, (beforeSeq) =>
          loadEarlierPage(
            historyReader(client),
            sessionId,
            HISTORY_PAGE_SIZE,
            beforeSeq,
          ),
        );
        // 切会话竞态：晚到的旧页不得挂到新会话下（change `group-chat-layout` D2）。
        if (!isCurrent()) return;
        setView({ ...emptyChatView, messages: page.messages });
        setEarlierCursor(page.earlierCursor);
        setLoadingEarlier(false);
      } catch (loadError: unknown) {
        // R.1：加载失败必须有可归因出口（不能变成 unhandled rejection 或静默空白）。
        // catch 里同样核对当前会话：旧会话的失败不得挂到新会话。
        if (currentSessionIdRef.current !== sessionId) return;
        setError(`加载会话失败：${errorText(loadError)}`);
      }
    },
    [client, readingSequences],
  );

  /**
   * 上翻加载更早一页（反向游标 prevCursor；顺序由 MessageList 保持位置）。
   * 同样按轮次补全（design D1）：新页页首落在轮次中段时继续取更早页。
   */
  const loadEarlier = useCallback(async () => {
    const sessionId = currentSessionIdRef.current;
    if (!sessionId || earlierCursor === null || loadingEarlier) return;
    setLoadingEarlier(true);
    try {
      const earlier = await loadEarlierPage(
        historyReader(client),
        sessionId,
        HISTORY_PAGE_SIZE,
        earlierCursor,
      );
      const page = await extendToTurnStart(earlier, (beforeSeq) =>
        loadEarlierPage(
          historyReader(client),
          sessionId,
          HISTORY_PAGE_SIZE,
          beforeSeq,
        ),
      );
      if (currentSessionIdRef.current !== sessionId) return;
      setView((previous) => ({
        ...previous,
        messages: prependOlder(previous.messages, page.messages),
      }));
      setEarlierCursor(page.earlierCursor);
    } catch (loadError: unknown) {
      setError(errorText(loadError));
    } finally {
      setLoadingEarlier(false);
    }
  }, [client, earlierCursor, loadingEarlier]);

  useEffect(() => {
    setGroupLiveTools((previous) => removePersistedMemberTools(previous, groupMessages));
  }, [groupMessages]);

  const groupSplit = useMemo(
    () => splitGroupMessages(groupMessages, groupSummary?.members ?? []),
    [groupMessages, groupSummary],
  );

  const loadGroup = useCallback(
    (sessionId: string, options: { preserveLoadedContent?: boolean } = {}): Promise<boolean> => {
      if (currentSessionIdRef.current !== sessionId) return Promise.resolve(false);
      const scope = lane.current;
      return scope.request(async () => {
        if (currentSessionIdRef.current !== sessionId || lane.current !== scope) return false;
        const preserveLoadedContent = options.preserveLoadedContent === true;
        const lastSeenSeq = highWater.current.sessionId === sessionId ? highWater.current.seq : undefined;
        const generation = ++loadGenerationRef.current;
        const isCurrent = () =>
          generation === loadGenerationRef.current &&
          currentSessionIdRef.current === sessionId;
        let listed = false;
        try {
          // 成功拉到组数据前先清掉上一次的错误横幅（组模式下它是唯一错误出口）。
          setError(null);
          // 配对移动端被核心禁止归档查询（`includeArchived`/`archivedOnly` 会得 `-32602`），
          // 所以只在桌面端带归档参数；移动端永远只查活跃列表。
          const list = await client.request<GroupListResult>(
            'group.list',
            remoteMobile ? {} : { includeArchived: true },
          );
          if (!isCurrent()) return false;
          listed = true;
          let summary = list.groups.find((entry) => entry.id === sessionId) ?? null;
          if (!summary && !remoteMobile) {
            // 旧核心不认 includeArchived：未命中时回退归档专用查询。
            const archived = await client.request<GroupListResult>('group.list', { archivedOnly: true });
            if (!isCurrent()) return false;
            summary = archived.groups.find((entry) => entry.id === sessionId) ?? null;
          }
          const queue = snapshotQueue.current ??= new SnapshotQueue(sessionId,
            memberId => client.request<GroupViewResult>('group.view', { groupId: sessionId, memberId }),
            setGroupSnapshots);
          // Invalidate revoked or replaced entries even if history subsequently fails.
          queue.reconcile(summary?.members ?? [], true);
          if (preserveLoadedContent && summary) {
            // A failed history request must not undo an authoritative removal.
            roster.current = summary;
            setGroupSummary(previous => previous?.id === sessionId ? summary : previous);
          }
          if (!summary) {
            roster.current = null;
            setGroupSummary(null);
            throw new Error('当前群已不可见');
          }
          const pending = liveMessages.current.flatMap(m =>
            m.sessionId === sessionId && m.presentation && (m.presentation.pending || m.presentation.delivery || m.presentation.reason==="unverified" || m.presentation.reason==="preserve_result") ? [m.presentation.clientSendId] : []);
          const page = await loadInitialPage(
            historyReader(client,true),
            sessionId,
            HISTORY_PAGE_SIZE, [...new Set(pending)],
          );
          if (!isCurrent()) return false;
          const pages = await bridgeLatestPage(page,
            preserveLoadedContent ? lastSeenSeq : readingSequences.get(sessionId),
            (before) => loadEarlierPage(historyReader(client,true),
              sessionId, HISTORY_PAGE_SIZE, before), isCurrent);
          if (!isCurrent()) return false;
          // 分段提交（D2）：摘要只在首屏消息成功后提交，占位以 firstPageReady 为准。
          roster.current = summary;
          setGroupSummary(summary);
          setRunningUnknown(false);
          setWorkEvents((previous) => pages.reduce(
            (events, part) => mergeWorkEvents(events, part.groupWorkEvents), previous));
          setGroupActivities((previous) => pages.reduce(
            (activities, part) => mergeGroupActivities(activities, part.groupActivities), previous));
          // change `fix-history-tool-card-attribution` D5：事件重载的成功路径是**合并**
          // （保留已上翻加载的更早消息、按 id 更新/追加），不是用最新一页整体替换 ——
          // 否则用户已加载的历史会被收回「加载更早的消息」后面。切群首屏仍是替换：
          // `activateSession` 已先清空消息，空列表合并结果恰好就是最新一页。
          setGroupMessages(
            (previous) => pages.reduce(
              (messages, part) => mergeGroupLatest(messages, part) as Message[], previous).map(m => {
                const update = page.presentationUpdates?.[String(m.seq)];
                return update && update.clientSendId === m.presentation?.clientSendId ? {...m, presentation:update} : m;
              }),
          );
          // 游标只向前（更早）移动，不因重拉最新页后退。
          setGroupEarlierCursor((current) =>
            preserveLoadedContent && lastSeenSeq !== undefined
              ? current : mergeGroupEarlierCursor(current, pages[0].earlierCursor),
          );
          setGroupFirstPageReady(true);
          // 链状态（R.4 / D10）：重连后本地 `sending` 已丢，靠 `group.chain` 恢复
          // 「链在跑」与取消按钮；核心重启后它是 `idle`（既定语义）。
          const requestEpoch = runningEpoch.current;
          try {
            const chainRequestSeq = runningCounter.current;
            const chainJobSeq = jobCounter.current;
            const chainRequestId = chainRequest.current + 1;
            chainRequest.current = chainRequestId;
            const chain = await client.request<GroupChainResult>('group.chain', {
              groupId: sessionId,
            });
            if (!isCurrent()) return false;
            // 重置（切群/重连）前发出的请求，或被后发起的链请求取代的旧回包，一律作废。
            if (requestEpoch !== runningEpoch.current || chainRequestId !== chainRequest.current) {
              return false;
            }
            const chainRunning = chain.status === 'running' || chain.status === 'queued';
            if (chain.groupId && chain.groupId !== sessionId) return false;
            // 后台作业独立协调（阶段 Q2 / D3）：不受下面 `runningSteps` 的
            // `partial && incoming.length === 0` 早退影响。老核心缺 `backgroundJobs`
            // 字段时只做正向增量合并；显式带字段且属最新代次的快照才清除缺项。
            const declaredJobs = Array.isArray(chain.backgroundJobs) ? chain.backgroundJobs : null;
            const rawJobs = declaredJobs ?? [];
            const incomingJobs = rawJobs.map(readBackgroundJob).filter((job): job is BackgroundJob =>
              !!job && !job.terminal && (!job.groupId || job.groupId === sessionId)
              && !jobRetired.current.has(job.jobId));
            const jobsPartial = declaredJobs === null || incomingJobs.length !== rawJobs.length;
            const freshJobs = new Set(jobActive.current
              .filter((job) => (jobSeen.current.get(job.jobId) ?? 0) > chainJobSeq)
              .map((job) => job.jobId));
            commitBackgroundJobs(reconcileBackgroundJobs(incomingJobs, jobActive.current, freshJobs, jobsPartial));
            const rawSteps = chainRunning ? (chain.runningSteps ?? []) : [];
            const incoming = rawSteps.filter((step) =>
              (!step.groupId || step.groupId === sessionId) && !runningRetired.current.has(runningKey(step)));
            // A mixed snapshot supplies positive updates only. Its omissions
            // cannot establish that a newer local step has ended.
            const partial = incoming.length !== rawSteps.length;
            if (partial && incoming.length === 0) return false;
            const local = runningActive.current;
            // 请求期间推进的步受缺项保护，仍需合并快照里的有效增量。
            const fresh = new Set(local
              .filter((step) => (runningSeen.current.get(runningKey(step)) ?? 0) > chainRequestSeq)
              .map((step) => step.stepId));
            const next = reconcileRunningSteps(incoming, local, fresh, partial);
            if (!partial) setGroupChain({ ...chain, runningSteps: next });
            commitRunningSteps(next);
            chainLoaded.current = true;
          } catch (error) {
            if (!isCurrent() || requestEpoch !== runningEpoch.current) return false;
            setGroupChain(null);
            // 链查询失败不抹掉本地已经收到的实时进度（否则并行的其他成员会凭空消失）。
            chainLoaded.current = false;
            setError('未能刷新群协作状态：' + errorText(error));
          }
          return true;
        } catch (groupError: unknown) {
          if (!isCurrent()) return false;
          if (!listed) roster.current = null;
          setGroupSummary(invalidateRunning);
          setRunningUnknown(true);
          setError(`加载组视图失败：${errorText(groupError)}`);
          // R.4 / R.8：重载失败（以及首屏失败）都清链与流式状态，防止旧链让取消按钮
          // 误启用、成员卡片显示假的「正在反应…」。实时进度不因一次加载失败而抹掉。
          setGroupChain(null);
          setGroupStreamingMembers([]);
          setGroupMemberPhases({});
          if (!preserveLoadedContent) {
            // 首屏首次失败：清空并保留 GroupLoading 占位（不得用空时间线冒充完成）。
            setGroupSummary(null);
            setGroupLiveTools({});
            setWorkEvents([]);
            setGroupActivities([]);
            setGroupMessages([]);
            setGroupEarlierCursor(null);
            setGroupSnapshots({});
            setGroupFirstPageReady(false);
          }
          // 重载失败：时间线 / 成员 / 游标 / 快照原样保留，只显示错误。
          return false;
        }
      });
    },
    [client, readingSequences],
  );

  /** 组视图上翻：复用聊天屏同一套 `before`/`prevCursor` 分页，补更早一页。 */
  const loadGroupEarlier = useCallback(async () => {
    const sessionId = currentSessionIdRef.current;
    if (!sessionId || groupEarlierCursor === null || groupLoadingEarlier) return;
    if (loadingPage.current) return;
    const ticket=Symbol();
    loadingPage.current=ticket;
    setGroupLoadingEarlier(true);
    setEarlierError('');
    try {
      const page = await loadEarlierPage(historyReader(client,true),sessionId,HISTORY_PAGE_SIZE,groupEarlierCursor);
      if (loadingPage.current!==ticket || currentSessionIdRef.current!==sessionId) return;
      if (page.earlierCursor!==null && page.earlierCursor>=groupEarlierCursor)
        throw new Error('消息位置没有前进');
      setGroupMessages(previous => mergeGroupLatest(previous,page) as Message[]);
      setWorkEvents(previous => mergeWorkEvents(previous, page.groupWorkEvents));
      setGroupActivities(previous => mergeGroupActivities(previous, page.groupActivities));
      setGroupEarlierCursor(previous=>previous===null||page.earlierCursor===null ? null : Math.min(previous,page.earlierCursor));
    } catch (error:unknown) {
      if(loadingPage.current===ticket) setEarlierError(errorText(error));
    } finally {
      if(loadingPage.current===ticket) {loadingPage.current=null;setGroupLoadingEarlier(false);}
    }
  }, [client, groupEarlierCursor, groupLoadingEarlier]);

  /**
   * 激活一个会话（D2 的统一重置清单；选中 / 首屏自动选中 / 删除后下一条都用它）。
   *
   * 清空上一条会话的聊天视图、快照、计量、技能失败、提示、群流式与群链状态；
   * **不重置** `groupChainCompletedTick`（它必须单调，否则一次性提示会卡住）。
   * 按传入 `session` 的 `kind` 分支加载，禁止按上一条的类型猜。
   */
  const activateSession = useCallback(
    async (session: Session | null) => {
      // 先同步写 ref，再写 state：守卫读的是 ref，不能读到旧 id。
      currentSessionIdRef.current = session?.id ?? null;
      setCurrentSessionId(session?.id ?? null);
      if (session && (typeof document === 'undefined' || document.visibilityState === 'visible')) {
        updateSessionReadState((previous) => markSessionRead(previous, session));
      }
      if (workspaceEnabled && workspaceAttachedRef.current) {
        void client
          .request('workspace.attach', { activeSessionId: session?.id ?? null })
          .catch(() => {});
      }
      resetGroupReads();
      // 聊天侧
      setView(emptyChatView);
      setEarlierCursor(null);
      setLoadingEarlier(false);
      setSnapshot(null);
      setSkillFailures([]);
      setMetering(null);
      setError(null);
      setNotice(null);
      // 群侧
      setGroupStreamingMembers([]);
      setGroupMemberPhases({});
      setGroupChain(null);
      clearRunningSteps();
      clearBackgroundJobs();
      setGroupSummary(null);
      setGroupLiveTools({});
      setWorkEvents([]);
      setGroupActivities([]);
      setGroupMessages([]);
      setGroupEarlierCursor(null);
      loadingPage.current=null; setEarlierError("");
      setGroupLoadingEarlier(false);
      setGroupSnapshots({});
      setGroupFirstPageReady(false);
      if (!session) return;
      try {
        if (session.kind === 'group') {
          await loadGroup(session.id);
        } else {
          await loadLatestPage(session.id);
        }
      } catch (activateError: unknown) {
        // R.1：激活函数**不向调用方抛错**（`void createSession/deleteSession/selectSession`
        // 不能产生 unhandled rejection）。加载函数自己已 catch 并 setError，这里是兜底。
        if (currentSessionIdRef.current === session.id) {
          setError(`加载会话失败：${errorText(activateError)}`);
        }
      }
    },
    [client, clearBackgroundJobs, clearRunningSteps, loadGroup, loadLatestPage, resetGroupReads, updateSessionReadState],
  );

  /**
   * 按需加载已归档群（change `add-isolated-caller-group-lifecycle` D5 / D6）。
   * 展开归档区、选中已归档群、`workspace.show` 回退与恢复前都会用到；
   * 只拉归档列表，不动活跃列表。
   */
  const loadArchived = useCallback(async (): Promise<Session[]> => {
    // 配对移动端核心一律拒纯归档查询（含 `-32602`），不发任何请求。
    if (remoteMobile) return archivedSessionsRef.current;
    const scope = verifiedStorage.current;
    setArchivedLoading(true);
    try {
      const result = await client.request<SessionListResult>('session.list', { archivedOnly: true });
      if (scope && verifiedStorage.current !== scope) return archivedSessionsRef.current;
      const count = result.archivedCount ?? result.sessions.length;
      archivedCountRef.current = count;
      setArchivedSessions(result.sessions);
      setArchivedCount(count);
      return result.sessions;
    } catch {
      return archivedSessionsRef.current;
    } finally {
      setArchivedLoading(false);
    }
  }, [client]);

  const loadSessions = useCallback(async () => {
    const result = await client.request<SessionListResult>('session.list');
    setSessions(result.sessions);
    const nextArchivedCount = result.archivedCount ?? 0;
    archivedCountRef.current = nextArchivedCount;
    setArchivedCount(nextArchivedCount);
    // 桌面端 archivedCount > 0 就拉一次轻量归档列表：活跃父群下的已归档子群折叠行据此归组。
    // 配对移动端核心禁止归档查询，绝不发请求（loadArchived 自身也会拦）。
    if (!remoteMobile && nextArchivedCount > 0) void loadArchived();
    updateSessionReadState((previous) => ensureReadBaseline(previous, result.sessions));
    const pendingGroupId = pendingOpenGroupRef.current;
    if (pendingGroupId !== null) {
      pendingOpenGroupRef.current = null;
      if (typeof window !== 'undefined') {
        const url = new URL(window.location.href);
        if (url.searchParams.has('openGroup')) {
          url.searchParams.delete('openGroup');
          const nextSearch = url.searchParams.toString();
          const nextUrl = `${url.pathname}${nextSearch ? `?${nextSearch}` : ''}${url.hash}`;
          window.history.replaceState(window.history.state, '', nextUrl);
        }
      }
    }
    if (result.sessions.length === 0) {
      await activateSession(null);
      setNotice('还没有会话：点左侧的 + 新建一个。');
      return;
    }
    setNotice(null);
    const preferred = pendingGroupId
      ? result.sessions.find((session) => session.id === pendingGroupId && session.kind === 'group')
      : undefined;
    if (pendingGroupId && !preferred) {
      // 冷启动目标可能是已归档群：回退查归档列表后再选中。
      const archived = await loadArchived();
      const target = archived.find((session) => session.id === pendingGroupId && session.kind === 'group');
      if (target) {
        await activateSession(target);
        return;
      }
    }
    await activateSession(preferred ?? result.sessions[0]);
  }, [client, activateSession, updateSessionReadState, loadArchived]);

  /** 模板 / 工具目录 / 思考档位（覆盖层编辑器用）。 */
  const loadGroupOptions = useCallback(async () => {
    const request = ++groupOptionsRequest.current;
    const scope = verifiedStorage.current;
    const isCurrent = () => request === groupOptionsRequest.current && scope === verifiedStorage.current;
    try {
      const result = await client.request<{
        tools: string[];
        thinkingEfforts: string[];
      }>('template.list');
      if (!isCurrent()) return;
      setGroupToolNames(result.tools ?? []);
      setGroupEfforts(result.thinkingEfforts ?? []);
    } catch {
      if (!isCurrent()) return;
      setGroupToolNames([]);
      setGroupEfforts([]);
    }
  }, [client]);

  const loadExternalCallers = useCallback(async () => {
    if (remoteMobile) return;
    const scope = verifiedStorage.current;
    try {
      const result = await client.request<{ callers?: CallerSummary[] }>('caller.list');
      if (scope && verifiedStorage.current !== scope) return;
      setExternalCallers(Array.isArray(result.callers) ? result.callers : []);
    } catch {
      // Older cores or restricted peers simply omit the direct-caller shortcut list.
    }
  }, [client]);

  const applyCallerPresence = useCallback((event: CallerPresenceEvent) => {
    const pidSet = new Set(event.participantIds ?? []);
    const matches = (item: { id?: string; callerId?: string; name?: string } | null | undefined): boolean => {
      if (!item) return false;
      if (event.callerId && item.callerId) return item.callerId === event.callerId;
      if (item.id && pidSet.has(item.id)) return true;
      return Boolean(event.name && item.name === event.name);
    };
    setExternalCallers((previous) =>
      previous.map((caller) =>
        matches(caller)
          ? {
              ...caller,
              online: event.online,
              ...(event.directGroupId !== undefined ? { directGroupId: event.directGroupId } : {}),
            }
          : caller,
      ),
    );
    setSessions((previous) =>
      previous.map((session) => {
        if (!session.directExternal || !matches(session.directParticipant)) return session;
        return {
          ...session,
          directParticipant: session.directParticipant
            ? { ...session.directParticipant, online: event.online }
            : session.directParticipant,
        };
      }),
    );
    setGroupSummary((previous) => {
      if (!previous) return previous;
      let changed = false;
      const nextDirect = matches(previous.directParticipant)
        ? ((changed = true), previous.directParticipant ? { ...previous.directParticipant, online: event.online } : previous.directParticipant)
        : previous.directParticipant;
      const nextParticipants = previous.externalParticipants?.map((participant) => {
        if (participant.sourceKind !== 'independent' || !matches(participant)) return participant;
        changed = true;
        return { ...participant, online: event.online };
      });
      if (!changed) return previous;
      const updated: GroupSummary = {
        ...previous,
        directParticipant: nextDirect,
        externalParticipants: nextParticipants,
      };
      roster.current = updated;
      return updated;
    });
  }, []);

  const reloadSessions = useCallback(async (isCurrent?: () => boolean): Promise<Session[]> => {
    const scope = verifiedStorage.current;
    const result = await client.request<SessionListResult>('session.list');
    const nextArchivedCount = result.archivedCount ?? 0;
    let nextArchived: Session[] | null = null;
    const currentMissing = currentSessionIdRef.current !== null &&
      !result.sessions.some((item) => item.id === currentSessionIdRef.current);
    if (
      !remoteMobile &&
      nextArchivedCount > 0 &&
      (archivedSessionsRef.current.length === 0 ||
        archivedCountRef.current !== nextArchivedCount ||
        currentMissing)
    ) {
      try {
        const archived = await client.request<SessionListResult>('session.list', { archivedOnly: true });
        nextArchived = archived.sessions;
      } catch {
        nextArchived = null;
      }
    }
    if (scope && verifiedStorage.current === scope && (isCurrent?.() ?? true)) {
      archivedCountRef.current = nextArchivedCount;
      setArchivedCount(nextArchivedCount);
      if (nextArchivedCount === 0) {
        archivedSessionsRef.current = [];
        setArchivedSessions([]);
      } else if (nextArchived !== null) {
        archivedSessionsRef.current = nextArchived;
        setArchivedSessions(nextArchived);
      }
      setSessions((previous) => {
        const prevById = new Map(previous.map((item) => [item.id, item]));
        return result.sessions.map((incoming) => {
          const prev = prevById.get(incoming.id);
          if (!prev) return incoming;
          const prevSeq = typeof prev.latestPublicSeq === 'number' ? prev.latestPublicSeq : 0;
          const nextSeq = typeof incoming.latestPublicSeq === 'number' ? incoming.latestPublicSeq : 0;
          return prevSeq > nextSeq ? { ...incoming, latestPublicSeq: prevSeq } : incoming;
        });
      });
      if (result.sessions.length && !currentSessionIdRef.current) setNotice(null);
    }
    return result.sessions;
  }, [client]);

  const onEvent = useCallback((event: AgentEvent) => {
    const data = event.data ?? {};
    if (event.type === 'config.changed') {
      refreshChatConfiguration();
      return;
    }
    if (event.type === 'user.message' || event.type === 'turn.completed' ||
        event.type === 'turn.failed' || (event.type === 'agent.streaming' && !data.streaming)) {
      void verifiedStorage.current?.sends.reconcile();
    }
    if (event.type === 'session.list.changed') {
      if (data.participantsChanged === true) void loadExternalCallers();
      if ((data.archived === true || data.restored === true) && !remoteMobile) void loadArchived();
      const scope = verifiedStorage.current;
      void reloadSessions().then((rows) => {
        if (scope !== verifiedStorage.current) return;
        const active = currentSessionIdRef.current;
        if (data.deleted === true && active === event.sessionId) {
          void activateSession(rows[0] ?? null);
          return;
        }
        if (!active) return;
        const activeGroup =
          rows.find((row) => row.id === active && row.kind === 'group') ??
          archivedSessionsRef.current.find((row) => row.id === active && row.kind === 'group');
        if (!activeGroup) return;
        const archiveChanged =
          Boolean(roster.current?.archivedAt) !== Boolean(activeGroup.archivedAt) ||
          ((data.archived === true || data.restored === true) && event.sessionId === active);
        if (data.participantsChanged === true || archiveChanged) {
          void loadGroup(active, { preserveLoadedContent: true });
        }
      }).catch(() => undefined);
      return;
    }
    // 标题事件同时更新列表与当前群摘要（change `group-chat-layout` D2）：群的
    // 第一条用户消息自动命名也走这条，群主区标题不许停在旧值。
    if (event.type === 'session.title') {
      const title = String(data.title ?? '');
      setSessions((previous) =>
        previous.map((session) =>
          session.id === event.sessionId ? { ...session, title } : session,
        ),
      );
      setGroupSummary((previous) =>
        previous && previous.id === event.sessionId ? { ...previous, title } : previous,
      );
      return;
    }
    if (event.type === 'session.activity') {
      const sid = event.sessionId;
      if (!sid) return;
      const hasBusy = typeof data.busy === 'boolean';
      const hasRunning = typeof data.runningCount === 'number';
      const hasSeq = typeof data.latestPublicSeq === 'number';
      const hasAttention = typeof data.needsAttention === 'boolean';
      const hasAttentionKey = 'attentionKey' in data;
      const nextAttentionKey =
        typeof data.attentionKey === 'string' && data.attentionKey.length > 0
          ? data.attentionKey
          : null;
      const exists = sessionsRef.current.some((item) => item.id === sid);
      if (!exists) {
        // 已知的已归档群收到迟到活动事件：忽略，不重载也不点假未读（D6）。
        if (archivedSessionsRef.current.some((item) => item.id === sid)) return;
        void reloadSessions().catch(() => undefined);
      } else {
        setSessions((previous) =>
          previous.map((session) => {
            if (session.id !== sid) return session;
            const currentSeq = typeof session.latestPublicSeq === 'number' ? session.latestPublicSeq : 0;
            const nextSeq = hasSeq ? Math.max(currentSeq, data.latestPublicSeq as number) : session.latestPublicSeq;
            return {
              ...session,
              ...(hasBusy ? { busy: data.busy as boolean } : {}),
              ...(hasRunning ? { runningCount: data.runningCount as number } : {}),
              ...(hasSeq ? { latestPublicSeq: nextSeq } : {}),
              ...(hasAttention ? { needsAttention: data.needsAttention as boolean } : {}),
              ...(hasAttentionKey ? { attentionKey: nextAttentionKey } : {}),
            };
          }),
        );
      }
      if (
        sid === currentSessionIdRef.current &&
        (typeof document === 'undefined' || document.visibilityState === 'visible')
      ) {
        updateSessionReadState((previous) =>
          markSessionRead(
            previous,
            {
              id: sid,
              latestPublicSeq: hasSeq ? (data.latestPublicSeq as number) : undefined,
              attentionKey: hasAttentionKey ? nextAttentionKey : undefined,
            },
          ),
        );
      }
      return;
    }
    if (event.sessionId !== currentSessionIdRef.current) return;
    // 组事件按 payload（groupId/memberId）归位：消息类事件到达时重拉组数据，
    // 不依赖 DOM 选中的标签（design D11 的 payload 判据）。
    if (event.groupId && event.groupId === currentSessionIdRef.current) {
      const clearGroupMemberPhase = (memberId?: string) => {
        if (!memberId) return;
        setGroupMemberPhases((previous) => {
          if (!(memberId in previous)) return previous;
          const next = { ...previous };
          delete next[memberId];
          return next;
        });
      };
      if (event.type === 'external.phase') {
        const label = typeof data.label === 'string' ? data.label.trim() : '';
        if (event.memberId && label) {
          const memberId = event.memberId;
          setGroupMemberPhases((previous) =>
            previous[memberId] === label ? previous : { ...previous, [memberId]: label },
          );
        }
        return;
      }
      if (
        event.type === 'tool.call' ||
        event.type === 'tool.result' ||
        event.type === 'assistant.chunk' ||
        event.type === 'assistant.message' ||
        event.type === 'thinking.delta' ||
        event.type === 'thinking.block' ||
        event.type === 'turn.failed' ||
        event.type === 'agent.streaming'
      ) {
        clearGroupMemberPhase(event.memberId);
      }
      if (event.type === 'command.progress') {
        const { stdout, stderr, background } = event.data;
        const result = [background ? '已转后台' : '', stdout, stderr].filter(Boolean).join('\n');
        setGroupLiveTools(previous => mergeMemberToolEvent(previous, {
          ...event, data: {...event.data, toolName:'run_command', status:'executing', result},
        }));
        return;
      }
      if (event.type === 'tool.call' || event.type === 'tool.result') {
        setGroupLiveTools((previous) => mergeMemberToolEvent(previous, event));
        return;
      }
      if (event.type==='assistant.message' && event.memberId && Array.isArray(data.toolCalls)){
        const saved={...data,author:event.memberId} as unknown as Message;
        setGroupLiveTools(previous=>removePersistedMemberTools(previous,[saved],true));
      }
      if (event.type === 'group.work') {
        setWorkEvents(previous => mergeWorkEvents(previous, [event.data]));
        if(['reopen','cancel','delete','fail','resolve','settle'].includes(String(event.data.action))) {
          // Do not keep a superseded summary on screen while the full projection refreshes.
          setGroupMessages(previous=>previous.map(m=>m.presentation?.delivery?.some(v=>v.workId===event.data.workId)
            ? {...m,presentation:{...m.presentation,reason:'unverified',delivery:undefined}} : m));
          void loadGroup(event.groupId,{preserveLoadedContent:true});
        }
        return;
      }
      if (event.type === 'group.activity') {
        setGroupActivities((previous) => mergeGroupActivities(previous, [event.data]));
        return;
      }
      if (event.type === 'agent.streaming') {
        // 流式指示按 `memberId` 归位（change `group-reactive-mode` D10）：
        // 它不是"消息事件"，不需要重拉数据，但决定"谁正在反应"。
        const memberId = event.memberId;
        if (memberId) {
          const streaming = (event.data ?? {}).streaming === true;
          setGroupStreamingMembers((previous) => {
            const next = new Set(previous);
            if (streaming) next.add(memberId);
            else next.delete(memberId);
            return [...next];
          });
        }
        return;
      }
      if (event.type === 'group.step.progress') {
        // 活跃成员步的实时进度（阶段 O2）：无正文，只更新当前群的 runningSteps。
        const step = readRunningStep(event.data);
        if (step) {
          const currentGroup = currentSessionIdRef.current;
          const groupKey = step.groupId ?? event.groupId ?? currentGroup ?? '';
          // 只接受当前会话的群；切群后另一个群的迟到进度直接丢弃。
          if (!currentGroup || groupKey !== currentGroup) return;
          const key = runningKey(step);
          // 已结束（终态/快照确认）或被新尝试替换的步：迟到进度不复活、不覆盖新步。
          if (runningRetired.current.has(key)) return;
          const next = mergeRunningSteps(runningActive.current, [step]);
          const merged = next.find((item) => runningKey(item) === key);
          if (!merged) {
            // 同一 stepId 的旧尝试（startedAt 更早）输给了当前尝试：记入失效集，
            // 后续迟到事件一律丢弃（不依赖时间戳判断重复）。
            runningRetired.current.add(key);
            return;
          }
          const prior = runningActive.current.find((item) => runningKey(item) === key);
          // 推进判定（阶段 Q1）：除纠正/新请求计数外，序号、工具计数、活动时间与阶段变化
          // 都算推进。Codex 整轮 `gatewayAttempts` 停在 1 时，并发群里其他成员触发的
          // 旧/空 `group.chain` 快照不能误删这个在途外部步。
          if (!prior || runningProgressAdvanced(prior, merged)) {
            runningCounter.current += 1;
            runningSeen.current.set(key, runningCounter.current);
          }
          commitRunningSteps(next);
        }
        return;
      }
      if (event.type === 'group.job.progress') {
        // 在途后台作业的实时元数据（阶段 Q2 / D3）：单作业对象，无正文。
        const job = readBackgroundJob(event.data);
        if (job) {
          const currentGroup = currentSessionIdRef.current;
          const groupKey = job.groupId ?? event.groupId ?? currentGroup ?? '';
          // 只接受当前会话的群；切群后另一个群的迟到进度直接丢弃。
          if (!currentGroup || groupKey !== currentGroup) return;
          if (job.terminal) {
            // 终态清除事件：立即移除并记入失效集（即使此前从未展示过），
            // 迟到进度与旧快照不得把它复活。
            retireBackgroundJob(job.jobId);
            return;
          }
          if (jobRetired.current.has(job.jobId)) return;
          const prior = jobActive.current.find((item) => item.jobId === job.jobId);
          const next = mergeBackgroundJobs(jobActive.current, [job]);
          const merged = next.find((item) => item.jobId === job.jobId);
          if (!merged) return;
          if (!prior || backgroundJobAdvanced(prior, merged)) {
            jobCounter.current += 1;
            jobSeen.current.set(job.jobId, jobCounter.current);
          }
          commitBackgroundJobs(next);
        }
        return;
      }
      if (event.type === 'group.chain.completed') {
        setGroupMemberPhases({});
        const terminalGroup = event.groupId ?? currentSessionIdRef.current ?? '';
        // 终态：当前活跃步全部进入失效集（审查 7385 发现 1）：迟到进度与旧 running
        // 快照不能使它们复活，但撤销记录必须保留，所以这里不用 clearRunningSteps。
        if (terminalGroup && terminalGroup === currentSessionIdRef.current) {
          commitRunningSteps([]);
          // 链终态即无在途操作：同时清掉在途后台作业（迟到事件不得复活）。
          commitBackgroundJobs([]);
        }
        // 链进入终态：重拉组数据 + `group.chain`（steps 在后者里），并让组视图给
        // 一次性提示（`round_cap` / `forced_pass`）。refresh 之后再 bump tick，
        // 保证提示读到的 `chain` 是本次终态（change `group-reactive-mode` R.4）。
        const groupId = event.groupId;
        void (async () => {
          const loaded = await loadGroup(groupId, { preserveLoadedContent: true });
          // R.8：只有「这次重拉成功」且「用户还停在这个群」才 bump 提示游标；
          // 过期/失败的重载不得让别的群或重挂后的视图误触发一次性提示。
          if (loaded && chainLoaded.current && currentSessionIdRef.current === groupId) {
            setGroupChainCompletedTick((tick) => tick + 1);
          }
        })();
        return;
      }
      if (event.type === 'command.settled') {
        // 单个后台作业结算（commands.rs）：作业号在 `data.job.job_id`，
        // 顶层 `data.id` 是工具调用号（视频作业两处同为作业号）。
        // 当前群内立即单独移除该作业并记入失效集，不依赖随后的 `loadGroup`：
        // 刷新失败或回包过期时也不会留下已结束作业的「停止命令」按钮。
        const settledJob = data.job && typeof data.job === 'object'
          ? (data.job as { job_id?: unknown }).job_id : undefined;
        const settledGroup = event.groupId ?? currentSessionIdRef.current ?? '';
        if (typeof settledJob === 'string' && settledJob
          && settledGroup === currentSessionIdRef.current) {
          retireBackgroundJob(settledJob);
        }
      }
      if (
        event.type === 'group.step.changed' ||
        event.type === 'command.settled' ||
        event.type === 'group.settings.changed' ||
        event.type === 'user.message' ||
        event.type === 'assistant.message' ||
        event.type === 'turn.completed'
      ) {
        // `group.step.changed` 只表示某一步进出终态（或暂停重试），并不代表所有
        // 并发成员结束（审查发现 2）：不清空本地进度，由重拉的 `group.chain` 快照
        // 按尝试协调，只移除已确认结束的步。
        void loadGroup(event.groupId, { preserveLoadedContent: true });
      }
      return;
    }
    switch (event.type) {
      case 'user.message':
      case 'assistant.message':
      case 'assistant.chunk':
      case 'external.phase':
      case 'tool.call':
      case 'tool.result':
      case 'thinking.delta':
      case 'thinking.block':
      case 'agent.streaming': {
        setView((previous) => applyAgentEvent(previous, event as AgentEventLike));
        break;
      }
      case 'context.snapshot': {
        const snapshotData = data as unknown as SnapshotEventData;
        setSnapshot(snapshotData);
        setSkillFailures(snapshotData.skillFailures ?? []);
        break;
      }
      case 'agent.metering': {
        setMetering(data);
        break;
      }
      case 'turn.failed': {
        setError(formatTurnFailedNotice(data, remoteMobile));
        setView((previous) => applyAgentEvent(previous, event as AgentEventLike));
        break;
      }
      case 'compaction.status': {
        setNotice(data.isIdle === false ? String(data.label ?? '正在压缩…') : null);
        break;
      }
      default:
        // 未消费的事件（元数据等）忽略；事件本身仍在通道里可见。
        break;
    }
  }, [reloadSessions, activateSession, loadGroup, loadExternalCallers, refreshChatConfiguration, updateSessionReadState, loadArchived]);

  /**
   * 重连成功后补状态（design D12）：重拉会话列表 + 尾锚页，并按 id 合并进现有消息
   * （断线期间落库的消息补上，已上翻加载的旧页不丢）。
   */
  const refreshAfterReconnect = useCallback(async () => {
    const verified = verifiedStorage.current;
    if (!verified) return;
    const sessionId = currentSessionIdRef.current;
    const generation = loadGenerationRef.current;
    const isCurrent = () => currentSessionIdRef.current === sessionId &&
      loadGenerationRef.current === generation && verifiedStorage.current === verified;
    const lastSeenSeq = highWater.current.sessionId === sessionId ? highWater.current.seq : undefined;
    try {
      const sessionsResult = await client.request<SessionListResult>('session.list');
      if (!isCurrent()) return;
      setSessions(sessionsResult.sessions);
      const nextArchivedCount = sessionsResult.archivedCount ?? 0;
      const prevArchivedCount = archivedCountRef.current;
      archivedCountRef.current = nextArchivedCount;
      setArchivedCount(nextArchivedCount);
      if (nextArchivedCount === 0) {
        archivedSessionsRef.current = [];
        setArchivedSessions([]);
      } else if (
        !remoteMobile &&
        (archivedSessionsRef.current.length === 0 || prevArchivedCount !== nextArchivedCount)
      ) {
        void loadArchived();
      }
      if (!sessionId || !isCurrent()) return;
      // 组会话：重拉组数据恢复 `busy` / `runningMemberId`（本地 `sending` 与
      // `streamingMembers` 在断线时都丢了，取消按钮靠核心的只读状态恢复可用）。
      let current = sessionsResult.sessions.find((session) => session.id === sessionId);
      if (!current) {
        // 当前群可能刚被软归档：先回退查归档列表，命中就留在本群展示归档横幅，
        // 不误判为已删除、也不强制切走（change `add-isolated-caller-group-lifecycle` D5）。
        const archived = await loadArchived();
        if (!isCurrent()) return;
        current = archived.find((session) => session.id === sessionId);
      }
      if (!current) {
        await activateSession(sessionsResult.sessions[0] ?? null);
        return;
      }
      await verified.sends.reconcile();
      if (!isCurrent()) return;
      if (current?.kind === 'group') {
        setGroupStreamingMembers([]);
        setGroupMemberPhases({});
        clearRunningSteps();
        // 重连后不残留断线前在途后台作业；由重拉的 `group.chain` 快照恢复。
        clearBackgroundJobs();
        await loadGroup(sessionId, { preserveLoadedContent: true });
        return;
      }
      const page = await loadInitialPage(
        historyReader(client),
        sessionId,
        HISTORY_PAGE_SIZE,
      );
      const pages = await bridgeLatestPage(page, lastSeenSeq,
        (before) => loadEarlierPage(historyReader(client),
          sessionId, HISTORY_PAGE_SIZE, before), isCurrent);
      if (!isCurrent()) return;
      const sends = verified.sends.getSnapshot().filter((send) =>
        send.sessionId === sessionId && send.method === 'agent.send');
      const latestSend = sends.at(-1);
      setView((previous) => {
        const messages = pages.reduce((rows, part) => restoreMessages(rows, part.messages), previous.messages);
        const userSeq = latestSend?.userSeq;
        const ended = latestSend && sendIsTerminal(latestSend) && userSeq !== undefined &&
          !messages.some((message) => message.role === 'user' && (message.seq ?? 0) > userSeq);
        const hasFinal = ended && messages.some((message) =>
          message.role === 'assistant' && message.isFinal !== false && (message.seq ?? 0) > userSeq);
        return {
          ...previous,
          ...(ended ? { isStreaming: false, streamingPhase: undefined } : {}),
          ...(hasFinal ? { streamingText: '', liveThinking: [] } : {}),
          messages,
        };
      });
      if (lastSeenSeq === undefined) setEarlierCursor(page.earlierCursor);
    } catch (refreshError: unknown) {
      if (isCurrent()) setError(errorText(refreshError));
    }
  }, [client, loadGroup, activateSession, loadArchived]);

  useEffect(() => {
    let connectionGeneration = 0;
    let workspaceReady = false;
    let retryInit: number | undefined;
    let latestWorkspaceRequest: WorkspaceRequest | null = null;
    const initialize = async (generation: number) => {
      let identity: CoreIdentity | undefined;
      try {
        identity = await client.request<CoreIdentity>('core.ping');
      } catch (error) {
        if (!errorText(error).startsWith('[-32601]')) throw error;
      }
      if (generation !== connectionGeneration) return;
      atomicCreation.current = identity?.atomicGroupCreate === true && identity.groupCreateStatus === true && !!coreChatStorageScope(coreWsUrl, import.meta.env.MODE, identity);
      setCreationReady(atomicCreation.current);
      historyCapability(client, identity?.historyChunks === true);
      hasSessionListEvents.current = identity?.sessionListEvents === true;
      const scope = coreChatStorageScope(coreWsUrl, import.meta.env.MODE, identity);
      const previous = knownStorage.current;
      const sameCore = previous !== null && previous.scope === scope;
      const nextScope = scope ?? null;
      if (!sameCore || sessionReadScopeRef.current !== nextScope) {
        sessionReadScopeRef.current = nextScope;
        setSessionReadState(loadSessionReadState(nextScope));
      }
      const next: typeof storage = sameCore ? previous : createChatStorage(client, scope,
        () => verifiedStorage.current === next);
      verifiedStorage.current = next;
      knownStorage.current = next;
      setStorage(next);
      setStatus('open');
      void next.sends.reconcile();
      if (initializedStorage.current === next) {
        refreshChatConfiguration();
        void loadExternalCallers();
        await refreshAfterReconnect();
        return;
      }
      if (previous && !sameCore) {
        phoneNavigation.readingStates.current.clear();
        phoneNavigation.readingSequences.current.clear();
        setPanel(null);
        setSessions([]);
        await activateSession(null);
      }
      // Preload identity data before opening a transcript, so its first render has avatars.
      await loadTemplates();
      if (generation !== connectionGeneration) return;
      await loadProfile();
      if (generation !== connectionGeneration) return;
      await loadSessions();
      if (generation !== connectionGeneration) return;
      void loadExternalCallers();
      initializedStorage.current = next;
      await loadGroupOptions();
      await checkConfig();
    };
    const offStatus = client.onStatus((nextStatus) => {
      window.clearTimeout(retryInit);
      connectionEpoch.current++;
      resetGroupReads();
      const generation = ++connectionGeneration;
      workspaceReady = false;
      workspaceAttachedRef.current = false;
      latestWorkspaceRequest = null;
      setVideoCommand(undefined);
      setEditorRequest(undefined);
      templateRequest.current++;
      profileRequest.current++;
      groupOptionsRequest.current++;
      verifiedStorage.current = null;
      atomicCreation.current = false;
      setCreationReady(false);
      if (remoteMobile && document.documentElement.dataset.aliasagentMobile !== 'unauthorized')
        document.documentElement.dataset.aliasagentMobile = 'reconnecting';
      if (nextStatus !== 'open') {
        setStatus(nextStatus);
        return;
      }
      void initialize(generation).then(() => {
        if (generation !== connectionGeneration) return;
        if (remoteMobile) {
          if (navigator.userAgent.includes('AliasAgentSwitch/1')) document.documentElement.dataset.aliasagentSwitch = '1';
          document.documentElement.dataset.aliasagentMobile = 'ready';
        }
        workspaceReady = true;
        // Send empty {} first so older cores still accept attach, then sync activeSessionId.
        if (workspaceEnabled) {
          workspaceAttachedRef.current = true;
          void client
            .request('workspace.attach')
            .then(() =>
              client.request('workspace.attach', {
                activeSessionId: currentSessionIdRef.current,
              }),
            )
            .catch(() => {});
        }
        if (latestWorkspaceRequest) setWorkspaceRequest(latestWorkspaceRequest);
      }).catch((error: unknown) => {
        if (generation !== connectionGeneration) return;
        setError(errorText(error));
        verifiedStorage.current = null;
        atomicCreation.current = false;
        setCreationReady(false);
        setStatus('reconnecting');
        retryInit = window.setTimeout(() => {
          if (generation === connectionGeneration) void client.connect(coreWsUrl).catch(() => {});
        }, 3000);
      });
    });
    const offWorkspace = client.onWorkspaceShow((destination) => {
      const generation = connectionGeneration;
      const request: WorkspaceRequest = {
        destination,
        isCurrent: () => generation === connectionGeneration && latestWorkspaceRequest === request,
      };
      latestWorkspaceRequest = request;
      if (workspaceReady) setWorkspaceRequest(request);
    });
    const offEvent = client.onEvent((event) => {
      if (verifiedStorage.current) onEvent(event);
    });
    const offCallerPresence = client.onCallerPresence((event) => {
      if (verifiedStorage.current) applyCallerPresence(event);
    });
    const onForeground = () => {
      const visible = document.visibilityState === 'visible';
      setDocumentVisible(visible);
      if (visible) {
        const activeId = currentSessionIdRef.current;
        if (activeId) {
          const current = sessionsRef.current.find((s) => s.id === activeId);
          if (current) {
            updateSessionReadState((previous) => markSessionRead(previous, current));
          }
        }
        if (client.resumeHeartbeat()) {
          void refreshAfterReconnect();
        }
      }
    };
    document.addEventListener('visibilitychange', onForeground);
    const poll = window.setInterval(() => void verifiedStorage.current?.sends.reconcile(), 2000);
    client.connect(coreWsUrl).catch((error: unknown) => setError(errorText(error)));
    return () => {
      connectionGeneration++;
      snapshotQueue.current?.close();
      lane.current = new RefreshLane();
      loadGenerationRef.current++;
      window.clearTimeout(retryInit);
      verifiedStorage.current = null;
      document.removeEventListener('visibilitychange', onForeground);
      window.clearInterval(poll);
      offStatus();
      offEvent();
      offCallerPresence();
      offWorkspace();
      client.close();
    };
  }, [activateSession, applyCallerPresence, client, loadExternalCallers, loadSessions, loadTemplates, loadProfile, checkConfig, onEvent, refreshAfterReconnect, refreshChatConfiguration]);

  const showSession = async (selected: Session) => {
    if (!window.dispatchEvent(new Event('aliasagent:leave-template', {cancelable:true}))) return;
    setPanel(null);
    if (phoneNavigation.phone) openPhoneChat(selected);
    else {
      refreshChatConfiguration();
      await activateSession(selected);
    }
  };

  const selectSession = async (sessionId: string) => {
    const selected = sessions.find((session) => session.id === sessionId)
      ?? archivedSessions.find((session) => session.id === sessionId);
    if (selected) await showSession(selected);
  };

  const openDirectCaller = async (callerId: string) => {
    if (status !== 'open' || remoteMobile) return;
    setError(null);
    try {
      const result = await client.request<{ group: Session; created?: boolean }>('caller.direct.open', { callerId });
      const list = await reloadSessions();
      void loadExternalCallers();
      const target = list.find((row) => row.id === result.group.id) ?? result.group;
      await showSession(target);
    } catch (openError: unknown) {
      setError(`打开直聊房失败：${errorText(openError)}`);
    }
  };

  const showWorkspace = useEffectEvent((destination: WorkspaceTarget, selected?: Session) => {
    if(destination.target==='video'){
      setVideoCommand(previous=>destination.action==='close'?(previous?.id===destination.id?undefined:previous):destination);
      return;
    }
    if (!canShowEditor(isEditor(destination) ? destination : undefined)) return;
    if (panel === 'providers' && document.querySelector('[data-provider-editing=true]')) return;
    if (isEditor(destination)) {
      if (destination.target === 'videoGeneration' && remoteMobile) return;
      if (destination.target === 'codexAccount') {
        if (!remoteMobile) {
          setEditorRequest(undefined);
          openPanel('providers');
        }
        return;
      }
      const request: EditorRequest = {
        editor: destination,
        done: () => setEditorRequest(previous => previous === request ? undefined : previous),
      };
      setEditorRequest(request);
      if (destination.target === 'groupCreate') {
        if (panel !== 'configure-create') openPanel('configure-create');
      } else if (destination.target === 'templateEditor' || destination.target === 'commandSettings') {
        if (panel !== 'templates') openPanel('templates');
        else setPreviewTemplate(undefined);
      } else if (destination.target === 'promptLibrary') {
        if (panel !== 'templates') openPanel('templates');
      } else if (destination.target === 'videoGeneration') {
        if (!destination.groupId) {
          if (panel !== 'providers') openPanel('providers');
        } else {
          const target = selected ?? sessions.find(session => session.id === destination.groupId && session.kind === 'group');
          if (!target) { setEditorRequest(undefined); return; }
          setMemberTarget(null);
          if (target.id === currentSessionIdRef.current && !phoneNavigation.phone) setPanel(null);
          else void showSession(target);
        }
      } else if (selected) {
        setMemberTarget(null);
        const alreadyVisible = !phoneNavigation.phone || (phoneNavigation.main === 'chat' && !panel);
        if (selected.id === currentSessionIdRef.current && alreadyVisible) setPanel(null);
        else void showSession(selected);
      }
      return;
    }
    setEditorRequest(undefined);
    if (destination.target === 'mobileAccess') {
      if (panel !== 'mobile-access') openPanel('mobile-access');
    } else if (destination.target === 'compactionTemplate') {
      if (panel !== 'templates') openPanel('templates');
      setPreviewTemplate(destination.id);
    } else if (selected) {
      setMemberTarget(destination.memberId ? { groupId: selected.id, memberId: destination.memberId, sourceRef:destination.sourceRef } : null);
      if (selected.id === currentSessionIdRef.current && !phoneNavigation.phone) {
        setPanel(null);
        if (selected.kind === 'group') {
          void loadGroup(selected.id, { preserveLoadedContent: true });
        }
      } else {
        void showSession(selected);
      }
    }
  });

  useEffect(() => {
    if (!workspaceRequest || creatingSession) return;
    let active = true;
    const scope = verifiedStorage.current;
    const isCurrent = () => active && scope !== null && verifiedStorage.current === scope &&
      workspaceRequest.isCurrent() && !creatingSessionRef.current;
    const { destination } = workspaceRequest;
    const apply = async () => {
      if (!isCurrent()) return;
      if (destination.target === 'video') {showWorkspace(destination); return;}
      if (!await checkConfig(isCurrent) || !isCurrent()) return;
      if (destination.target === 'videoGeneration' && destination.groupId) {
        const sessions = await reloadSessions(isCurrent);
        if (!isCurrent()) return;
        const selected = sessions.find((session) => session.id === destination.groupId && session.kind === 'group');
        showWorkspace(destination, selected);
        return;
      }
      if (destination.target === 'mobileAccess' || destination.target === 'compactionTemplate' ||
          destination.target === 'commandSettings' || destination.target === 'codexAccount' || destination.target === 'groupCreate' || destination.target === 'templateEditor' || destination.target === 'videoGeneration' || destination.target === 'promptLibrary') {
        showWorkspace(destination);
        return;
      }
      const sessions = await reloadSessions(isCurrent);
      if (!isCurrent()) return;
      let selected = sessions.find((session) => session.id === destination.id &&
        session.kind === (destination.target === 'session' ? 'single' : 'group'));
      if (!selected && destination.target === 'group' && destination.id) {
        // 活跃列表未命中 ⇒ 回退查已归档群（change `add-isolated-caller-group-lifecycle` D5 / D6）：
        // 命中后选中它并让侧栏自动展开「已归档」区。
        const archived = await loadArchived();
        if (!isCurrent()) return;
        selected = archived.find((session) => session.id === destination.id && session.kind === 'group');
      }
      if (selected) showWorkspace(destination, selected);
    };
    void apply().catch(() => undefined).finally(() => {
      if (active && !creatingSessionRef.current) {
        setWorkspaceRequest((previous) => previous === workspaceRequest ? null : previous);
      }
    });
    return () => { active = false; };
  }, [checkConfig, creatingSession, reloadSessions, workspaceRequest, loadArchived]);

  const send = (text: string, images: PendingImage[] = [], expectImagesSupported?: boolean): Promise<SendOutcome> => {
    if (creatingSessionRef.current) {
      return Promise.resolve({
        ok: false,
        failure: { message: '正在新建会话，请稍候', templateName: null, missingTools: [] },
      });
    }
    const sessionId = currentSessionIdRef.current;
    if (!sessionId) {
      return Promise.resolve<SendOutcome>({
        ok: false,
        failure: { message: '没有选中会话：无法发送', templateName: null, missingTools: [] },
      });
    }
    if (!text && images.length === 0) {
      return Promise.resolve<SendOutcome>({
        ok: false,
        failure: {
          message: '没有可发送的内容（文字与附件都为空）',
          templateName: currentAgentType,
          missingTools: [],
        },
      });
    }
    if (status !== 'open' || verifiedStorage.current !== storage || sendTracker.getSnapshot().some((entry) =>
      entry.sessionId === sessionId && ['uploading', 'sending', 'checking', 'retry', 'accepted'].includes(entry.phase))) {
      return Promise.resolve({
        ok: false,
        failure: parseSendFailure('暂时无法发送，请检查连接及上一条消息的状态', currentAgentType),
      });
    }
    clearSendFailure(sessionId);
    stopRequestsRef.current.delete(sessionId);
    cancelAcceptedRef.current.delete(sessionId);
    setCancelledSessions((previous) =>
      previous.includes(sessionId)
        ? previous.filter((entry) => entry !== sessionId)
        : previous,
    );
    setStoppingSessionIds((previous) =>
      previous.includes(sessionId)
        ? previous.filter((entry) => entry !== sessionId)
        : previous,
    );
    setStopErrors((previous) => {
      if (!Object.prototype.hasOwnProperty.call(previous, sessionId)) return previous;
      const next = { ...previous };
      delete next[sessionId];
      return next;
    });
    setError(null);
    setNotice(null);

    return sendTracker.submit('agent.send', sessionId, { sessionId, text, attachments: [],
      ...(images.length && expectImagesSupported !== undefined ? { expectImagesSupported } : {}),
    },
      images.length === 0 ? undefined : images.map((image) => ({
        filename: image.name,
        base64: image.base64,
      }))).then<SendOutcome, SendOutcome>(() => ({ ok: true }), (error: unknown) => {
        const failure = parseSendFailure(errorText(error), currentAgentType);
        setSendFailures((previous) => ({ ...previous, [sessionId]: failure }));
        return { ok: false, failure };
      });
  };

  /**
   * 请求停止当前会话（change `improve-chat-tool-experience` 4.1）。
   *
   * 只发 `agent.cancel`，不提前把界面改成空闲：`stopping` 会保持到 `agent.streaming`
   * 结束 / 发送 RPC 收尾（真实终态）。失败显示原因，按钮回到「重试停止」。
   */
  const stop = async () => {
    const sessionId = currentSessionIdRef.current;
    if (sessionId === null) return;
    if (stoppingSessionIds.includes(sessionId) || stopRequestsRef.current.has(sessionId)) {
      return;
    }
    stopRequestsRef.current.add(sessionId);
    setStoppingSessionIds((previous) =>
      previous.includes(sessionId) ? previous : [...previous, sessionId],
    );
    setStopErrors((previous) => {
      if (!Object.prototype.hasOwnProperty.call(previous, sessionId)) return previous;
      const next = { ...previous };
      delete next[sessionId];
      return next;
    });
    try {
      const result = await client.request<{ cancelled?: boolean; reason?: string }>(
        'agent.cancel',
        { sessionId },
      );
      if (result.cancelled !== true) {
        cancelAcceptedRef.current.delete(sessionId);
        setStopErrors((previous) => ({
          ...previous,
          [sessionId]: result.reason ?? '该会话没有运行中的轮次',
        }));
        stopRequestsRef.current.delete(sessionId);
        setStoppingSessionIds((previous) =>
          previous.filter((entry) => entry !== sessionId),
        );
      } else {
        // 取消请求已被核心接受；等真实终态（running 变 false）后再显示「已取消」。
        cancelAcceptedRef.current.add(sessionId);
        setStoppingSessionIds((previous) =>
          previous.includes(sessionId) ? previous : [...previous, sessionId],
        );
      }
    } catch (stopError: unknown) {
      cancelAcceptedRef.current.delete(sessionId);
      setStopErrors((previous) => ({
        ...previous,
        [sessionId]: errorText(stopError),
      }));
      stopRequestsRef.current.delete(sessionId);
      setStoppingSessionIds((previous) =>
        previous.filter((entry) => entry !== sessionId),
      );
    }
  };

  // 真实终态到达后解除「停止中」并显示「已取消」；停止失败在回到空闲后收起。
  useEffect(() => {
    if (currentSessionId === null) return;
    if (running) return;
    stopRequestsRef.current.delete(currentSessionId);
    setStoppingSessionIds((previous) =>
      previous.includes(currentSessionId)
        ? previous.filter((entry) => entry !== currentSessionId)
        : previous,
    );
    if (cancelAcceptedRef.current.delete(currentSessionId)) {
      setCancelledSessions((previous) =>
        previous.includes(currentSessionId)
          ? previous
          : [...previous, currentSessionId],
      );
    }
    setStopErrors((previous) => {
      if (!Object.prototype.hasOwnProperty.call(previous, currentSessionId)) return previous;
      const next = { ...previous };
      delete next[currentSessionId];
      return next;
    });
  }, [currentSessionId, running, stoppingSessionIds]);

  // ---------------------------------------------------------------------------
  // 会话管理（change `web-management-ui` 任务 1.3 / design D7；
  // change `group-chat-layout` D2/D8：按 kind 删除、删除后按 kind 激活）
  // ---------------------------------------------------------------------------

  // Changes made by another client can appear in the sidebar without reopening
  // the current conversation or resetting its composer.
  useEffect(() => {
    if (status !== 'open') return;
    const refreshLists = () => {
      void reloadSessions().catch(() => undefined);
      refreshChatConfiguration();
    };
    window.addEventListener('focus', refreshLists);
    // A desktop core may serve updated web assets before its next restart.
    const timer = !remoteMobile && !hasSessionListEvents.current
      ? window.setInterval(() => {
          if (document.visibilityState === 'visible') void reloadSessions().catch(() => undefined);
        }, 5000)
      : undefined;
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('focus', refreshLists);
    };
  }, [status, reloadSessions, refreshChatConfiguration]);

  /**
   * 把已归档群恢复到主列表（核心 `group.restore`，change
   * `add-isolated-caller-group-lifecycle` D4 / D6）：刷新活跃/归档列表；当前正在看的
   * 就是它时重新加载本群，归档横幅随之消失、可继续对话。
   */
  const handleRestoreGroup = async (groupId: string) => {
    // 配对移动端无归档管理入口（`group.restore` 在移动白名单之外）。
    if (remoteMobile) return;
    setError(null);
    try {
      await client.request<GroupRestoreResult>('group.restore', { groupId });
      const rows = await reloadSessions();
      await loadArchived();
      if (currentSessionIdRef.current !== groupId) return;
      const restored = rows.find((row) => row.id === groupId);
      if (restored) await showSession(restored);
      else await loadGroup(groupId, { preserveLoadedContent: true });
    } catch (restoreError: unknown) {
      setError(`恢复失败：${errorText(restoreError)}`);
    }
  };

  const createGroup = async (params: Record<string, unknown>, lookup = false) => {
    if (verifiedStorage.current !== storage) throw new RpcNotSentError('等待核验电脑身份');
    const epoch = connectionEpoch.current;
    if (!atomicCreation.current) throw new Error('当前核心不支持安全建群，请先升级电脑端。');
    if (creatingSessionRef.current) return false;
    creatingSessionRef.current = true;
    setCreatingSession(true);
    setError(null);
    setSwitchFailure(null);
    try {
      const created = await client.request<{ group?: Session; found?: boolean }>(lookup ? 'group.create.status' : 'group.create', params);
      if (epoch !== connectionEpoch.current || verifiedStorage.current !== storage) throw new Error('连接已变更，请核对原建群结果');
      if (lookup && created.found === false) return false;
      if (!created.group) throw new Error('未确认建群结果');
      let listError: string | null = null;
      try {
        await reloadSessions();
      } catch (refreshError: unknown) {
        listError = `列表刷新失败：${errorText(refreshError)}`;
      }
      if (epoch !== connectionEpoch.current || verifiedStorage.current !== storage) throw new Error('连接已变更，请核对原建群结果');
      await activateSession(created.group);
      if (epoch !== connectionEpoch.current || verifiedStorage.current !== storage) throw new Error('连接已变更，请核对原建群结果');
      openPhoneChat(created.group, true);
      if (listError !== null) setError(listError);
      return true;
    } finally {
      creatingSessionRef.current = false;
      setCreatingSession(false);
    }
  };

  const renameSession = async (sessionId: string, title: string) => {
    setError(null);
    try {
      const result = await client.request<SessionResult>('session.rename', {
        sessionId,
        title,
      });
      setSessions((previous) =>
        previous.map((session) => (session.id === sessionId ? result.session : session)),
      );
      // 当前群的主区标题同步（D2）：否则行已改名、主区还是旧标题。
      setGroupSummary((previous) =>
        previous && previous.id === sessionId
          ? { ...previous, title: result.session.title }
          : previous,
      );
    } catch (renameError: unknown) {
      setError(`重命名失败：${errorText(renameError)}`);
    }
  };

  /**
   * 保存单聊工作路径（change `custom-workspace` design D8）。
   *
   * 成功：用返回的 `{session}` 替换列表里那一行（**不动**选中态、消息、滚动与快照），
   * 返回 null；失败：把可归因错误文本交回组件就地显示（不整页报错、不关编辑器）。
   */
  const setSessionWorkspace = async (path: string): Promise<string | null> => {
    const sessionId = currentSessionIdRef.current;
    if (sessionId === null) return '没有选中会话：无法保存工作路径';
    try {
      const result = await client.request<SessionResult>('session.setWorkspace', {
        sessionId,
        workspace: path,
      });
      setSessions((previous) =>
        previous.map((session) => (session.id === sessionId ? result.session : session)),
      );
      return null;
    } catch (workspaceError: unknown) {
      return `保存工作路径失败：${errorText(workspaceError)}`;
    }
  };

  /**
   * 文件夹选择对话框的数据源（change `custom-workspace` 返工任务 12.6）。
   *
   * 浏览器拿不到本机绝对路径，目录列表由核心的 `workspace.listDirs` 给：`null`（会话
   * 未设置工作区）⇒ 请求省略 `path`，起点是应用主目录 —— 前端不发明第二个缺省。
   */
  const listWorkspaceDirs = async (path: string | null): Promise<WorkspaceDirsResult> =>
    client.request<WorkspaceDirsResult>('workspace.listDirs', workspaceDirsParams(path));

  /** 删除会话：群行走 `group.delete`，单聊行走 `session.delete`（D2 / D8）。 */
  const deleteSession = async (session: Session) => {
    setError(null);
    setSwitchFailure(null);
    try {
      // 操作 try **只包操作 RPC**（R.1）：删除成功后的加载失败不得误报成「删除失败」。
      if (session.kind === 'group') {
        await client.request('group.delete', { groupId: session.id });
      } else {
        await client.request('session.delete', { sessionId: session.id });
      }
    } catch (deleteError: unknown) {
      setError(`删除会话失败：${errorText(deleteError)}`);
      return;
    }
    // R.10：删除**成功**分支关管理面板（失败分支已 return，保留面板与错误）。
    readingSequences.delete(session.id);
    phoneNavigation.readingStates.current.delete(`${session.kind === 'group' ? 'group' : 'single'}:${session.id}`);
    setPanel(null);
    let remaining: Session[] | null = null;
    let listError: string | null = null;
    try {
      remaining = await reloadSessions();
    } catch (refreshError: unknown) {
      listError = `列表刷新失败：${errorText(refreshError)}`;
    }
    if (currentSessionIdRef.current === session.id) {
      // 删除后按**下一条会话**的 kind 激活；列表刷新失败时退到本地已知顺序。
      const pool = remaining ?? sessions.filter((entry) => entry.id !== session.id);
      await activateSession(pool.length > 0 ? pool[0] : null);
    }
    if (listError !== null) setError(listError);
  };

  const switchTemplate = async (templateName: string) => {
    if (status !== 'open' || creatingSessionRef.current) return;
    const sessionId = currentSessionIdRef.current;
    if (!sessionId) return;
    // 群聊模板由各成员决定：界面已禁用，这里再兜一层，绝不对群发切换（D8）。
    const current = sessions.find((session) => session.id === sessionId);
    if (current?.kind === 'group') return;
    setSwitchFailure(null);
    setError(null);
    try {
      const result = await client.request<SessionSwitchResult>('session.switchTemplate', {
        sessionId,
        templateName,
      });
      if (result.promptSnapshotRetained) {
        setNotice('已切换执行模板。当前会话继续使用创建时保存的提示词。');
      }
      setSessions((previous) =>
        previous.map((session) =>
          session.id === sessionId ? { ...session, agentType: result.agentType } : session,
        ),
      );
      // 换模板成功即清掉旧模板的发送失败 / 缺工具提示（新模板的缺失提示由
      // Composer 用 `template.list` 的工具目录重新算）。
      clearSendFailure(sessionId);
    } catch (switchError: unknown) {
      // 显示**阶段 + 候选名**：只说"切换失败"用户无法判断卡在哪一步（design D4）。
      setSwitchFailure(parseAgentSwitchError(errorText(switchError)));
    }
  };

  // 图片模态（决定「图片未发送」提示）随当前模板变化重查；附件字节随消息补取。
  useEffect(() => {
    void loadImagesSupported();
    return () => { capabilityRequest.current++; };
  }, [loadImagesSupported, capabilityRevision]);

  useEffect(() => {
    const paths: string[] = [];
    if (isPhoneViewport()) return;
    for (const message of view.messages) {
      if (message.role !== 'user') continue;
      for (const path of message.attachments ?? []) paths.push(path);
    }
    for (const message of groupMessages) {
      if (message.role !== 'user') continue;
      for (const path of message.attachments ?? []) {
        if (/\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(path)) paths.push(path);
      }
    }
    if (paths.length > 0) void resolveAttachments(paths);
  }, [view.messages, groupMessages, resolveAttachments]);

  // ---------------------------------------------------------------------------
  // 头像（change `chat-bubbles-avatars` design D2）
  //
  // 只读来源：模板头像 = `template.list` 的 `avatar_path`，用户头像 = `config.get` 的
  // `profile.avatar_path`。字节统一走与聊天图片同一份**去重缓存**（`attachmentDataUrls`
  // + `requestedAttachments`），组件层只收 dataUrl（MUST NOT 给 `<img>` 绝对路径）。
  // ---------------------------------------------------------------------------

  /** 模板名 → 上传头像路径。 */
  const templateAvatarPaths = useMemo(() => {
    const map: Record<string, string> = {};
    for (const template of templateSummaries) {
      if (typeof template.avatar_path === 'string' && template.avatar_path.length > 0) {
        map[template.name] = template.avatar_path;
      }
    }
    return map;
  }, [templateSummaries]);

  /** 当前需要字节的头像路径（用户 + 所有模板 + 群成员所属模板）；失败缓存 null。 */
  const avatarPaths = useMemo(() => {
    const paths = new Set<string>();
    const add = (path: string | null | undefined) => {
      if (typeof path === 'string' && path.length > 0) paths.add(path);
    };
    add(profile?.avatarPath);
    for (const path of Object.values(templateAvatarPaths)) add(path);
    for (const member of groupSummary?.members ?? []) add(templateAvatarPaths[member.template]);
    return [...paths];
  }, [profile, templateAvatarPaths, groupSummary]);
  avatarPathsRef.current = new Set(avatarPaths);

  useEffect(() => {
    if (avatarPaths.length > 0) void resolveAttachments(avatarPaths);
  }, [avatarPaths, resolveAttachments]);

  /** 一张头像的渲染数据：上传图取到字节才用，否则身份图案（种子原样）。 */
  const avatarFor = useCallback(
    (entityId: string, uploadedPath: string | null | undefined): AvatarData => {
      const resolved = resolveAvatar({ entityId, uploadedPath });
      const dataUrl =
        resolved.uploadedPath !== null
          ? attachmentDataUrls[resolved.uploadedPath] ?? null
          : null;
      if (resolved.source === 'upload' && dataUrl !== null) {
        return { dataUrl, source: 'upload', seed: resolved.seed };
      }
      return { dataUrl: null, source: 'identicon', seed: resolved.seed };
    },
    [attachmentDataUrls],
  );

  const userAvatar = avatarFor(profile?.identitySeed ?? '', profile?.avatarPath);
  const agentAvatar = avatarFor(
    currentSessionId ?? '',
    currentAgentType !== null ? templateAvatarPaths[currentAgentType] : null,
  );

  if (configMissing) {
    return (<>
      {videoCommand&&<VideoPlayer key={videoCommand.id} id={videoCommand.id} client={client} command={videoCommand} close={()=>setVideoCommand(undefined)}/>}
      <Wizard
        client={client}
        onDone={() => {
          setConfigMissing(false);
          void (async () => {
            await loadSessions();
            await loadTemplates();
          })();
        }}
      /></>
    );
  }

  return (
    <PhoneNavigation.Provider value={phoneNavigation}><GeneratedImageClient.Provider value={client}><ReadChatAttachment.Provider value={resolveAttachments}>
      {videoCommand&&<VideoPlayer key={videoCommand.id} id={videoCommand.id} client={client} command={videoCommand} close={()=>setVideoCommand(undefined)}/>}
      <ChatShell
      sidebar={
        <SessionList
          sessions={sessions}
          currentSessionId={currentSessionId}
          onSelect={(sessionId) => void selectSession(sessionId)}
          onCreate={() => openPanel('configure-create')}
          onRename={(sessionId, title) => void renameSession(sessionId, title)}
          onDelete={(session) => void deleteSession(session)}
          disabled={status !== 'open'}
          readState={sessionReadState}
          documentVisible={documentVisible}
          archivedCount={remoteMobile ? 0 : archivedCount}
          archivedSessions={remoteMobile ? [] : archivedSessions}
          archivedLoading={archivedLoading}
          onLoadArchived={remoteMobile ? undefined : () => void loadArchived()}
          onRestoreArchived={remoteMobile ? undefined : (sessionId) => void handleRestoreGroup(sessionId)}
          externalCallers={remoteMobile ? [] : externalCallers}
          onOpenDirectCaller={remoteMobile ? undefined : (callerId) => void openDirectCaller(callerId)}
        />
      }
      sidebarFooter={
        <>
          {/* 管理入口收归左栏底部（change `global-settings-menu` D1/D5）：菜单在用户头像块
              之上，<aside> 常驻 ⇒ 单聊 / 群聊 / 空选中都能开管理页。 */}
          <button className="w-full px-3 py-2 text-left text-sm text-muted hover:text-fg" onClick={() => openPanel('mobile-access')}>{remoteMobile ? '当前电脑' : '连接手机'}</button>
          {!remoteMobile && (
            <div className="flex items-center gap-2 border-t border-line px-2 py-1">
              <button
                type="button"
                data-testid="copy-external-agent-prompt-button"
                onClick={() => void handleCopyExternalGuide()}
                className="flex-1 rounded-card px-2 py-1 text-left text-xs text-muted hover:bg-surface-2 hover:text-fg"
              >
                {guideCopyState === 'copied'
                  ? '已复制提示词'
                  : guideCopyState === 'failed'
                    ? '复制失败'
                    : '复制 Agent 提示词'}
              </button>
              <button
                type="button"
                data-testid="open-feedback-panel-button"
                onClick={() => openPanel('feedback')}
                className="rounded-card px-2 py-1 text-xs text-muted hover:bg-surface-2 hover:text-fg"
              >
                反馈问题
              </button>
            </div>
          )}
          <GlobalSettingsMenu
            onOpenProviders={() => openPanel('providers')}
            onOpenTemplates={() => openPanel('templates')}
          />
          <UserAvatarBlock
            client={client}
            profile={profile}
            avatar={userAvatar}
            error={profileError}
            onUpdated={(next) => {
              // 成功后就地更新（不整页刷新）；新路径的字节交给共用缓存去取。
              setProfile(next);
              setProfileError(null);
              if (next.avatarPath !== null) void resolveAttachments([next.avatarPath]);
            }}
            onRetry={() => void loadProfile()}
          />
        </>
      }
      overlay={
        panel === 'mobile-access' ? <MobileAccess onClose={closePanel} remote={remoteMobile} /> : panel === 'feedback' ? <FeedbackPanel client={client} onClose={closePanel} /> : panel === 'configure-create' ? (
          <ConfiguredCreation key={storage.scope} client={client} templates={templateSummaries}
            rolePresets={rolePresets}
            remote={remoteMobile}
            listWorkspaceDirs={listWorkspaceDirs}
            editorRequest={editorRequest}
            scope={storage.scope} onTemplatesChanged={() => void loadTemplates(true)}
            onClose={closePanel}
            requiresUpdate={status === 'open' && !creationReady}
            canSubmit={creationReady && verifiedStorage.current === storage}
            onCreate={(_kind, params, lookup) => createGroup(params, lookup)} />
        ) : panel === 'providers' ? (
          <ProvidersPage remote={remoteMobile} editorRequest={editorRequest}
            client={client}
            connectionStatus={status}
            onClose={closePanel}
            onChanged={() => {
              void loadTemplates();
              void loadImagesSupported();
            }}
          />
        ) : panel === 'templates' && previewTemplate ? (
          <SavedCompaction client={client} name={previewTemplate} onClose={closePanel} />
        ) : panel === 'templates' ? (
          <TemplatesPage remote={remoteMobile}
            editorRequest={editorRequest}
            client={client}
            connectionStatus={status}
            onClose={closePanel}
            avatarDataUrls={attachmentDataUrls}
            onResolveAvatar={(paths) => void resolveAttachments(paths)}
            onChanged={() => {
              void loadTemplates();
              void loadImagesSupported();
              // 模板改完后旧失败（缺工具 / 发送被拒）不再代表当前环境。
              setSendFailures({});
            }}
          />
        ) : null
      }
    >
      {mode === 'group' ? (
        groupSummary !== null && groupFirstPageReady ? (
          <GroupView key={storage.scope}
            editorRequest={!panel ? editorRequest : undefined}
            contextTarget={memberTarget?.groupId === groupSummary.id ? memberTarget : null}
            onContextLocated={() => setMemberTarget(null)}
            // 换群重置由 `groupFirstPageReady` 门保证：`activateSession` 会先把它置假，
            // 主区经 GroupLoading 卸载再重挂（R.8：`key` 是冗余的，且不是重放修复手段）。
            client={client}
            sessions={sessions}
            remote={remoteMobile}
            onNavigate={async id => {
              const list = await reloadSessions();
              const target = list.find(row => row.id === id);
              if (target) await showSession(target);
              else setError('该群已删除或不可访问');
            }}
            draftStore={groupDrafts}
            sendTracker={sendTracker}
            sendBlocked={status !== 'open'}
            sendProgress={sendProgress}
            sendProgressForMessage={sendProgressForMessage}
            runningUnknown={runningUnknown}
            group={groupSummary}
            members={groupSummary.members}
            timeline={groupSplit.timeline}
            activities={groupActivities}
            workEvents={workEvents}
            liveTools={groupLiveTools}
            readToolImage={requestToolImage}
            lanes={groupSplit.lanes}
            historyRevision={groupMessages}
            earlierError={earlierError}
            earlierCursor={groupEarlierCursor}
            hasEarlier={groupEarlierCursor !== null}
            loadingEarlier={groupLoadingEarlier}
            onLoadEarlier={() => void loadGroupEarlier()}
            snapshots={groupSnapshots}
            templates={templates}
            templateSummaries={templateSummaries}
            onTemplatesChanged={() => void loadTemplates(true)}
            thinkingEfforts={groupEfforts}
            toolNames={groupToolNames}
            streamingMembers={groupStreamingMembers}
            memberPhases={groupMemberPhases}
            chain={groupChain}
            chainCompletedTick={groupChainCompletedTick}
            runningSteps={groupRunningSteps}
            backgroundJobs={groupBackgroundJobs}
            error={error}
            onReload={() => loadGroup(groupSummary.id, { preserveLoadedContent: true })}
            onRestore={remoteMobile ? undefined : () => void handleRestoreGroup(groupSummary.id)}
            onReadMember={async (memberId) => {
              const groupId = groupSummary.id;
              const scope = lane.current;
              await loadGroup(groupId, {preserveLoadedContent:true});
              if (lane.current !== scope || roster.current?.id !== groupId) return null;
              return roster.current?.members.find(member => member.id === memberId) ?? null;
            }}
            onReloadMemberSnapshot={(memberId) => {
              if (snapshotQueue.current?.groupId === groupSummary.id) snapshotQueue.current.retry(memberId);
            }}
            onError={(message) => {
              if (currentSessionIdRef.current === groupSummary.id) setError(message);
            }}
            userAvatar={userAvatar}
            attachments={attachmentDataUrls}
            memberAvatars={Object.fromEntries([
              ...(groupSummary.members ?? []).map(member => [
                member.id, avatarFor(member.id, templateAvatarPaths[member.template]),
              ]),
              ...(groupSummary.externalParticipants ?? []).map(p => {
                const visible = p.sourceGroupId && sessions.some(s => s.id===p.sourceGroupId);
                return [p.id, avatarFor(visible && p.sourceMemberId ? p.sourceMemberId : p.avatarSeed ?? p.id,
                  visible && p.sourceTemplate ? templateAvatarPaths[p.sourceTemplate] : null)];
              }),
            ])}
          />
        ) : (
          <GroupLoading error={error} />
        )
      ) : (
        <ChatScreen
          status={status}
          sessionTitle={currentSession?.title ?? null}
          savedPrompt={mode === 'chat' && currentSessionId !== null
            ? <SavedPrompt inline key={currentSessionId} client={client} sessionId={currentSessionId} />
            : null}
          sessionSelected={mode === 'chat'}
          composerDisabled={creatingSession}
          view={view}
          hasEarlier={earlierCursor !== null}
          loadingEarlier={loadingEarlier}
          onLoadEarlier={() => void loadEarlier()}
          error={error}
          notice={notice}
          skillFailures={skillFailures}
          snapshot={snapshot}
          metering={metering}
          onSend={send}
          sendProgress={sendProgress}
          sendProgressForMessage={sendProgressForMessage}
          sendBlocked={blockedSend}
          draftStore={singleDrafts}
          sessionId={currentSessionId}
          // 停止（4.1）：运行中显示停止；stopping 只在真实终态到达后解除。
          running={running}
          stopping={stopping}
          stopError={currentStopError}
          cancelled={cancelled}
          onStop={() => void stop()}
          sendFailure={currentSendFailure}
          templateTools={currentTemplateTools}
          availableTools={groupToolNames}
          onEditTemplate={() => openPanel('templates')}
          // 模板切换链改道输入区（change `gui-polish-batch` D3）：四个值原样交给
          // ChatScreen → Composer；会话侧栏不再承载模板职责。
          templates={templates}
          currentAgentType={currentAgentType}
          onSwitchTemplate={(templateName) => void switchTemplate(templateName)}
          switchFailure={switchFailure}
          attachments={attachmentDataUrls}
          imagesSupported={imagesSupported}
          onRefreshImageCapability={loadImagesSupported}
          userAvatar={userAvatar}
          agentAvatar={agentAvatar}
          // 工作路径（change `custom-workspace` D8）：路径来自 session.list 的
          // `workspace`（null = 用缺省）；保存走 session.setWorkspace。
          workspace={currentSession?.workspace ?? null}
          onSetWorkspace={setSessionWorkspace}
          onListWorkspaceDirs={listWorkspaceDirs}
          // 浏览器「看页面」（change `browser-headless-panel` 6.3）：RPC + 配置间隔。
          browserScreenshot={requestBrowserScreenshot}
          browserScreenshotIntervalMs={browserScreenshotIntervalMs}
          readToolImage={requestToolImage}
        />
      )}
    </ChatShell></ReadChatAttachment.Provider></GeneratedImageClient.Provider></PhoneNavigation.Provider>
  );
}
