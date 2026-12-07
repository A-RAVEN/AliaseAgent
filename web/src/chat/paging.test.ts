// 消息分页的请求形状与合并规则（change `web-chat-screen` 任务 5.2 / design D10）。
//
// 为什么单独测请求形状：`message.query` 的尾锚/反向游标是本 change 对核心的
// additive 扩展（`web-core-shim` MODIFIED delta）。UI 只要漏传 `anchor: 'tail'`
// 就会退回"最旧页开场"（扩展前的行为），而这种退化在界面上很隐蔽——
// 用户看到的是"打开会话先看到很早以前的消息"，不是报错。这里把参数钉死。
import { describe, expect, it } from 'vitest';

import type { RawMessage } from './model';
import {
  bridgeLatestPage,
  extendToTurnStart,
  loadEarlierPage,
  loadInitialPage,
  mergeGroupEarlierCursor,
  mergeGroupLatest,
  mergeLatest,
  prependOlder,
  restoreMessages,
  type MessagePageResult,
  type PageWindow,
  type RequestFn,
} from './paging';

function obs(label: string, value: unknown): void {
  console.log(`[分页] ${label}: ${JSON.stringify(value)}`);
}

interface Call {
  method: string;
  params: Record<string, unknown>;
}

function fakeRequest(result: MessagePageResult): { request: RequestFn; calls: Call[] } {
  const calls: Call[] = [];
  const request: RequestFn = async <T,>(method: string, params: Record<string, unknown> = {}) => {
    calls.push({ method, params });
    return result as T;
  };
  return { request, calls };
}

function message(id: string, seq: number, content = id): RawMessage {
  return { id, seq, role: 'assistant', content };
}

describe('首屏：尾锚取最新一页', () => {
  it('发 anchor=tail + pageSize，earlierCursor 取 prevCursor', async () => {
    const { request, calls } = fakeRequest({
      messages: [message('m-31', 31), message('m-32', 32)],
      nextCursor: null,
      prevCursor: 31,
    });
    const page = await loadInitialPage(request, 'session-1', 30);
    obs('请求参数', calls);
    obs('返回窗口', page);
    expect(calls).toEqual([
      { method: 'message.query', params: { sessionId: 'session-1', pageSize: 30, anchor: 'tail' } },
    ]);
    expect(page.messages.map((item) => item.id)).toEqual(['m-31', 'm-32']);
    expect(page.earlierCursor).toBe(31);
    expect(page.hasEarlier).toBe(true);
  });

  it('prevCursor 为 null 时 hasEarlier=false（没有更早页可翻）', async () => {
    const { request } = fakeRequest({
      messages: [message('m-1', 1)],
      nextCursor: null,
      prevCursor: null,
    });
    const page = await loadInitialPage(request, 'session-1', 30);
    obs('hasEarlier', page.hasEarlier);
    expect(page.earlierCursor).toBeNull();
    expect(page.hasEarlier).toBe(false);
  });
});

describe('上翻：反向游标加载更早一页', () => {
  it('发 before=prevCursor（不发 anchor/cursor），返回新 prevCursor', async () => {
    const { request, calls } = fakeRequest({
      messages: [message('m-1', 1), message('m-2', 2)],
      nextCursor: 2,
      prevCursor: 1,
    });
    const page = await loadEarlierPage(request, 'session-1', 30, 3);
    obs('请求参数', calls);
    obs('返回窗口', page);
    expect(calls).toEqual([
      { method: 'message.query', params: { sessionId: 'session-1', pageSize: 30, before: 3 } },
    ]);
    expect(page.earlierCursor).toBe(1);
    expect(page.hasEarlier).toBe(true);
  });
});

describe('合并：去重 + 顺序', () => {
  it('更早页插到最前，按 id 去重（不重叠时全部保留）', () => {
    const existing = [message('m-3', 3), message('m-4', 4)];
    const older = [message('m-1', 1), message('m-2', 2)];
    const merged = prependOlder(existing, older);
    obs('合并结果', merged.map((item) => item.id));
    expect(merged.map((item) => item.id)).toEqual(['m-1', 'm-2', 'm-3', 'm-4']);
  });

  it('与已加载页重叠的消息不重复渲染', () => {
    const existing = [message('m-3', 3), message('m-4', 4)];
    const older = [message('m-2', 2), message('m-3', 3)];
    const merged = prependOlder(existing, older);
    obs('重叠时的合并结果', merged.map((item) => item.id));
    expect(merged.map((item) => item.id)).toEqual(['m-2', 'm-3', 'm-4']);
    expect(merged).toHaveLength(3);
  });

  it('重连重拉：按 id 更新已存在消息、追加新消息（不产生重复）', () => {
    const existing = [message('m-3', 3, '旧文本'), message('m-4', 4)];
    const latest = [message('m-3', 3, '新文本'), message('m-5', 5)];
    const merged = mergeLatest(existing, latest);
    obs('重连合并结果', merged.map((item) => `${item.id}:${item.content}`));
    expect(merged.map((item) => item.id)).toEqual(['m-3', 'm-4', 'm-5']);
    expect(merged[0].content).toBe('新文本');
  });
});

