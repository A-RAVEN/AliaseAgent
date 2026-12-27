// 消息列表：虚拟滚动 + 贴底跟随 + 上翻加载更早 + 悬浮跳底按钮
// （change `web-chat-screen` 任务 4.1 / 4.2 / 5.2，F-003 / F-004，design D9/D11）。
//
// 为什么消息列表也要虚拟化：一轮工具调用会产出几十条 item，长会话上百条；
// 全量渲染会让贴底跟随的每一帧都重排全部节点。
//
// 贴底判定用 token（`layoutConfig.bottomThresholdPx`，默认 24px = 正文行高），
// 不在这里写数字。布局/滚动断言全在 `e2e/layout.mjs`（真实渲染），本组件不写测试。
import { useVirtualizer } from '@tanstack/react-virtual';
import { ChevronDown } from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

import { retainToolGroupKeys, type ChatItem } from '../chat/render';
import { usePhonePages, useReadingState } from '../layout/phoneNavigation';
import { attachmentRowModel } from '../chat/attachments';
import type { BrowserScreenshotParams } from '../browser/panel';
import { avatarSizes, layoutConfig } from '../tokens';
import type { AvatarData } from './Avatar';
import { ChatMarkdown } from './ChatMarkdown';
import { AttachmentLink, PublicImageMessage } from './GeneratedImage';
import { ImageThumbnail } from './ImageThumbnail';
import { isPhoneViewport } from '../layout/phone';
import { MessageBubble } from './MessageBubble';
import { ThinkingCard } from './ThinkingCard';
import { ToolTurnGroup } from './ToolTurnGroup';
import type { ReadToolImage } from './ToolCard';

/** 没传头像时的兜底：一律身份图案（decorative，不阻断渲染）。 */
const FALLBACK_AVATAR: AvatarData = { dataUrl: null, source: 'identicon', seed: '' };

export interface MessageListProps {
  sendProgressForMessage?: (seq: number) => React.ReactNode;
  sessionId?: string | null;
  items: ChatItem[];
  hasEarlier: boolean;
  loadingEarlier: boolean;
  onLoadEarlier: () => void;
  /** 附件路径 → data URL（null = 取回失败/文件丢失；键不存在 = 还没取）。 */
  attachments?: Record<string, string | null>;
  /** 当前模板是否声明了 image 输入模态（null = 未知，不提示）。 */
  imagesSupported?: boolean | null;
  /** 用户头像（App 层按 `profile.avatar_path` + 字节缓存算出，design D2）。 */
  userAvatar?: AvatarData;
  /** 当前会话 agent 的头像（模板上传图优先，否则会话 id 身份图案）。 */
  agentAvatar?: AvatarData;
  /** 「看页面」入口（change `browser-headless-panel` 6.2）：不传就不渲染入口。 */
  onViewBrowserPage?: (params: BrowserScreenshotParams) => void;
  /** 工具结果图片的受控读取（change `improve-chat-tool-experience` 3.3）：不传则不读文件。 */
  readToolImage?: ReadToolImage;
}

/** 估算行高（真实高度由 measureElement 量出来；估算只影响未测量区域）。 */
function estimateSize(item: ChatItem): number {
  switch (item.kind) {
    case 'tool-group':
    case 'thinking':
      return 24 + 16;
    case 'indicator':
      return 20 + 16;
    case 'user':
      return 72;
    case 'assistant':
    case 'streaming':
      return 96;
    default:
      return 64;
  }
}

