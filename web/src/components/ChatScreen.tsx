// 聊天屏（change `web-chat-screen`：把最小验证页扩成完整聊天屏）。
//
// 这里是**纯展示容器**：数据（ChatView / 会话 / 快照 / 计量）全部由 App（或测试
// harness）注入，组件自己不连 WS、不查库。这样 puppeteer 能在无核心的情况下驱动
// 同一份组件量布局（design D13）。
//
// change `group-chat-layout` D1：会话列表的宿主上提到 `ChatShell`，本组件瘦身为
// **纯主区**（header + 提示条 + 消息视图 + 快照 + 发送区）。它保留 error / notice /
// skillFailures 三条横幅；列表与选中状态不再由它持有。
//
// change `global-settings-menu` D6：管理入口收归壳层左栏底部的全局设置菜单 ——
// 本组件头部只承载身份与状态信息（标题 / token 计量 / 连接状态），不再有
// Provider / 模板按钮，也不再收 `onOpenProviders` / `onOpenTemplates` 两个回调。
//
// change `custom-workspace` D8：标题旁显示**当前会话的工作路径**；返工任务 12.6 把
// 「就地手输」换成「文件夹选择对话框」——用户明令不喜欢手输（会打错字），所以切换是
// 点选目录：点「切换」→ `FolderPickerDialog` → 核心的 `workspace.listDirs` 列子目录 →
// 「选择此目录」走 `onSetWorkspace`。组件仍是纯展示容器：路径与动作全由 App 注入，
// 不传回调时不渲染该控件（既有注入式挂架与别的宿主不受影响）。
import { ReferencePreview } from './ReferencePreview';
import { usePhonePages } from '../layout/phoneNavigation';
import { useMemo, useRef, useState } from 'react';
import { ReuseGeneratedImage } from './GeneratedImage';

import type { ChatView } from '../chat/model';
import type { SendFailureInfo } from '../chat/send';
import { renderMessages } from '../chat/render';
import type { BrowserScreenshotParams, BrowserScreenshotResult } from '../browser/panel';
import type { ToolImageParams, ToolImageResult } from '../chat/toolImage';
import type { ConnectionStatus, SnapshotEventData } from '../protocol';
import { pickerStartPath, type WorkspaceDirsResult } from '../workspace/picker';
import { workspaceLabel } from '../workspace/model';
import type { AgentSwitchFailure } from '../manage/logic';
import type { AvatarData } from './Avatar';
import { BrowserScreenshotPanel } from './BrowserScreenshotPanel';
import type { DraftStore } from '../chat/drafts';
import { Composer, type ComposerProps, type Draft } from './Composer';
import { ConnectionBadge } from './ConnectionBadge';
import { ContextRing } from './ContextRing';
import { FolderPickerDialog } from './FolderPickerDialog';
import { MessageList } from './MessageList';
import { RealContextView } from './RealContextView';