function chatMessage(
  id: string,
  seq: number,
  role: 'user' | 'assistant',
  content = id,
): RawMessage {
  return { id, seq, role, content };
}

/** 一页窗口（`hasEarlier` 由游标派生，与 `toWindow` 同口径）。 */
function windowOf(messages: RawMessage[], earlierCursor: number | null): PageWindow {
  return { messages, earlierCursor, hasEarlier: earlierCursor !== null };
}

// design D1：一页的最早消息落在轮次中段（assistant）时，继续取更早页直到纳入
// 该轮次的 user 消息（或已无更早）。判据：去掉轮次对齐逻辑这些用例必须红。
describe('轮次对齐：加载页不被切在轮次中段（design D1）', () => {
  it('页首是中间 assistant：续取更早页直到纳入该轮 user 消息', async () => {
    const page = windowOf(
      [chatMessage('a5', 5, 'assistant'), chatMessage('a6', 6, 'assistant')],
      5,
    );
    const calls: number[] = [];
    const earlier = windowOf(
      [
        chatMessage('u1', 1, 'user'),
        chatMessage('a2', 2, 'assistant'),
        chatMessage('a3', 3, 'assistant'),
        chatMessage('a4', 4, 'assistant'),
      ],
      1,
    );
    const extended = await extendToTurnStart(page, async (beforeSeq) => {
      calls.push(beforeSeq);
      return earlier;
    });
    obs('补页请求的 before 序列', calls);
    obs('补全后的消息', extended.messages.map((item) => item.id));
    expect(calls).toEqual([5]);
    expect(extended.messages.map((item) => item.id)).toEqual([
      'u1', 'a2', 'a3', 'a4', 'a5', 'a6',
    ]);
    expect(extended.earlierCursor).toBe(1);
    expect(extended.hasEarlier).toBe(true);
  });

  it('长轮次（>pageSize）整体取回：连续补多页，直到 user 消息出现', async () => {
    // 一页最多 2 条：轮次 = u1,a2..a7 共 7 条，尾页只剩最后两条。
    const pages = [
      windowOf([chatMessage('a4', 4, 'assistant'), chatMessage('a5', 5, 'assistant')], 4),
      windowOf([chatMessage('u1', 1, 'user'), chatMessage('a2', 2, 'assistant'), chatMessage('a3', 3, 'assistant')], 1),
    ];
    const calls: number[] = [];
    const extended = await extendToTurnStart(
      windowOf([chatMessage('a6', 6, 'assistant'), chatMessage('a7', 7, 'assistant')], 6),
      async (beforeSeq) => {
        calls.push(beforeSeq);
        const next = pages.shift();
        if (!next) throw new Error('补页次数超出预期');
        return next;
      },
    );
    obs('长轮次补页请求', calls);
    obs('长轮次补全后消息', extended.messages.map((item) => item.id));
    expect(calls).toEqual([6, 4]);
    expect(extended.messages.map((item) => item.id)).toEqual([
      'u1', 'a2', 'a3', 'a4', 'a5', 'a6', 'a7',
    ]);
    expect(pages).toEqual([]);
    expect(extended.earlierCursor).toBe(1);
  });

  it('页首就是 user 消息（单消息轮 / 轮次起点）：不再多取一页', async () => {
    const page = windowOf(
      [chatMessage('u1', 1, 'user'), chatMessage('a2', 2, 'assistant')],
      1,
    );
    let calls = 0;
    const extended = await extendToTurnStart(page, async () => {
      calls += 1;
      return windowOf([chatMessage('x', 0, 'assistant')], null);
    });
    obs('页首是 user 时的补页次数', calls);
    expect(calls).toBe(0);
    expect(extended).toEqual(page);
  });

  it('会话以 assistant 开头：取到无更早为止，不无限循环、不报错', async () => {
    const calls: number[] = [];
    const extended = await extendToTurnStart(
      windowOf([chatMessage('a2', 2, 'assistant'), chatMessage('a3', 3, 'assistant')], 2),
      async (beforeSeq) => {
        calls.push(beforeSeq);
        return windowOf([chatMessage('a1', 1, 'assistant')], null);
      },
    );
    obs('assistant 开头的补页请求', calls);
    obs('assistant 开头补全后的消息', extended.messages.map((item) => item.id));
    expect(calls).toEqual([2]);
    expect(extended.messages.map((item) => item.id)).toEqual(['a1', 'a2', 'a3']);
    expect(extended.earlierCursor).toBeNull();
    expect(extended.hasEarlier).toBe(false);
  });

  it('空页：不发补页请求', async () => {
    let calls = 0;
    const extended = await extendToTurnStart(windowOf([], null), async () => {
      calls += 1;
      return windowOf([], null);
    });
    obs('空页补页次数', calls);
    expect(calls).toBe(0);
    expect(extended.messages).toEqual([]);
  });
});

