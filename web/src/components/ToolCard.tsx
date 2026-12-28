import { historyReader } from '../chat/history';
// 工具调用卡：单行折叠 + 展开看输入、结构化结果、图片与原文
// （change `web-chat-screen` 任务 3.2 / change `improve-chat-tool-experience` 3.3）。
//
// 折叠不是丢弃：折叠态永远露出「工具名 + 状态 + 输入摘要」；带结构化结果的卡
// 还会露出退出码 / 差异计数。点开看完整输入与结果（结果可滚，不截断内容）。
//
// 「看页面」入口（change `browser-headless-panel` 6.2）：内置 `browser_*` 与
// AliasAgent 应用桥的 `mcp:aliasagent/browser_*` 同入口；其他 MCP 服务器的同名
// 工具不会被当成浏览器（上下文不同，截错实例比没有入口更糟）。
// 入口与折叠开关**并排**放在 24px 行里，折叠态仍是单行 24px；DOM 顺序上折叠
// 开关仍是卡内**第一个** button（既有 e2e 用 `[data-testid="tool-card"] button`
// 点折叠，顺序保证它点的还是折叠），入口用 `order-first` 提到**视觉最左**。
import { ChevronDown, ChevronRight, Eye } from 'lucide-react';
import { useContext, useEffect, useState } from 'react';
import { GroupVideoHistory, VideoGenerationJobs } from './VideoGenerationJobs';
import { GeneratedImageClient } from './GeneratedImage';
import { normalizeToolCalls } from '../chat/model';
import { createPortal } from 'react-dom';
import { externalLinkTarget } from '../layout/externalLinkTarget';

import type { EditHunkModel, ToolCardModel } from '../chat/model';
import { browserScreenshotParams, type BrowserScreenshotParams } from '../browser/panel';
import {
  commandBackendMeta,
  commandResultView,
  commandStatusDetail,
  commandStatusLabel,
  commandStatus,
  effectiveToolStatus,
  hunkLines,
  hunkSummary,
  isCommandTool,
  isMcpTool,
  resultItemLabel,
  safeHttpUrl,
  toolStatusText,
  unwrapMcpResult,
} from '../chat/toolResult';
import {
  toolImageDataUrl,
  toolImageErrorMessage,
  toolImageParams,
  toolImageResultError,
  type ToolImageParams,
  type ToolImageResult,
} from '../chat/toolImage';

const statusClass = {
  executing: 'text-warn',
  done: 'text-ok',
  error: 'text-danger',
} as const;

/** 折叠态摘要：输入的前两个键值（超出部分在展开里看，不静默省略）。 */
export function toolSummary(tool: ToolCardModel): string {
  const video = tool.videoRead;
  if (video) {
    const mode = video.mode === 'overview' ? '概览' : video.mode === 'continuous' ? '连续帧' : video.mode === 'sample' ? '采样' : '原片';
    const attempt = video.attempt as {uploaded?:boolean; status?:string} | undefined;
    const destination = video.delivery === 'delegated' ? '视觉委托' : video.delivery === 'bridge' ? '外部工具桥' : '当前模型';
    const state = attempt?.uploaded ? '已上传' : '已提取，未确认上传';
    const failed = attempt && !['pending','completed'].includes(attempt.status ?? '') ? '，请求失败' : '';
    const audio = video.mode === 'native' ? '上游采样及声音处理未知' : '未读声音';
    return [mode, destination, state+failed, audio].join(' · ');
  }
  if (tool.detailRef) return '展开读取详情';
  if (tool.inputAvailable === false) return '参数信息不可用';
  const entries = Object.entries(tool.input ?? {});
  if (entries.length === 0) return '（无输入）';
  const head = entries.slice(0, 2).map(([key, value]) => {
    const text = typeof value === 'string' ? value : JSON.stringify(value);
    return `${key}: ${text}`;
  });
  return entries.length > 2 ? `${head.join(' · ')} · +${entries.length - 2} 项` : head.join(' · ');
}

/** 受控图片读取（App 注入 `attachment.read` 的工具活动分支；不传则不读文件）。 */
export type ReadToolImage = (params: ToolImageParams) => Promise<ToolImageResult>;

export interface ToolCardProps {
  tool: ToolCardModel;
  /**
   * 打开「看页面」浮窗（App/ChatScreen 注入 RPC 后才有；不注入时**不渲染**入口，
   * 别的宿主与既有挂架不受影响）。入口只在浏览器工具且卡片带会话身份时出现。
   */
  onViewBrowserPage?: (params: BrowserScreenshotParams) => void;
  /** 受控展开（MessageList 按稳定 activity id 持有，虚拟滚动卸载后不丢）。 */
  expanded?: boolean;
  onToggle?: () => void;
  /** 受控图片读取；不注入时图片只显示归属说明，绝不直接读路径。 */
  readToolImage?: ReadToolImage;
}