export interface ChatScreenProps {
  allowRawContext?: boolean;
  sendProgress?: React.ReactNode;
  sendProgressForMessage?: (seq: number) => React.ReactNode;
  sendBlocked?: boolean;
  draftStore?: DraftStore<Draft>;
  status: ConnectionStatus;
  /** 当前会话标题；null = 没有选中会话（空聊天屏）。 */
  sessionTitle: string | null;
  savedPrompt?: React.ReactNode;
  /** 是否有选中会话（决定输入是否可用、是否渲染空态标题）。 */
  sessionSelected: boolean;
  composerDisabled?: boolean;
  view: ChatView;
  hasEarlier: boolean;
  loadingEarlier: boolean;
  onLoadEarlier: () => void;
  error: string | null;
  notice: string | null;
  skillFailures: string[];
  snapshot: SnapshotEventData | null;
  metering: Record<string, unknown> | null;
  onSend: ComposerProps['onSend'];
  /** 当前会话 id（Composer 用它丢弃跨会话的迟到发送回执）。 */
  sessionId?: string | null;
  /** 运行中（含已提交、核心尚未回报终态）。 */
  running?: boolean;
  /** 已请求停止、尚未收到真实终态。 */
  stopping?: boolean;
  /** 停止失败的原因（可归因）。 */
  stopError?: string | null;
  /** 已经取消并回到空闲：显示「已取消」终态，不假装从未发生。 */
  cancelled?: boolean;
  /** 请求停止本轮（App 注入 `agent.cancel`）。 */
  onStop?: () => void;
  /** 最近一次发送失败（原因 / 模板 / 缺失工具）。 */
  sendFailure?: SendFailureInfo | null;
  /** 当前模板声明的工具清单（Composer 主动提示缺工具）。 */
  templateTools?: string[];
  /** 当前已注册工具目录（空 = 还没加载）。 */
  availableTools?: string[];
  /** 打开模板管理（App 注入；不注入时不渲染「编辑模板」）。 */
  onEditTemplate?: () => void;
  /**
   * 模板切换链（change `gui-polish-batch` design D3）：原样透传给 `Composer`。
   *
   * 四个都可选：不注入时 `Composer` 不渲染模板下拉（别的宿主 / 既有挂架不受影响）。
   */
  templates?: string[];
  currentAgentType?: string | null;
  onSwitchTemplate?: (templateName: string) => void;
  switchFailure?: AgentSwitchFailure | null;
  /** 附件路径 → data URL（null = 取回失败）；来源是 `attachment.read`（design D12）。 */
  attachments?: Record<string, string | null>;
  /** 当前模板是否声明 image 模态（null = 未知 ⇒ 不提示「图片未发送」）。 */
  imagesSupported?: boolean | null;
  onRefreshImageCapability?: () => void;
  /** 单聊用户 / agent 头像（change `chat-bubbles-avatars` 4.4；App 层算好，组件不持 client）。 */
  userAvatar?: AvatarData;
  agentAvatar?: AvatarData;
  /** 当前会话的工作路径设置值（null = 未设置、用缺省主目录）。 */
  workspace?: string | null;
  /**
   * 保存工作路径（App 注入 RPC；返回 null = 成功，字符串 = 可显示的失败原因）。
   *
   * **不传就不渲染**该控件：既有注入式挂架与别的宿主不受影响（change
   * `custom-workspace` design D8）。
   */
  onSetWorkspace?: (path: string) => Promise<string | null>;
  /**
   * 列举一层子目录（App 注入 `workspace.listDirs`；`null` = 省略 `path`，起点由核心给）。
   *
   * 与 [onSetWorkspace] 同时注入才渲染切换控件（返工任务 12.6：只看不选没有意义）。
   */
  onListWorkspaceDirs?: (path: string | null) => Promise<WorkspaceDirsResult>;
  /**
   * `browser.screenshot` RPC（change `browser-headless-panel` 6.3；App 注入）。
   *
   * 不传就不渲染「看页面」入口（与 `onSetWorkspace` 同一注入式边界：别的宿主 /
   * 既有挂架不受影响）。传了才在浏览器工具卡上出现入口，点开应用内浮窗轮询截图。
   */
  browserScreenshot?: (params: BrowserScreenshotParams) => Promise<BrowserScreenshotResult>;
  /** 轮询间隔（`config.get` 的 `browser.screenshot.intervalMs`）；null = 用兜底值。 */
  browserScreenshotIntervalMs?: number | null;
  /**
   * 工具结果图片的受控读取（`attachment.read` 的 `sessionId+toolCallId` 分支）。
   *
   * 不传就不读文件（图片只显示“已记录、当前宿主未注入读取接口”）；页面永远拿不到
   * 任意路径。签名里没有 path，就是这条边界。
   */
  readToolImage?: (params: ToolImageParams) => Promise<ToolImageResult>;
}