// design D5：群聊消息事件触发的重载成功路径是**合并**（保留已加载更早页、按 id
// 更新/追加、游标只前移），不是用最新一页整体替换。判据：把合并改回整体替换
// （`setGroupMessages(page.messages)` 语义）这些用例必须红。
describe('群聊事件重载：合并已加载窗口（design D5）', () => {
  const loadedOlder = [
    chatMessage('g1', 1, 'user', '更早 1'),
    chatMessage('g2', 2, 'assistant', '更早 2'),
  ];
  const boundaryOld = chatMessage('g3', 3, 'assistant', '旧文本');
  const latestPage = windowOf(
    [
      chatMessage('g3', 3, 'assistant', '新文本'),
      chatMessage('g4', 4, 'assistant', '新消息 4'),
      chatMessage('g5', 5, 'assistant', '新消息 5'),
    ],
    3,
  );

  it('保留已加载更早页 + 按 id 更新/追加，游标不后退', () => {
    const merged = mergeGroupLatest([...loadedOlder, boundaryOld], latestPage);
    const cursor = mergeGroupEarlierCursor(1, latestPage.earlierCursor);
    obs('合并后的消息', merged.map((item) => `${item.id}:${item.content}`));
    obs('合并后的更早游标', cursor);
    expect(merged.map((item) => item.id)).toEqual(['g1', 'g2', 'g3', 'g4', 'g5']);
    expect(merged[0].content).toBe('更早 1');
    expect(merged[2].content).toBe('新文本');
    expect(merged).toHaveLength(5);
    expect(cursor, '已加载边界是 1，不能被最新页的 3 追后退').toBe(1);
  });

  it('重复事件重载幂等：不重复追加、内容停在新版本', () => {
    const once = mergeGroupLatest([...loadedOlder, boundaryOld], latestPage);
    const twice = mergeGroupLatest(once, latestPage);
    obs('两次重载后的消息', twice.map((item) => `${item.id}:${item.content}`));
    expect(twice.map((item) => item.id)).toEqual(['g1', 'g2', 'g3', 'g4', 'g5']);
    expect(twice[2].content).toBe('新文本');
    expect(mergeGroupEarlierCursor(1, 3)).toBe(1);
  });

  it('切群首屏（已加载为空）仍是替换语义：窗口就是最新页，游标取最新页边界', () => {
    const merged = mergeGroupLatest([], latestPage);
    const cursor = mergeGroupEarlierCursor(null, latestPage.earlierCursor);
    obs('首屏替换后的消息', merged.map((item) => item.id));
    obs('首屏游标', cursor);
    expect(merged.map((item) => item.id)).toEqual(['g3', 'g4', 'g5']);
    expect(cursor).toBe(3);
  });

  it('更早边界真的更旧时游标前移；最新页没有更早（null）不改变已有游标', () => {
    obs('更旧边界前移', mergeGroupEarlierCursor(10, 4));
    obs('null 边界保持', mergeGroupEarlierCursor(10, null));
    expect(mergeGroupEarlierCursor(10, 4)).toBe(4);
    expect(mergeGroupEarlierCursor(10, null)).toBe(10);
  });
});

describe('重连恢复当前页（design D12：重拉当前页 + 核心广播，无 ensure RPC）', () => {
  it('fills every missed page and sorts it before events already delivered on the new socket', async () => {
    const window = (sequences: number[], earlierCursor: number | null): PageWindow => ({
      messages: sequences.map(seq => message('m-' + seq, seq)),
      earlierCursor,
      hasEarlier: earlierCursor !== null,
    });
    const requests: number[] = [];
    const pages = await bridgeLatestPage(window([8, 9], 8), 3, async before => {
      requests.push(before);
      if (before === 8) return window([6, 7], 6);
      if (before === 6) return window([4, 5], 4);
      return window([2, 3], 2);
    }, () => true);
    const merged = pages.reduce((rows, page) => restoreMessages(rows, page.messages),
      window([1, 2, 3, 9, 10], null).messages);
    expect(requests).toEqual([8, 6, 4]);
    expect(merged.map(row => row.seq)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  });

  it('重拉尾锚页并与已加载页合并：旧页不丢、新消息追加', async () => {
    const { request, calls } = fakeRequest({
      messages: [message('m-31', 31, '新版本'), message('m-32', 32)],
      nextCursor: null,
      prevCursor: 31,
    });
    const existing = [message('m-1', 1), message('m-31', 31, '旧版本')];
    const page = await loadInitialPage(request, 'session-1', 30);
    const restored = restoreMessages(existing, page.messages);
    obs('恢复请求参数', calls);
    obs('恢复后的消息', restored.map((item) => `${item.id}:${item.content}`));
    expect(calls).toEqual([
      { method: 'message.query', params: { sessionId: 'session-1', pageSize: 30, anchor: 'tail' } },
    ]);
    expect(restored.map((item) => item.id)).toEqual(['m-1', 'm-31', 'm-32']);
    expect(restored[1].content).toBe('新版本');
  });
});