function ToolImagePreview({
  params,
  request,
}: {
  params: ToolImageParams;
  request: ReadToolImage;
}) {
  const [state, setState] = useState<
    | { status: 'loading' }
    | { status: 'ready'; dataUrl: string }
    | { status: 'error'; message: string }
  >({ status: 'loading' });
  const [zoom, setZoom] = useState(false);

  useEffect(() => {
    let alive = true;
    setState({ status: 'loading' });
    // 包一层 Promise：注入的 RPC 同步抛错也要落到可归因错误态，不能变成未捕获异常。
    Promise.resolve()
      .then(() => request(params))
      .then(
        (result) => {
          if (!alive) return;
          const error = toolImageResultError(result);
          const dataUrl = toolImageDataUrl(result);
          if (error !== null || dataUrl === null) {
            setState({ status: 'error', message: error ?? '图片响应没有可显示的内容' });
            return;
          }
          setState({ status: 'ready', dataUrl });
        },
        (error: unknown) => {
          if (!alive) return;
          setState({ status: 'error', message: toolImageErrorMessage(error) });
        },
      );
    return () => {
      alive = false;
    };
  }, [request, params.sessionId, params.toolCallId, params.memberId]);

  if (state.status === 'loading') {
    return <p className="text-xs text-muted">正在读取工具结果图片…</p>;
  }
  if (state.status === 'error') {
    return (
      <p
        data-testid="tool-image-error"
        role="alert"
        className="break-words rounded-card border border-warn/40 bg-warn/10 px-2 py-2 text-xs text-warn"
      >
        图片不可预览：{state.message}
      </p>
    );
  }
  return (
    <>
      <button
        type="button"
        data-testid="tool-image-thumbnail"
        title="点击放大"
        onClick={() => setZoom(true)}
        className="flex min-h-16 min-w-16 max-w-full items-center justify-center rounded-card border border-line bg-surface-2 p-1"
      >
        <img
          src={state.dataUrl}
          alt="工具结果图片缩略图"
          className="max-h-48 max-w-full rounded-card object-contain"
        />
      </button>
      {zoom &&
        createPortal(
          // 虚拟滚动行带 transform；fixed 在 transform 祖先里会退化成“相对行定位”，
          // 放大浮层必须 portal 到 body 才真的覆盖视口（也不会被滚动容器裁掉）。
          <div
            data-testid="tool-image-zoom"
            role="dialog"
            aria-label="工具结果图片放大"
            className="fixed inset-0 z-50 flex flex-col items-center justify-center bg-black/80 p-6"
            onClick={() => setZoom(false)}
          >
            <img
              data-testid="tool-image-zoom-image"
              src={state.dataUrl}
              alt="工具结果图片放大"
              className="max-h-full max-w-full rounded-card border border-line object-contain"
              onClick={(event) => event.stopPropagation()}
            />
            <button
              type="button"
              data-testid="tool-image-zoom-close"
              onClick={() => setZoom(false)}
              className="mt-3 rounded-card border border-line bg-surface px-3 py-1 text-sm text-fg"
            >
              关闭
            </button>
          </div>,
          document.body,
        )}
    </>
  );
}

function HunkBlock({ hunk }: { hunk: EditHunkModel }) {
  const lines = hunkLines(hunk);
  return (
    <div
      data-testid="edit-hunk"
      data-start-line={hunk.startLine}
      className="rounded-card border border-line/60 bg-surface-2/40"
    >
      <div className="border-b border-line/60 px-2 py-1 text-xs text-muted">
        第 {hunk.startLine} 行起
      </div>
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words px-2 py-1 text-xs">
        {lines.map((line, index) => (
          <div
            key={`${line.kind}-${index}`}
            data-testid={line.kind === 'old' ? 'edit-hunk-old' : 'edit-hunk-new'}
            className={line.kind === 'old' ? 'text-danger' : 'text-ok'}
          >
            {line.kind === 'old' ? '−' : '+'} {line.lineNumber} | {line.text}
          </div>
        ))}
      </pre>
    </div>
  );
}

