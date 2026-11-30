// 工具调用卡：Default 折叠 + 折叠态**严格单行 24px**（change `web-chat-screen`
// 任务 3.2 / F-002 / design D7）。
//
// 折叠不是丢弃：折叠态永远露出「工具名 + 状态 + 输入摘要」（每 toolCall 一张卡，
// 多工具消息就是多张单行卡），点开看完整输入与结果（结果可滚，不截断内容）。
// 高度必须是 24px（= 正文行高 token）—— 由 `e2e/layout.mjs` 在真实渲染里量，
// 组件里不写别的值。
//
// change `browser-headless-panel` 任务 6.2：`browser_*` 卡多一个「看页面」入口
// （非浏览器卡 MUST NOT 有）。入口与折叠开关**并排**放在 24px 行里，所以折叠态仍是
// 单行 24px；DOM 顺序上折叠开关仍是卡内**第一个** button（既有 e2e 用
// `[data-testid="tool-card"] button` 点折叠，顺序保证它点的还是折叠）。
// 2026-11-30 用户反馈「太不显眼，至少对齐到最左侧」：入口用 `order-first` 提到
// **视觉最左**（DOM 顺序不变，不破坏上面的 e2e 约定），并带可见文字「看页面」。
import { ChevronDown, ChevronRight, Eye } from 'lucide-react';
import { useState } from 'react';

import type { ToolCardModel, ToolStatus } from '../chat/model';
import { browserScreenshotParams, type BrowserScreenshotParams } from '../browser/panel';

const statusText: Record<ToolStatus, string> = {
  executing: '执行中',
  done: '完成',
  error: '失败',
};

const statusClass: Record<ToolStatus, string> = {
  executing: 'text-warn',
  done: 'text-ok',
  error: 'text-danger',
};

/** 折叠态摘要：输入的前两个键值（超出部分在展开里看，不静默省略）。 */
export function toolSummary(tool: ToolCardModel): string {
  const entries = Object.entries(tool.input);
  if (entries.length === 0) return '（无输入）';
  const head = entries.slice(0, 2).map(([key, value]) => {
    const text = typeof value === 'string' ? value : JSON.stringify(value);
    return `${key}: ${text}`;
  });
  return entries.length > 2 ? `${head.join(' · ')} · +${entries.length - 2} 项` : head.join(' · ');
}

export interface ToolCardProps {
  tool: ToolCardModel;
  /**
   * 打开「看页面」浮窗（App/ChatScreen 注入 RPC 后才有；不注入时**不渲染**入口，
   * 别的宿主与既有挂架不受影响）。入口只在 `browser_*` 且卡片带会话身份时出现。
   */
  onViewBrowserPage?: (params: BrowserScreenshotParams) => void;
}

export function ToolCard({ tool, onViewBrowserPage }: ToolCardProps) {
  const [expanded, setExpanded] = useState(false);
  const fullResult = tool.result ?? tool.resultPreview ?? '';
  const viewParams =
    onViewBrowserPage === undefined ? null : browserScreenshotParams(tool);
  return (
    <div data-testid="tool-card" data-collapsed={expanded ? 'false' : 'true'}>
      <div className="flex w-full items-center gap-1">
        <button
          type="button"
          aria-expanded={expanded}
          onClick={() => setExpanded((value) => !value)}
          className={
            expanded
              ? 'flex min-w-0 flex-1 items-center gap-2 rounded-card bg-surface-2 px-2 py-1 text-left'
              : 'flex h-6 min-w-0 flex-1 items-center gap-2 overflow-hidden rounded-card px-2 text-left hover:bg-surface-2'
          }
        >
          {expanded ? (
            <ChevronDown size={12} className="shrink-0 text-muted" aria-hidden="true" />
          ) : (
            <ChevronRight size={12} className="shrink-0 text-muted" aria-hidden="true" />
          )}
          <span className="shrink-0 text-sm font-semibold text-fg">{tool.toolName}</span>
          <span className={`shrink-0 text-sm ${statusClass[tool.status]}`}>
            {statusText[tool.status]}
          </span>
          <span className="min-w-0 flex-1 truncate text-sm text-muted">{toolSummary(tool)}</span>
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
      {expanded && (
        <div className="rounded-b-card border-x border-b border-line bg-surface px-2 py-2">
          <div className="text-xs text-muted">输入</div>
          <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words text-sm text-fg">
            {JSON.stringify(tool.input, null, 2)}
          </pre>
          <div className="mt-1 text-xs text-muted">结果</div>
          <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words text-sm text-fg">
            {fullResult.length > 0 ? fullResult : '（还没有结果）'}
          </pre>
        </div>
      )}
    </div>
  );
}
