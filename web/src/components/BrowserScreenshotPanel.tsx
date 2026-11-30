// 应用内「看页面」浮动面板（change `browser-headless-panel` 任务 6.3）。
//
// 形态：**应用内** overlay（不是 OS 小窗 —— OS 小窗会把放置/DPI/遮挡问题类请回来）。
// 打开后按配置间隔轮询 `browser.screenshot`、用 `<img src="data:image/jpeg;base64,…">`
// 显示当前页；关闭只停轮询（浏览器后台继续跑），不提供接管/输入转发（只看不操作）。
// 失败显示可归因错误态（含原因），绝不静默空白或继续显示上一帧冒充当前页。
import { useEffect, useState } from 'react';

import {
  BrowserScreenshotPoller,
  emptyBrowserScreenshotState,
  normalizeScreenshotIntervalMs,
  type BrowserScreenshotParams,
  type BrowserScreenshotResult,
  type BrowserScreenshotState,
} from '../browser/panel';

export interface BrowserScreenshotPanelProps {
  /** 路由身份：单聊 sessionId；群成员另带 groupId+memberId（核心构造成员句柄）。 */
  params: BrowserScreenshotParams;
  /** 标题（工具卡所属会话/成员的可读名；null = 用 sessionId）。 */
  title?: string | null;
  /** 注入的 `browser.screenshot` RPC（App 层持有 client；组件不自己连 WS）。 */
  request: (params: BrowserScreenshotParams) => Promise<BrowserScreenshotResult>;
  /** 轮询间隔（`browser.screenshot.interval_ms`；null = 用兜底值）。 */
  intervalMs?: number | null;
  onClose: () => void;
}

export function BrowserScreenshotPanel({
  params,
  title = null,
  request,
  intervalMs = null,
  onClose,
}: BrowserScreenshotPanelProps) {
  const [state, setState] = useState<BrowserScreenshotState>(emptyBrowserScreenshotState);

  useEffect(() => {
    const poller = new BrowserScreenshotPoller({
      intervalMs: normalizeScreenshotIntervalMs(intervalMs),
      params,
      request,
      onState: setState,
    });
    setState(emptyBrowserScreenshotState);
    poller.start();
    // 关面板 / 换卡 = 停拉：cleanup 里 stop()，迟到响应由 poller 作废。
    return () => poller.stop();
  }, [params.sessionId, params.groupId, params.memberId, intervalMs, request]);

  const label = title && title.length > 0 ? title : params.sessionId;
  return (
    <div
      data-testid="browser-screenshot-panel"
      role="dialog"
      aria-label="浏览器页面预览"
      className="fixed bottom-6 right-6 z-40 flex h-browser-panel w-full max-w-xl flex-col overflow-hidden rounded-panel border border-line bg-surface shadow-e2"
    >
      <div className="flex items-center gap-2 border-b border-line px-3 py-2">
        <span className="min-w-0 flex-1 truncate text-sm font-semibold text-fg">
          看页面：{label}
        </span>
        <span className="shrink-0 text-xs text-muted">
          {state.updatedAt === null ? '正在取图…' : '预览（只截视口）'}
        </span>
        <button
          type="button"
          data-testid="browser-screenshot-close"
          onClick={onClose}
          className="h-6 shrink-0 rounded-card border border-line px-2 text-xs text-muted hover:text-fg"
        >
          关闭
        </button>
      </div>
      {state.url.length > 0 && (
        <div
          data-testid="browser-screenshot-url"
          className="truncate border-b border-line px-3 py-1 text-xs text-muted"
          title={state.url}
        >
          {state.title.length > 0 ? `${state.title} · ` : ''}
          {state.url}
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-auto bg-surface-2 p-2">
        {state.error !== null ? (
          <p
            data-testid="browser-screenshot-error"
            role="alert"
            className="rounded-card border border-danger/40 bg-danger/10 px-2 py-2 text-sm text-danger"
          >
            截图失败：{state.error}
          </p>
        ) : state.image !== null ? (
          <img
            data-testid="browser-screenshot-image"
            src={state.image}
            alt="当前浏览器页面截图（仅视口）"
            className="block w-full rounded-card border border-line"
          />
        ) : (
          <p className="px-2 py-2 text-sm text-muted">正在取第一帧…</p>
        )}
      </div>
      <div className="border-t border-line px-3 py-1 text-xs text-muted">
        只截视口（折叠线以下不显示）· 关掉面板停止取图，浏览器继续在后台运行 · 只看不操作
      </div>
    </div>
  );
}