export function ChatScreen({
  status,
  sessionTitle,
  savedPrompt,
  sessionSelected,
  composerDisabled = false,
  view,
  hasEarlier,
  loadingEarlier,
  onLoadEarlier,
  error,
  notice,
  skillFailures,
  snapshot,
  allowRawContext = true,
  metering,
  onSend,
  sessionId = null,
  running = false,
  stopping = false,
  stopError = null,
  cancelled = false,
  onStop,
  sendFailure = null,
  sendProgress,
  sendProgressForMessage,
  sendBlocked = false,
  draftStore,
  templateTools = [],
  availableTools = [],
  onEditTemplate,
  templates = [],
  currentAgentType = null,
  onSwitchTemplate,
  switchFailure = null,
  attachments = {},
  imagesSupported,
  onRefreshImageCapability,
  userAvatar,
  agentAvatar,
  workspace = null,
  onSetWorkspace,
  onListWorkspaceDirs,
  browserScreenshot,
  browserScreenshotIntervalMs = null,
  readToolImage,
}: ChatScreenProps) {
  const navigation = usePhonePages();
  const items = useMemo(() => renderMessages(view), [view]);
  const phone = navigation?.phone === true;
  const [panel, setPanel] = useState<{ sessionId: string | null; kind: 'prompt' | 'context' } | null>(null);
  const details = panel?.sessionId === sessionId ? panel.kind : null;
  const detailsPage = `single-details:${sessionId}`;
  const detailsButton = useRef<HTMLButtonElement | null>(null);
  const dismissDetails = () => {
    setPanel(null);
    requestAnimationFrame(() => detailsButton.current?.focus({ preventScroll: true }));
  };
  const openDetails = (kind: 'prompt' | 'context', button: HTMLButtonElement) => {
    detailsButton.current = button;
    const enter = () => setPanel({ sessionId, kind });
    if (navigation?.phone) navigation.open({
      name: detailsPage,
      enter,
      leave: dismissDetails,
    });
    else enter();
  };
  const closeDetails = () => {
    if (navigation?.phone) navigation.back(detailsPage);
    else dismissDetails();
  };
  const imageDraftRef = useRef<((name: string, url: string) => void) | null>(null);
  // 「看页面」浮窗的归属参数（null = 浮窗关闭）：只属本组件，不上升。
  const [browserPanel, setBrowserPanel] = useState<BrowserScreenshotParams | null>(null);
  const currentTitle = sessionSelected ? (sessionTitle ?? '（未选择会话）') : '（未选择会话）';
  // 文件夹选择对话框的开关（返工任务 12.6）：只属本组件，不上升。
  const [pickerOpen, setPickerOpen] = useState(false);
  const openPicker = () => {
    if (navigation?.phone) navigation.open({
      name: 'chat-workspace',
      enter: () => setPickerOpen(true),
      leave: () => setPickerOpen(false),
    });
    else setPickerOpen(true);
  };
  const openBrowserPanel = (params: BrowserScreenshotParams) => {
    if (navigation?.phone) navigation.open({
      name: 'browser-screenshot',
      enter: () => setBrowserPanel(params),
      leave: () => setBrowserPanel(null),
    });
    else setBrowserPanel(params);
  };
  // 空选中 / 未注入回调时不渲染该控件（群聊主区根本不渲染本组件）。
  const canEditWorkspace = onSetWorkspace !== undefined && onListWorkspaceDirs !== undefined;

  const saveWorkspace = async (path: string): Promise<string | null> => {
    if (onSetWorkspace === undefined) {
      return '没有注入保存回调：工作路径未改动';
    }
    return onSetWorkspace(path);
  };

  return (
    <ReferencePreview sessionId={sessionId}><div
      className="relative flex h-full min-h-0 flex-col bg-bg text-fg"
      data-streaming={view.isStreaming ? 'true' : 'false'}
    >
      <header inert={details !== null} tabIndex={phone ? 0 : undefined} aria-label="会话信息"
        className="single-chat-info flex items-center justify-between gap-2 border-b border-line px-3 py-1">
        {/* min-w-0 + flex-1：让标题列真的被约束住，truncate 才有东西可截 ——
            只写 min-w-0 时这一列按内容宽度撑开（实测 118 字符标题把 <p> 撑到 1054px，
            design_audit 判「单行 176 字符」）。 */}
        <div className="min-w-0 flex-1">
          <h1
            className="truncate text-base font-semibold"
            data-testid="current-session-title"
            title={currentTitle}
          >
            {currentTitle}
          </h1>
          {/* 工作路径（change `custom-workspace` D8 / 返工 12.6）：标题旁一行，单行截断
              + title 全文；「切换」弹文件夹选择对话框（不手输）。 */}
          {sessionSelected && (
            <div className="flex min-w-0 items-center gap-2 text-xs text-muted">
              <span
                className="min-w-0 max-w-sm truncate"
                data-testid="workspace-path"
                aria-label="工作路径"
                title={workspaceLabel(workspace)}
              >
                {workspaceLabel(workspace)}
              </span>
              {canEditWorkspace && <button
                type="button"
                data-testid="workspace-edit"
                onClick={openPicker}
                aria-label="切换工作路径"
                className="shrink-0 px-1 text-xs text-muted hover:text-fg"
              >
                切换
              </button>}
            </div>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1 text-xs text-muted sm:gap-2">
          {savedPrompt && (
            <button type="button" aria-label="已保存的提示词"
              onClick={(event) => openDetails('prompt', event.currentTarget)}
              className="min-h-11 px-1 text-xs text-accent sm:min-h-7">
              提示词
            </button>
          )}
          {(snapshot || metering) && (
            <button type="button" data-testid={phone ? 'phone-context-button' : 'context-button'}
              className="min-h-11 px-1 text-xs text-accent sm:min-h-7"
              aria-label="查看上下文用量"
              onClick={(event) => openDetails('context', event.currentTarget)}>
              上下文
            </button>
          )}
          <ConnectionBadge status={status} />
        </div>
      </header>

      {/* R.6：主地标由 `ChatShell` 的 <main> 提供，这里不再写第二个 main。 */}
      <section inert={details !== null} className="flex min-h-0 flex-1 flex-col">
        <div className="single-chat-content contents">
        {error && (
          <div
            data-testid="error-banner"
            className="border-b border-danger/40 bg-danger/10 px-4 py-2 text-sm text-danger"
          >
            {error}
          </div>
        )}
        {notice && (
          <div
            data-testid="notice-banner"
            className="border-b border-line bg-surface px-4 py-2 text-xs text-muted"
          >
            {notice}
          </div>
        )}
        {skillFailures.length > 0 && (
          <div
            data-testid="skill-failures"
            className="border-b border-warn/40 bg-warn/10 px-4 py-2 text-xs text-warn"
          >
            <div className="font-semibold">有技能未生效：</div>
            <ul className="list-inside list-disc">
              {skillFailures.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          </div>
        )}

        <ReuseGeneratedImage.Provider value={(name, url) => imageDraftRef.current?.(name, url)}>
        <MessageList
          key={sessionId}
          sessionId={sessionId}
          items={items}
          hasEarlier={hasEarlier}
          loadingEarlier={loadingEarlier}
          onLoadEarlier={onLoadEarlier}
          attachments={attachments}
          imagesSupported={imagesSupported}
          sendProgressForMessage={sendProgressForMessage}
          userAvatar={userAvatar}
          agentAvatar={agentAvatar}
          onViewBrowserPage={
            browserScreenshot === undefined ? undefined : openBrowserPanel
          }
          readToolImage={readToolImage}
        />
        </ReuseGeneratedImage.Provider>

        {loadingEarlier && (
          <div className="border-t border-line bg-surface px-4 py-1 text-xs text-muted">
            正在加载更早的消息…
          </div>
        )}

        {sendProgress}
        </div>
        <Composer
          imageDraftRef={imageDraftRef}
          imagesSupported={imagesSupported}
          onRefreshImageCapability={onRefreshImageCapability}
          disabled={!sessionSelected || composerDisabled}
          sendDisabled={status !== 'open' || sendBlocked}
          templateSwitchDisabled={status !== 'open'}
          draftStore={draftStore}
          onSend={onSend}
          sessionId={sessionId}
          sessionSelected={sessionSelected}
          templates={templates}
          currentAgentType={currentAgentType}
          onSwitchTemplate={onSwitchTemplate}
          switchFailure={switchFailure}
          templateTools={templateTools}
          availableTools={availableTools}
          onEditTemplate={onEditTemplate}
          running={running}
          stopping={stopping}
          stopError={stopError}
          cancelled={cancelled}
          onStop={onStop}
          sendFailure={sendFailure}
        />
      </section>

      {details !== null && (
        <section aria-label={details === 'prompt' ? '已保存的提示词' : '上下文用量'}
          className="absolute inset-0 z-20 overflow-auto bg-bg">
          <header className="sticky top-0 flex items-center justify-between border-b border-line bg-bg px-4">
            <h2 tabIndex={-1} ref={focusDetailsHeading}
              className="font-semibold">{details === 'prompt' ? '已保存的提示词' : '上下文用量'}</h2>
            <button type="button"
              className="min-h-11 px-2 text-sm text-accent" onClick={closeDetails}>返回聊天</button>
          </header>
          {details === 'prompt' ? <div className="p-4 text-sm">{savedPrompt}</div> : <>
            {snapshot && <SnapshotPanel snapshot={snapshot} allowRawContext={allowRawContext} />}
            {metering && <p className="px-4 py-2 text-xs text-muted">
              本轮输入 {String(metering.input_tokens ?? 0)} tokens · 输出 {String(metering.output_tokens ?? 0)} tokens
            </p>}
          </>}
        </section>
      )}

      {/* 浏览器「看页面」应用内浮窗（change `browser-headless-panel` 6.3）：不是 OS
          小窗；关掉只停轮询，浏览器后台继续。 */}
      {browserPanel !== null && browserScreenshot !== undefined && (
        <BrowserScreenshotPanel
          params={browserPanel}
          request={browserScreenshot}
          intervalMs={browserScreenshotIntervalMs}
          onClose={() => navigation?.top === 'browser-screenshot'
            ? navigation.back('browser-screenshot') : setBrowserPanel(null)}
        />
      )}

      {/* 文件夹选择对话框（返工 12.6）：模态、盖住主区（z-50 > 群顶栏 z-30 /
          管理页覆盖层 z-40）；确认后由 App 走 `session.setWorkspace`。 */}
      {sessionSelected && canEditWorkspace && pickerOpen && onListWorkspaceDirs !== undefined && (
        <FolderPickerDialog
          title="选择工作路径（单聊）"
          initialPath={pickerStartPath(workspace)}
          listDirs={onListWorkspaceDirs}
          onConfirm={saveWorkspace}
          onClose={() => navigation?.top === 'chat-workspace'
            ? navigation.back('chat-workspace') : setPickerOpen(false)}
        />
      )}
    </div></ReferencePreview>
  );
}


function focusDetailsHeading(heading: HTMLHeadingElement | null) {
  heading?.focus({ preventScroll: true });
}

function SnapshotPanel({ snapshot, allowRawContext }: { snapshot: SnapshotEventData; allowRawContext: boolean }) {
  const [showRealContext, setShowRealContext] = useState(false);
  return (
    <section
      data-testid="context-snapshot"
      className="border-t border-line px-4 py-2 text-xs text-muted"
    >
      <div className="flex items-center justify-between gap-2">
        <span>
          上下文窗口 {snapshot.windowTokens} tokens · 模板 {snapshot.agentType} · 本地估算合计{' '}
          {snapshot.breakdown?.usedTokens ?? '未知'}
        </span>
        {allowRawContext && <button
          type="button"
          data-testid="toggle-real-context"
          onClick={() => setShowRealContext((previous) => !previous)}
          className="rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg"
        >
          {showRealContext ? '收起真实上下文' : '真实上下文'}
        </button>}
      </div>
      {snapshot.breakdown ? (
        <div className="mt-2">
          <ContextRing breakdown={snapshot.breakdown} />
        </div>
      ) : (
        <p data-testid="no-breakdown" className="mt-1 text-warn">
          本次快照没有占用拆分数据：不渲染占用环（不静默当成 0）。
        </p>
      )}
      {showRealContext && <RealContextView snapshot={snapshot} />}
    </section>
  );
}