export function ToolCard({
  tool: summary,
  onViewBrowserPage,
  expanded,
  onToggle,
  readToolImage,
}: ToolCardProps) {
  const [internalExpanded, setInternalExpanded] = useState(false);
  const [showRawMcp, setShowRawMcp] = useState(false);
  const isExpanded = expanded ?? internalExpanded;
  const client = useContext(GeneratedImageClient);
  const videoHistory = useContext(GroupVideoHistory);
  const { detailRef, detailMessageId, id, sessionId, memberId } = summary;
  const detailKey = JSON.stringify([detailRef, id, sessionId, memberId]);
  const [detail, setDetail] = useState<{key: string; tool?: ToolCardModel; error?: string}>();
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    if (!isExpanded || !detailRef || !client) return;
    let active = true;
    setDetail(undefined);
    historyReader(client)('tool.detail', { sessionId, memberId, toolCallId: id, detailRef, messageId: detailMessageId })
      .then(result => {
        const [full] = normalizeToolCalls([result], { sessionId, memberId });
        if (!full) throw new Error('工具结果格式无效');
        if (active) setDetail({key: detailKey, tool: full});
      }).catch(error => { if (active) setDetail({key: detailKey, error: String(error)}); });
    return () => { active = false; };
  }, [client, isExpanded, detailRef, detailMessageId, detailKey, sessionId, memberId, id, retry]);
  const resolved = detail?.key === detailKey ? detail : undefined;
  const tool = resolved?.tool ? { ...summary, ...resolved.tool, groupId: summary.groupId } : summary;
  const toggleExpanded = onToggle ?? (() => setInternalExpanded((value) => !value));
  const fullResult = tool.result ?? tool.resultPreview ?? '';
  const viewParams =
    onViewBrowserPage === undefined ? null : browserScreenshotParams(tool);
  const status = commandStatus(tool);
  const displayStatus = effectiveToolStatus(tool);
  const statusBadge = isCommandTool(tool.toolName) ? commandStatusLabel(status) : null;
  const commandDetail = commandStatusDetail(tool);
  // 应用桥命令（`mcp:aliasagent/run_command`）也按命令展示：MCP 包装由
  // `commandResultView` 解包，不能再按普通 MCP 卡解一遍。
  const commandView = isCommandTool(tool.toolName) ? commandResultView(tool) : null;
  const mcp =
    isMcpTool(tool.toolName) && commandView === null
      ? unwrapMcpResult(fullResult)
      : null;
  const mainResult = commandView?.text ?? mcp?.text ?? fullResult;
  const rawResult = commandView?.raw ?? fullResult;
  // 防御旧宿主 / 手工构造的卡片：结构化字段缺失时按空处理（不读路径、不伪装结果）。
  const hunks = tool.hunks ?? [];
  const resultSections = tool.resultSections ?? [];
  const imagePath = typeof tool.imagePath === 'string' ? tool.imagePath : null;
  const inputAvailable = tool.inputAvailable !== false;
  const input = tool.input ?? {};
  const backendMeta = commandBackendMeta(tool.toolName, input);
  const hasStructured =
    hunks.length > 0 ||
    (tool.hunksOmitted ?? null) !== null ||
    resultSections.length > 0 ||
    imagePath !== null ||
    mcp !== null;
  const imageParams = imagePath === null ? null : toolImageParams(tool);
  const hunkLabel = hunkSummary(hunks);
  // 正常阅读区被过滤过（或 MCP 包装与正文不同）时，原文仍留在显式展开的
  // 「原始结果（排查用）」里；没有差异就不多造一个折叠块。
  const showRawResult =
    mcp === null &&
    (hasStructured ||
      (commandView !== null && commandView.text !== commandView.raw));
  const rawResultKind = commandView === null ? 'structured' : 'command';
  // 应用桥命令是 MCP 调用：命令原文（上面的显示/过滤）之外，协议外壳仍可查，
  // 不因为按命令展示就丢掉「MCP 原始响应可查」。
  const commandEnvelope =
    commandView !== null &&
    isMcpTool(tool.toolName) &&
    fullResult !== commandView.raw
      ? fullResult
      : null;

  return (
    <div
      data-testid="tool-card"
      data-tool-name={tool.toolName}
      data-tool-id={tool.id}
      data-message-seq={summary.messageSeq}
      data-result-length={isExpanded && (!detailRef || resolved?.tool) ? fullResult.length : undefined}
      data-collapsed={isExpanded ? 'false' : 'true'}
    >
      <div className="flex w-full items-center gap-1">
        <button
          type="button"
          data-testid="tool-card-toggle"
          aria-expanded={isExpanded}
          onClick={toggleExpanded}
          className={
            isExpanded
              ? 'flex min-w-0 flex-1 items-center gap-2 rounded-card bg-surface-2 px-2 py-1 text-left'
              : 'flex h-6 min-w-0 flex-1 items-center gap-2 overflow-hidden rounded-card px-2 text-left hover:bg-surface-2'
          }
        >
          {isExpanded ? (
            <ChevronDown size={12} className="shrink-0 text-muted" aria-hidden="true" />
          ) : (
            <ChevronRight size={12} className="shrink-0 text-muted" aria-hidden="true" />
          )}
          <span className="shrink-0 text-sm font-semibold text-fg">{tool.toolName}</span>
          <span
            data-testid="tool-card-status"
            data-status={displayStatus}
            className={`shrink-0 text-sm ${statusClass[displayStatus]}`}
          >
            {toolStatusText[displayStatus]}
          </span>
          {statusBadge !== null && (
            <span data-testid="tool-card-command-status" className="shrink-0 text-xs text-danger">
              {statusBadge}
            </span>
          )}
          {backendMeta !== null && (
            <span
              data-testid="tool-card-command-backend"
              data-external-native={backendMeta.isExternalNative ? 'true' : 'false'}
              className={
                backendMeta.isExternalNative
                  ? 'shrink-0 rounded-card bg-warn/20 px-1 text-xs font-semibold text-warn'
                  : 'shrink-0 text-xs text-muted'
              }
            >
              {backendMeta.backendLabel}
            </span>
          )}
          {hunkLabel !== null && (
            <span data-testid="tool-card-hunk-summary" className="shrink-0 text-xs text-muted">
              {hunkLabel}
            </span>
          )}
          <span className="min-w-0 flex-1 truncate text-sm text-muted">{toolSummary(tool)}</span>
          {isCommandTool(tool.toolName) && displayStatus === 'executing' && mainResult &&
            <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted">{mainResult.trim().slice(-120)}</span>}
        </button>
        {viewParams !== null && (
          <button
            type="button"
            data-testid="tool-card-view-page"
            title="看页面（应用内浮窗，只截视口）"
            onClick={() => onViewBrowserPage?.(viewParams)}
            className="order-first flex h-6 shrink-0 items-center gap-1 rounded-card bg-surface-2 px-2 text-sm text-fg hover:bg-surface"
          >
            <Eye size={12} aria-hidden="true" />
            <span>看页面</span>
          </button>
        )}
      </div>
      {isExpanded && detailRef && !resolved?.tool && <div role="status" className="p-2 text-sm text-muted">
        {resolved?.error ? <>{resolved.error} <button type="button" onClick={() => setRetry(n => n + 1)}>重试</button></> : '正在读取工具详情…'}
      </div>}
      {isExpanded && (!detailRef || resolved?.tool) && (
        <div
          data-testid="tool-card-details"
          className="rounded-b-card border-x border-b border-line bg-surface px-2 py-2"
        >
          {videoHistory && tool.videoJobId && <button type="button" className="text-xs text-accent"
            onClick={event => videoHistory(tool.videoJobId!,event.currentTarget)}>查看视频生成记录</button>}
          {videoHistory === undefined && client && tool.videoJobId && (tool.groupId || sessionId) &&
            <VideoGenerationJobs client={client} jobId={tool.videoJobId} groupId={tool.groupId || sessionId} memberId={memberId} inline/>}
          <div className="text-xs text-muted">输入</div>
          {inputAvailable ? (
            <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words text-sm text-fg">
              {Object.keys(input).length > 0 ? JSON.stringify(input, null, 2) : '（无输入参数）'}
            </pre>
          ) : (
            <p data-testid="tool-input-unavailable" className="text-sm text-warn">
              参数信息不可用：此记录没有保存工具开始时的参数（不是确认无参数）。
            </p>
          )}

          {commandDetail !== null && (
            <p data-testid="tool-card-command-detail" className="mt-1 text-xs text-muted">
              {commandDetail}
            </p>
          )}

          {backendMeta !== null && backendMeta.directory !== null && (
            <p data-testid="tool-card-command-dir" className="mt-1 break-all text-xs text-muted">
              目录：{backendMeta.directory}
            </p>
          )}

          {hunks.length > 0 && (
            <section data-testid="tool-hunks" className="mt-2">
              <div className="text-xs text-muted">差异（行号与磁盘真实进出文本）</div>
              <div className="mt-1 space-y-1">
                {hunks.map((hunk, index) => (
                  <HunkBlock key={`${hunk.startLine}-${index}`} hunk={hunk} />
                ))}
              </div>
            </section>
          )}
          {tool.hunksOmitted !== null && tool.hunksOmitted !== undefined && (
            <p data-testid="tool-hunks-omitted" className="mt-1 text-xs text-warn">
              差异过大，未保存到展示数据（原因：{tool.hunksOmitted}）；结果正文仍可核对。
            </p>
          )}

          {resultSections.length > 0 && (
            <section data-testid="tool-result-sections" className="mt-2">
              <div className="text-xs text-muted">结构化来源</div>
              <div className="mt-1 space-y-2">
                {resultSections.map((section, sectionIndex) => (
                  <div
                    key={`${section.label}-${sectionIndex}`}
                    data-testid="result-section"
                    data-label={section.label}
                    className="rounded-card border border-line/60 bg-surface-2/40 px-2 py-1"
                  >
                    <div className="text-xs font-semibold text-fg">{section.label}</div>
                    {section.error !== null && section.error.length > 0 && (
                      <p data-testid="result-section-error" className="text-xs text-danger">
                        {section.error}
                      </p>
                    )}
                    <ul className="space-y-1">
                      {section.items.map((item, itemIndex) => {
                        const href = safeHttpUrl(item.url);
                        const label = resultItemLabel(item);
                        return (
                          <li
                            key={`${label}-${itemIndex}`}
                            data-testid="result-item"
                            className="text-sm text-fg"
                          >
                            {href !== null ? (
                              <a
                                data-testid="result-item-link"
                                href={href}
                                target={externalLinkTarget()}
                                rel="noopener noreferrer"
                                className="break-all text-accent underline underline-offset-2"
                              >
                                {label}
                              </a>
                            ) : (
                              <span data-testid="result-item-text" className="break-all">
                                {label}
                              </span>
                            )}
                            {item.content !== null && item.content.length > 0 && (
                              <p className="mt-1 whitespace-pre-wrap break-words text-xs text-muted">
                                {item.content}
                              </p>
                            )}
                          </li>
                        );
                      })}
                    </ul>
                  </div>
                ))}
              </div>
            </section>
          )}

          {imagePath !== null && (
            <section data-testid="tool-image" className="mt-2">
              <div className="text-xs text-muted">图片结果</div>
              {readToolImage === undefined ? (
                <p data-testid="tool-image-unavailable" className="text-xs text-muted">
                  图片已记录在工具结果里；当前宿主没有注入受控读取接口，未自动读取文件。
                </p>
              ) : imageParams === null ? (
                <p data-testid="tool-image-unavailable" className="text-xs text-warn">
                  图片结果缺少会话归属，不能读取（防止从任意消息路径取图）。
                </p>
              ) : (
                <div className="mt-1">
                  <ToolImagePreview params={imageParams} request={readToolImage} />
                </div>
              )}
            </section>
          )}

          <div className="mt-2 text-xs text-muted">{mcp !== null ? 'MCP 结果（已解包）' : '结果'}</div>
          <pre
            data-testid="tool-result-text"
            className="max-h-64 overflow-auto whitespace-pre-wrap break-words text-sm text-fg"
          >
            {mainResult.length > 0 ? mainResult : '（还没有结果）'}
          </pre>

          {mcp !== null && mcp.hasRawToggle && (
            <>
              <button
                type="button"
                data-testid="mcp-raw-toggle"
                aria-expanded={showRawMcp}
                onClick={() => setShowRawMcp((value) => !value)}
                className="mt-1 rounded-card border border-line px-2 py-1 text-xs text-muted hover:text-fg"
              >
                {showRawMcp ? '收起原始响应' : '查看原始响应'}
              </button>
              {showRawMcp && (
                <pre
                  data-testid="mcp-raw"
                  className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-card border border-line bg-surface-2 px-2 py-1 text-xs text-muted"
                >
                  {mcp.raw}
                </pre>
              )}
            </>
          )}

          {showRawResult && (
            <details
              data-testid="tool-raw-result"
              data-raw-kind={rawResultKind}
              className="mt-1"
            >
              <summary className="cursor-pointer text-xs text-muted hover:text-fg">
                原始结果（排查用）
              </summary>
              <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-card border border-line bg-surface-2 px-2 py-1 text-xs text-muted">
                {rawResult.length > 0 ? rawResult : '（原始结果为空）'}
              </pre>
            </details>
          )}

          {commandEnvelope !== null && (
            <details data-testid="tool-mcp-raw" className="mt-1">
              <summary className="cursor-pointer text-xs text-muted hover:text-fg">
                MCP 原始响应（排查用）
              </summary>
              <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-card border border-line bg-surface-2 px-2 py-1 text-xs text-muted">
                {commandEnvelope}
              </pre>
            </details>
          )}
        </div>
      )}
    </div>
  );
}