function MessageItem({
  item,
  attachments,
  imagesSupported,
  userAvatar,
  agentAvatar,
  onViewBrowserPage,
  readToolImage,
  expandedTurns,
  expandedTools,
  onToggleTurn,
  onToggleTool,
}: {
  item: ChatItem;
  attachments: Record<string, string | null>;
  imagesSupported: boolean | null;
  userAvatar: AvatarData;
  agentAvatar: AvatarData;
  onViewBrowserPage?: (params: BrowserScreenshotParams) => void;
  readToolImage?: ReadToolImage;
  expandedTurns: Record<string, boolean>;
  expandedTools: Record<string, boolean>;
  onToggleTurn: (turnKey: string) => void;
  onToggleTool: (key: string) => void;
}) {
  switch (item.kind) {
    case 'user': {
      const rowModel = attachmentRowModel({
        attachments: item.attachments ?? [],
        dataUrls: attachments,
        imagesSupported: item.imagesSupportedAtSend ?? imagesSupported,
      });
      return (
        <MessageBubble
          side="user"
          avatar={userAvatar}
          avatarSize={avatarSizes.bubble}
          testId="user-message"
        >
          <ChatMarkdown preserveLineBreaks text={item.text ?? ''} scope={{seq: item.referenceSeq}} />
          {isPhoneViewport() && item.attachments?.map((path, index) => !attachments[path] &&
            <AttachmentLink key={path} path={path} index={index} failed={attachments[path] === null}/>)}
          {rowModel.thumbnails.length > 0 && (
            <div className="mt-2 flex flex-wrap gap-2">
              {rowModel.thumbnails.map((thumbnail) => (
                <ImageThumbnail
                  key={thumbnail.path}
                  testId="attachment-thumbnail"
                  url={thumbnail.dataUrl}
                  alt={`附件 ${thumbnail.path}`}
                  imageTitle={thumbnail.path}
                  imageClassName="h-16 w-16 rounded-card object-cover"
                />
              ))}
            </div>
          )}
          {rowModel.notices.map((line) => (
            <p
              key={line}
              data-testid={
                line.includes('图片未发送') ? 'attachment-not-sent' : 'attachment-missing'
              }
              className="mt-1 text-xs text-warn"
            >
              {line}
            </p>
          ))}
        </MessageBubble>
      );
    }
    case 'assistant':
      return (
        <MessageBubble
          side="agent"
          avatar={agentAvatar}
          avatarSize={avatarSizes.bubble}
          testId="assistant-message"
        >
          {item.savedImages
            ? <PublicImageMessage text={item.text ?? ''} attachmentIds={item.savedImages.ids}
                referenceSeq={item.referenceSeq} scope={{ sessionId: item.savedImages.sessionId }} />
            : <ChatMarkdown text={item.text ?? ''} scope={{seq:item.referenceSeq}} />}
        </MessageBubble>
      );
    case 'streaming':
      return (
        <MessageBubble
          side="agent"
          avatar={agentAvatar}
          avatarSize={avatarSizes.bubble}
          testId="streaming-message"
        >
          <ChatMarkdown text={item.text ?? ''} />
        </MessageBubble>
      );
    case 'tool-group': {
      const turnKey = item.turnKey ?? item.key;
      return (
        <ToolTurnGroup
          turnKey={turnKey}
          tools={item.tools ?? []}
          running={item.running === true}
          expanded={expandedTurns[item.key] === true}
          onToggle={() => onToggleTurn(item.key)}
          expandedTools={expandedTools}
          onToggleTool={onToggleTool}
          readToolImage={readToolImage}
          onViewBrowserPage={onViewBrowserPage}
        />
      );
    }
    case 'thinking':
      return <ThinkingCard thinking={item.thinking!} />;
    case 'indicator':
      return (
        <p data-testid="streaming-indicator" className="text-sm text-accent">
          {item.label || '正在生成…'}
        </p>
      );
    default:
      return null;
  }
}

