// 消息分页的请求形状与合并规则（change `web-chat-screen` 任务 5.2 / design D10）。
//
// message.query 的尾锚（anchor=tail）与反向游标（before=prevCursor）是本 change 对
// 核心的 additive 扩展（web-core-shim MODIFIED delta）。UI 漏传 anchor 就会退回
// "最旧页开场"，漏传 before 就会重复取同一页 —— 两种退化在界面上都不报错，只是
// 内容不对，所以参数形状必须由测试钉住。
import { mergeMessages, type RawMessage } from './model';

export type RequestFn = <T = unknown>(
  method: string,
  params?: Record<string, unknown>,
) => Promise<T>;

export interface MessagePageResult {
  messages: RawMessage[];
  presentationUpdates?: Record<string, NonNullable<import('../protocol').Message['presentation']>>;
  groupActivities?: unknown[];
  groupWorkEvents?: unknown[];
  nextCursor: number | null;
  prevCursor: number | null;
}

/** 一页窗口：本页消息 + 更早一页的反向游标（null = 没有更早页）。 */
export interface PageWindow {
  messages: RawMessage[];
  presentationUpdates?: Record<string, NonNullable<import('../protocol').Message['presentation']>>;
  groupActivities?: unknown[];
  groupWorkEvents?: unknown[];
  earlierCursor: number | null;
  hasEarlier: boolean;
}

function toWindow(result: MessagePageResult): PageWindow {
  const earlierCursor = result.prevCursor ?? null;
  return {
    messages: result.messages ?? [],
    ...(result.presentationUpdates && {presentationUpdates: result.presentationUpdates}),
    groupActivities: result.groupActivities,
    groupWorkEvents: result.groupWorkEvents,
    earlierCursor,
    hasEarlier: earlierCursor !== null,
  };
}

/** 首屏：尾锚取**最新一页**（不是最旧页）。 */
export async function loadInitialPage(
  request: RequestFn,
  sessionId: string,
  pageSize: number,
  presentationFor?: string[],
): Promise<PageWindow> {
  const result = await request<MessagePageResult>('message.query', {
    sessionId,
    pageSize,
    anchor: 'tail',
    ...(presentationFor?.length ? { presentationFor } : {}),
  });
  return toWindow(result);
}

/** 上翻：用上一页的 prevCursor 取 `seq < before` 的更早一页。 */
export async function loadEarlierPage(
  request: RequestFn,
  sessionId: string,
  pageSize: number,
  beforeSeq: number,
): Promise<PageWindow> {
  const result = await request<MessagePageResult>('message.query', {
    sessionId,
    pageSize,
    before: beforeSeq,
  });
  return toWindow(result);
}

/** Extend a refreshed tail back to the last persisted row already in memory. */
export async function bridgeLatestPage(
  tail: PageWindow,
  lastSeenSeq: number | undefined,
  loadEarlier: (beforeSeq: number) => Promise<PageWindow>,
  isCurrent: () => boolean,
): Promise<PageWindow[]> {
  const pages = [tail];
  let page = tail;
  while (isCurrent() && lastSeenSeq !== undefined && page.earlierCursor !== null &&
         page.earlierCursor > lastSeenSeq) {
    const older = await loadEarlier(page.earlierCursor);
    if (!isCurrent() || (older.earlierCursor !== null && older.earlierCursor >= page.earlierCursor)) break;
    pages.unshift(older);
    page = older;
  }
  return pages;
}

/**
 * 轮次对齐（design D1）：一页的最早消息落在轮次中段（assistant）时，继续用反向
 * 游标取更早页，直到把该轮次的 user 消息纳入、或已无更早页。
 *
 * 由此「已加载窗口」的起点总是某轮的 user 消息（会话以 assistant 开头时到顶为止），
 * 轮次不会被切在已加载/未加载边界上 —— `renderMessages` 按轮次 key 合并，完整轮次
 * 的归属不会随分页漂移。页大小仍是调用方给的下限（design D3），这里不新增常量。
 */
export async function extendToTurnStart(
  page: PageWindow,
  loadEarlier: (beforeSeq: number) => Promise<PageWindow>,
): Promise<PageWindow> {
  let current = page;
  while (
    current.messages.length > 0 &&
    current.messages[0].role !== 'user' &&
    current.earlierCursor !== null
  ) {
    const older = await loadEarlier(current.earlierCursor);
    // 游标必须真的变旧；契约被破坏时停止补页，避免同一游标无限重取。
    if (older.earlierCursor !== null && older.earlierCursor >= current.earlierCursor) {
      break;
    }
    current = {
      messages: prependOlder(current.messages, older.messages),
      earlierCursor: older.earlierCursor,
      hasEarlier: older.earlierCursor !== null,
    };
  }
  return current;
}

/** 更早一页插到最前面（按 id 去重，避免与已加载页重叠时渲染两遍）。 */
export function prependOlder(existing: RawMessage[], older: RawMessage[]): RawMessage[] {
  const known = new Set(existing.map((message) => message.id));
  const fresh = older.filter((message) => !known.has(message.id));
  return [...fresh, ...existing];
}

/** 重连重拉当前页：按 id 更新已存在消息、追加新消息（不丢已上翻加载的旧页）。 */
export function mergeLatest(existing: RawMessage[], latest: RawMessage[]): RawMessage[] {
  // A fresh live event can arrive before a reconnect fetch completes. Insert
  // missed rows before that event using the persisted sequence, never arrival order.
  return mergeMessages(existing, latest).sort((left, right) =>
    (left.seq ?? Number.MAX_SAFE_INTEGER) - (right.seq ?? Number.MAX_SAFE_INTEGER));
}

/**
 * 重连成功后的状态恢复（design D12）= 重拉尾锚页 + 按 id 合并：
 * 断线期间已落库的消息补进来，用户已上翻加载的旧页保留。
 *
 * 核心没有 ensure/subscribe RPC —— 重连后的后续事件靠核心 `_broadcast` 到当前
 * 订阅者（新连接）到达，这里只补"可能错过"的已落库消息。
 */
export function restoreMessages(existing: RawMessage[], latestPage: RawMessage[]): RawMessage[] {
  return mergeLatest(existing, latestPage);
}

/**
 * 群聊消息事件重载的窗口合并（design D5）：保留已加载的更早页，按 id 更新已存在
 * 消息、追加新消息 —— 与单聊 `restoreMessages` 同形语义。
 *
 * 切群首屏仍是替换：`activateSession` 会先清空 `groupMessages`，此时 `existing` 为空，
 * 合并结果恰好就是最新一页（不是另一条分支）。
 */
export function mergeGroupLatest(existing: RawMessage[], latest: PageWindow): RawMessage[] {
  return mergeLatest(existing, latest.messages);
}

/**
 * 重载后的更早游标（design D5）：只在最新页的边界比已加载边界**更旧**时前移；
 * 最新页没有更早（null）时不改变已加载边界；首次加载（current=null）采用最新页边界。
 */
export function mergeGroupEarlierCursor(
  current: number | null,
  latestPageCursor: number | null,
): number | null {
  if (latestPageCursor === null) return current;
  if (current === null) return latestPageCursor;
  return Math.min(current, latestPageCursor);
}