export function MessageList({
  sendProgressForMessage,
  sessionId,
  items: renderedItems,
  hasEarlier,
  loadingEarlier,
  onLoadEarlier,
  attachments = {},
  imagesSupported = null,
  userAvatar = FALLBACK_AVATAR,
  agentAvatar = FALLBACK_AVATAR,
  onViewBrowserPage,
  readToolImage,
}: MessageListProps) {
  const sequences = usePhonePages()?.readingSequences.current;
  const reading = useReadingState(`single:${sessionId ?? ''}`, () => ({
    anchor: null as { key: string; offset: number } | null,
    atBottom: true,
    turns: {} as Record<string, boolean>,
    tools: {} as Record<string, boolean>,
  }));
  const restoring = useRef(reading.atBottom ? null : reading.anchor);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [atBottom, setAtBottom] = useState(reading.atBottom);
  // 展开状态按**稳定轮次 key / 工具活动 key** 持有（不是 ToolCard 局部 state）：
  // 虚拟滚动卸载、上翻分页重算 item 都不会把用户正在看的步骤收起来。
  const [expandedTurns, setExpandedTurns] = useState(reading.turns);
  const [expandedTools, setExpandedTools] = useState(reading.tools);
  const previousItems = useRef<ChatItem[]>([]);
  const items = retainToolGroupKeys(renderedItems, previousItems.current);
  useLayoutEffect(() => {
    previousItems.current = items;
  }, [items]);
  const pendingAnchor = useRef<{ key: string; offset: number } | null>(null);
  // 同步防重入：React 的 loadingEarlier 是异步 state，滚到顶时连续 scroll 事件
  // 会在同一批里重复触发加载（核心分页是幂等的，但会白拉一页并打乱游标）。
  const earlierRequested = useRef(false);

  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => estimateSize(items[index]),
    getItemKey: (index) => items[index].key,
    overscan: 8,
  });

  const scrollToBottom = useCallback(() => {
    virtualizer.scrollToOffset(virtualizer.getTotalSize());
  }, [virtualizer]);

  // 内容签名：条数 / 首项 / 末项文本长度（流式增量会让文本变长）。
  const signature =
    `${items.length}|${items[0]?.key ?? ''}|${items[items.length - 1]?.text?.length ?? 0}`;

  // 贴底跟随：只有仍然贴底时才自动滚到底（上翻阅读历史时不打扰）。
  //
  // 依赖里带 `getTotalSize()`：虚拟列表的行高是测量出来的，首屏先按估算渲染，
  // 量完总高度会变大；只按内容签名滚一次会停在半路（实测 distance=342px）。
  const totalSize = virtualizer.getTotalSize();
  useLayoutEffect(() => {
    const anchor = restoring.current;
    if (!anchor || !items.length) return;
    const index = items.findIndex(item => item.key === anchor.key);
    if (index < 0) {
      restoring.current = null;
      reading.anchor = null;
      reading.atBottom = true;
      if (sessionId) sequences?.delete(sessionId);
      setAtBottom(true);
      return;
    }
    const target = virtualizer.getOffsetForIndex(index, 'start');
    if (target) {
      restoring.current = null;
      virtualizer.scrollToOffset(target[0] + anchor.offset);
    }
  }, [items, virtualizer, reading, sequences, sessionId]);
  useLayoutEffect(() => {
    if (!atBottom) return undefined;
    scrollToBottom();
    const frame = requestAnimationFrame(() => scrollToBottom());
    return () => cancelAnimationFrame(frame);
  }, [signature, totalSize, atBottom, scrollToBottom]);
  useLayoutEffect(() => {
    const element = scrollRef.current;
    if (!element || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      if (reading.atBottom) scrollToBottom();
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [reading, scrollToBottom]);

  // Use the visible row as an anchor even when paging only adds members to a group.
  useLayoutEffect(() => {
    if (loadingEarlier || !earlierRequested.current) return;
    earlierRequested.current = false;
    const anchor = pendingAnchor.current;
    pendingAnchor.current = null;
    if (!anchor) return;
    const index = items.findIndex((item) => item.key === anchor.key);
    if (index < 0) return;
    const target = virtualizer.getOffsetForIndex(index, 'start');
    if (target) virtualizer.scrollToOffset(target[0] + anchor.offset);
  }, [items, loadingEarlier, virtualizer]);

  const handleScroll = () => {
    const element = scrollRef.current;
    if (!element) return;
    const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
    if (restoring.current) return;
    const visible = virtualizer.getVirtualItems().find(item => item.end > element.scrollTop);
    reading.atBottom = distance <= layoutConfig.bottomThresholdPx;
    if (visible) reading.anchor = { key: items[visible.index].key, offset: element.scrollTop - visible.start };
    if (sessionId && sequences) {
      if (reading.atBottom) sequences.delete(sessionId);
      else if (visible) {
        for (let index = visible.index; index >= 0; index--) {
          const seq = items[index].referenceSeq;
          if (seq === undefined) continue;
          sequences.set(sessionId, seq);
          break;
        }
      }
    }
    setAtBottom(distance <= layoutConfig.bottomThresholdPx);
    if (element.scrollTop > 0) {
      return;
    }
    if (hasEarlier && !loadingEarlier && !earlierRequested.current) {
      earlierRequested.current = true;
      const row = virtualizer.getVirtualItems().find((item) => item.end > element.scrollTop);
      pendingAnchor.current = row
        ? { key: items[row.index].key, offset: element.scrollTop - row.start }
        : null;
      setAtBottom(false);
      onLoadEarlier();
    }
  };

  const jumpToBottom = () => {
    restoring.current = null;
    reading.atBottom = true;
    if (sessionId) sequences?.delete(sessionId);
    setAtBottom(true);
    scrollToBottom();
    requestAnimationFrame(() => scrollToBottom());
  };

  // 手动展开时先退出贴底态：否则贴底跟随会在内容长高的同一帧把视图滚到底，
  // 用户刚点开的那一行会被顶出屏幕（阅读位置被夺走）。
  const toggleTurn = (turnKey: string) => {
    const next = expandedTurns[turnKey] !== true;
    if (next) {
      reading.atBottom = false;
      setAtBottom(false);
    }
    reading.turns = { ...expandedTurns, [turnKey]: next };
    setExpandedTurns(reading.turns);
  };

  const toggleTool = (key: string) => {
    const next = expandedTools[key] !== true;
    if (next) {
      reading.atBottom = false;
      setAtBottom(false);
    }
    reading.tools = { ...expandedTools, [key]: next };
    setExpandedTools(reading.tools);
  };

  useEffect(() => {
    // 会话切换（items 清零）后回到"贴底"初始态。
    if (items.length === 0 && !restoring.current) setAtBottom(true);
  }, [items.length]);

  return (
    <div className="relative min-h-0 flex-1">
      <div
        ref={scrollRef}
        onScroll={handleScroll}
        data-testid="message-list"
        className="h-full overflow-y-auto px-4 py-4"
      >
        {items.length === 0 ? (
          <p className="text-sm text-muted">还没有消息。在下面输入一句话并按 Enter（或点发送）。</p>
        ) : (
          <div style={{ height: virtualizer.getTotalSize(), position: 'relative', width: '100%' }}>
            {virtualizer.getVirtualItems().map((virtualItem) => {
              const item = items[virtualItem.index];
              return (
                <div
                  key={item.key}
                  data-index={virtualItem.index}
                  ref={virtualizer.measureElement}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    transform: `translateY(${virtualItem.start}px)`,
                  }}
                >
                  <div data-testid="message-row" className="pb-4">
                    <MessageItem
                      item={item}
                      attachments={attachments}
                      imagesSupported={imagesSupported}
                      userAvatar={userAvatar}
                      agentAvatar={agentAvatar}
                      onViewBrowserPage={onViewBrowserPage}
                      readToolImage={readToolImage}
                      expandedTurns={expandedTurns}
                      expandedTools={expandedTools}
                      onToggleTurn={toggleTurn}
                      onToggleTool={toggleTool}
                    />
                    {item.kind === 'user' && item.referenceSeq !== undefined &&
                      sendProgressForMessage?.(item.referenceSeq)}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
      {!atBottom && items.length > 0 && (
        <button
          type="button"
          data-testid="jump-to-bottom"
          aria-label="回到底部"
          title="回到底部"
          onClick={jumpToBottom}
          className="absolute bottom-4 right-4 flex h-8 w-8 items-center justify-center rounded-full border border-line bg-surface text-muted shadow-e2 hover:text-fg"
        >
          <ChevronDown size={16} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
